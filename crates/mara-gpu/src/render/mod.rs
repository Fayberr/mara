//! The device independent renderer: walks a scene like mara-cpu does and
//! records passes for a [`Device`].

mod atlas;
mod backdrop;
mod custom;
mod draw;
mod encode;
mod filter;
mod geom;
mod glass;
mod glyphs;
mod images;
mod layers;
mod path;
mod pool;
mod project;
mod records;
mod regions;
mod rim;
mod rim_atlas;
mod scroll;
#[cfg(feature = "3d")]
mod space;
mod video;

use std::collections::HashMap;

use mara_cpu::coverage::{shares_box, under_box};
use mara_scene::{Brush, GlyphSource, Move, Op, Scene};
use mara_types::IntRect;

use crate::device::{Blend, Device, GpuError, Instance, Pass, Pipeline, TexId};
use crate::shader::Builtin;
use atlas::Full;
use custom::Effects;
#[cfg(all(test, feature = "effects"))]
pub(crate) use custom::PRELUDE;
pub use custom::ShaderError;
use draw::Fill;
use encode::{Encoder, Inputs, Surface};
use glyphs::{Atlases, Crowded, Slot, SourceId};
use images::Images;
use layers::{LayerPlan, ReadRegion};
use path::MaskKey;
use pool::Pool;
use records::{NONE, Records};

const KIND_FILL: u32 = 0;
/// A path mask's own texture (`None` for the atlas) and its position there.
type MaskPlace = (Option<TexId>, [f32; 2]);
/// Masks larger than this get a texture of their own.
const ATLAS_MASK_LIMIT: u64 = 384 * 384;
/// Memory kept for large path masks.
const MASK_BUDGET: u64 = 16 * 1024 * 1024;

/// Where drawing goes: a target, a pixel clip, a clip chain and whether the
/// pixels below are known to be opaque (which allows subpixel text).
#[derive(Clone, Copy, Debug)]
struct Context {
    surface: Surface,
    clip: IntRect,
    node: u32,
    opaque: bool,
}

#[derive(Debug)]
struct LargeMask {
    texture: TexId,
    bytes: u64,
    used: u64,
}

/// The pixels of one window or offscreen target, kept between renders so that
/// only damaged parts are drawn again. It belongs to the [`crate::Gpu`] that
/// first rendered into it.
///
/// ```ignore
/// let mut canvas = Canvas::default();
/// gpu.render(&mut canvas, &scene, &Damage::Full, &mut fonts)?;
/// let pixels = gpu.read(&canvas)?;
/// ```
#[derive(Debug, Default)]
pub struct Canvas {
    texture: Option<(TexId, u32, u32)>,
    /// Set after a failed render: the next one draws everything.
    pub(crate) stale: bool,
}

impl Canvas {
    pub(crate) fn texture(&self) -> Option<TexId> {
        self.texture.map(|t| t.0)
    }

    /// Width and height of the last render.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.texture.map(|t| (t.1, t.2))
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.texture
            .map_or(0, |(_, w, h)| u64::from(w) * u64::from(h) * 4)
    }

    pub(crate) fn destroy<D: Device>(&mut self, device: &mut D) {
        if let Some((texture, _, _)) = self.texture.take() {
            device.destroy_texture(texture);
        }
    }
}

/// Counters of the last render, for tests and measurements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStats {
    pub draw_calls: u32,
    pub instances: u32,
    pub passes: u32,
    /// Submissions before the final one, forced by a full atlas.
    pub flushes: u32,
    /// Pixels drawn again, including what backdrops read around them.
    pub painted_pixels: u64,
    /// Pixels moved inside the canvas instead of drawn.
    pub moved_pixels: u64,
    /// Bytes sent to the device: instances, uniforms, records and textures.
    pub uploaded_bytes: u64,
}

/// Bytes of GPU resources the renderer holds, by purpose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct MemoryStats {
    pub canvas_bytes: u64,
    pub atlas_bytes: u64,
    pub image_bytes: u64,
    /// Video planes uploaded for drawing; shared textures belong to their
    /// producer and are not counted.
    pub video_bytes: u64,
    pub mask_bytes: u64,
    pub pooled_bytes: u64,
    pub record_bytes: u64,
    pub lens_bytes: u64,
    /// Finished 3D pictures, their meshes and textures, and the large targets they share.
    #[cfg(feature = "3d")]
    pub space_bytes: u64,
}

impl MemoryStats {
    /// Sum of all purposes.
    pub fn total(&self) -> u64 {
        #[cfg(feature = "3d")]
        let more = self.space_bytes;
        #[cfg(not(feature = "3d"))]
        let more = 0;
        more + self.canvas_bytes
            + self.atlas_bytes
            + self.image_bytes
            + self.video_bytes
            + self.mask_bytes
            + self.pooled_bytes
            + self.record_bytes
            + self.lens_bytes
    }
}

pub(crate) struct Renderer<D: Device> {
    pub(crate) device: D,
    enc: Encoder,
    records: Records,
    atlases: Atlases,
    images: Images,
    videos: video::Videos,
    /// Why the last render left a video out.
    pub(crate) video_error: Option<String>,
    pool: Pool,
    masks: HashMap<MaskKey, LargeMask>,
    lenses: glass::Lenses,
    #[cfg(feature = "3d")]
    pub(crate) spaces: space::Spaces,
    pub(crate) effects: Effects,
    plans: Vec<LayerPlan>,
    backdrop_reads: Vec<(IntRect, ReadRegion)>,
    stack: Vec<usize>,
    /// Targets below the current layer, which backdrops see through to.
    ancestors: Vec<Surface>,
    /// Path clips of live records and the record naming each, kept in the
    /// atlas across submissions.
    pinned: Vec<(MaskKey, u32)>,
    rim_atlas: rim_atlas::RimAtlas,
    rim_live_bytes: u64,
    source: SourceId,
    viewport: IntRect,
    epoch: u64,
    stats: FrameStats,
    time: f32,
    canvas_bytes: u64,
}

impl<D: Device> Renderer<D> {
    pub(crate) fn new(mut device: D) -> Result<Self, GpuError> {
        let prim = if device.dual_source() {
            Builtin::Prim
        } else {
            Builtin::PrimSingle
        };
        let atlases = Atlases::new(&mut device)?;
        Ok(Self {
            device,
            enc: Encoder::new(prim),
            records: Records::default(),
            atlases,
            images: Images::default(),
            videos: video::Videos::default(),
            video_error: None,
            pool: Pool::default(),
            masks: HashMap::new(),
            lenses: glass::Lenses::default(),
            #[cfg(feature = "3d")]
            spaces: Default::default(),
            effects: Effects::default(),
            plans: Vec::new(),
            backdrop_reads: Vec::new(),
            stack: Vec::new(),
            ancestors: Vec::new(),
            pinned: Vec::new(),
            rim_atlas: rim_atlas::RimAtlas::default(),
            rim_live_bytes: 0,
            source: 0,
            viewport: geom::EMPTY,
            epoch: 0,
            stats: FrameStats::default(),
            time: 0.0,
            canvas_bytes: 0,
        })
    }

    pub(crate) fn stats(&self) -> FrameStats {
        self.stats
    }

    /// Seconds passed to application shaders.
    pub(crate) fn set_time(&mut self, seconds: f32) {
        self.time = seconds;
    }

    pub(crate) fn memory(&self) -> MemoryStats {
        MemoryStats {
            canvas_bytes: self.canvas_bytes,
            atlas_bytes: self.atlases.bytes(),
            image_bytes: self.images.bytes(),
            video_bytes: self.videos.bytes(),
            mask_bytes: self.masks.values().map(|m| m.bytes).sum(),
            pooled_bytes: self.pool.bytes(),
            record_bytes: self.records.bytes(),
            lens_bytes: self.lenses.bytes(),
            #[cfg(feature = "3d")]
            space_bytes: self.spaces.bytes(),
        }
    }

    /// Releases caches and pooled targets. The next frame rebuilds them.
    pub(crate) fn trim(&mut self) {
        // Failing to make the smaller texture keeps the larger, emptied one.
        let _ = self.atlases.shrink(&mut self.device);
        self.images.clear(&mut self.device);
        self.videos.clear(&mut self.device);
        self.pool.clear(&mut self.device);
        self.records.destroy(&mut self.device);
        self.lenses.clear(&mut self.device);
        #[cfg(feature = "3d")]
        self.spaces.clear(&mut self.device);
        for (_, mask) in self.masks.drain() {
            self.device.destroy_texture(mask.texture);
        }
        self.device.trim();
    }

    /// Makes `canvas` match the scene size; true when it was (re)created and
    /// must be drawn completely.
    pub(crate) fn resize_canvas(
        &mut self,
        canvas: &mut Canvas,
        (width, height): (u32, u32),
    ) -> Result<bool, GpuError> {
        if canvas.size() == Some((width, height)) {
            return Ok(false);
        }
        #[cfg(feature = "3d")]
        let old = canvas.texture();
        self.canvas_bytes = self.canvas_bytes.saturating_sub(canvas.bytes());
        canvas.destroy(&mut self.device);
        let texture = self.device.create_texture(crate::device::TexDesc {
            width,
            height,
            format: crate::device::Format::Bgra8,
            target: true,
        })?;
        canvas.texture = Some((texture, width, height));
        #[cfg(feature = "3d")]
        self.spaces.renamed(old, texture);
        self.canvas_bytes += canvas.bytes();
        Ok(true)
    }

    /// Drops cached glyphs. A later font system may get the address of one
    /// that went away with its window.
    pub(crate) fn forget_glyphs(&mut self) {
        self.atlases.clear();
    }

    pub(crate) fn release_canvas(&mut self, canvas: &mut Canvas) {
        #[cfg(feature = "3d")]
        if let Some(texture) = canvas.texture() {
            self.spaces.release(&mut self.device, texture, &[]);
        }
        self.canvas_bytes = self.canvas_bytes.saturating_sub(canvas.bytes());
        canvas.destroy(&mut self.device);
    }

    /// Moves the pixels of `moved` inside `canvas`, then draws `damage` of
    /// `scene` into it and keeps the rest. Invalid scenes (unbalanced layers)
    /// leave the canvas untouched.
    pub(crate) fn render(
        &mut self,
        scene: &Scene,
        moved: Option<Move>,
        damage: &[IntRect],
        canvas: &mut Canvas,
        glyphs: &mut dyn GlyphSource,
    ) -> Result<(), GpuError> {
        self.stats = FrameStats::default();
        self.video_error = None;
        #[cfg(feature = "3d")]
        self.spaces.begin(canvas.texture());
        let (Some(texture), Some((width, height))) = (canvas.texture(), canvas.size()) else {
            return Err(GpuError::new("no canvas"));
        };
        if scene.size != (width, height) || (damage.is_empty() && moved.is_none()) {
            return Ok(());
        }
        let viewport = IntRect::new(0, 0, width as i32, height as i32);
        self.viewport = viewport;
        if self.plan(scene.ops(), viewport).is_none() {
            return Ok(());
        }
        // Entries are keyed by their source, so windows with their own fonts
        // share the atlas. `forget_glyphs` handles an address used again.
        self.source = (glyphs as *mut dyn GlyphSource).cast::<()>() as usize;
        self.records.begin();
        self.enc.reset();
        self.pinned.clear();
        self.ancestors.clear();
        let canvas = Surface {
            texture,
            x: 0,
            y: 0,
            width,
            height,
        };
        let result = self.render_moved(scene, moved, damage, canvas, glyphs);
        if let Err(e) = result {
            // Drop the half recorded frame and hand back pooled targets.
            self.release_rim_atlas();
            self.enc.reset();
            self.pool.clear(&mut self.device);
            #[cfg(feature = "3d")]
            self.spaces.undrawn();
            return Err(e);
        }
        #[cfg(feature = "3d")]
        self.submit().inspect_err(|_| self.spaces.undrawn())?;
        #[cfg(not(feature = "3d"))]
        self.submit()?;
        self.images.end_frame(&mut self.device);
        self.videos.end_frame(&mut self.device, self.epoch);
        self.pool.end_frame(&mut self.device);
        self.evict_masks();
        self.lenses.end_frame(&mut self.device);
        #[cfg(feature = "3d")]
        self.spaces
            .end_frame(&mut self.device, scene.ops(), texture, self.epoch);
        self.stats.draw_calls = self.enc.draw_calls;
        self.stats.uploaded_bytes = self.device.take_uploaded();
        Ok(())
    }

    fn render_moved(
        &mut self,
        scene: &Scene,
        moved: Option<Move>,
        damage: &[IntRect],
        canvas: Surface,
        glyphs: &mut dyn GlyphSource,
    ) -> Result<(), GpuError> {
        if let Some(moved) = moved
            && !self.shift(canvas.texture, &moved, self.viewport)?
        {
            return self.render_regions(scene, &[self.viewport], canvas, glyphs);
        }
        self.render_regions(scene, damage, canvas, glyphs)
    }

    fn render_regions(
        &mut self,
        scene: &Scene,
        damage: &[IntRect],
        canvas: Surface,
        glyphs: &mut dyn GlyphSource,
    ) -> Result<(), GpuError> {
        let viewport = self.viewport;
        let clear = records::premul(scene.clear);
        let opaque = scene.clear.to_premul_bgra8() >> 24 == 255;
        let regions = regions::plan(damage, viewport);
        // All regions' rim tiles are drawn first, so that the passes into the
        // canvas follow each other without a switch in between.
        let works: Vec<(IntRect, IntRect)> = regions
            .into_iter()
            .map(|dirty| (dirty, self.read_region(dirty, viewport)))
            .collect();
        self.stats.painted_pixels = works.iter().map(|w| geom::area(w.1)).sum();
        self.prepare_rim_atlas(scene.ops(), &works, opaque, glyphs)?;
        for (dirty, work) in works {
            if work == dirty {
                let context = Context {
                    surface: canvas,
                    clip: dirty,
                    node: NONE,
                    opaque,
                };
                if dirty == viewport {
                    self.enc.clear(canvas, clear);
                } else {
                    self.fill_replace(context, dirty, clear)?;
                }
                self.draw_ops(scene.ops(), 0, context, glyphs)?;
            } else {
                // Backdrops near the edge of the damage read further out:
                // replay the halo into scratch and copy only the dirty rows.
                let (texture, width, height) =
                    self.pool
                        .take(&mut self.device, work.width as u32, work.height as u32)?;
                let scratch = Surface {
                    texture,
                    x: work.x,
                    y: work.y,
                    width,
                    height,
                };
                self.enc.clear(scratch, clear);
                let context = Context {
                    surface: scratch,
                    clip: work,
                    node: NONE,
                    opaque,
                };
                self.draw_ops(scene.ops(), 0, context, glyphs)?;
                self.enc.copy(
                    texture,
                    canvas.texture,
                    scratch.scissor(dirty),
                    [dirty.x as u32, dirty.y as u32],
                );
                self.pool.give(texture);
            }
        }
        self.release_rim_atlas();
        Ok(())
    }

    /// Sets `rect` to `color`, replacing what was there.
    fn fill_replace(
        &mut self,
        context: Context,
        rect: IntRect,
        color: [f32; 4],
    ) -> Result<(), GpuError> {
        let r = [
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
        ];
        let instance = Instance {
            bounds: geom::corners(rect),
            rect: r,
            m: [1.0, 0.0, 0.0, 1.0],
            color,
            ids: [KIND_FILL, NONE, NONE, 0],
            ..Instance::default()
        };
        self.emit(context.surface, instance, rect, None, None, Blend::Replace)
    }

    /// A large path mask takes the color atlas's place: path clips still need
    /// the mask atlas, and no primitive reads both a mask and color glyphs.
    fn inputs(&self, image: Option<TexId>, large: Option<TexId>) -> Inputs {
        Inputs {
            image,
            mask: self.atlases.mask.texture,
            color: large.unwrap_or(self.atlases.color.texture),
        }
    }

    /// Adds a prim instance, already clipped to `bounds`.
    fn emit(
        &mut self,
        surface: Surface,
        mut instance: Instance,
        bounds: IntRect,
        image: Option<TexId>,
        large: Option<TexId>,
        blend: Blend,
    ) -> Result<(), GpuError> {
        if bounds.is_empty() {
            return Ok(());
        }
        instance.bounds = geom::corners(bounds);
        let inputs = self.inputs(image, large);
        self.enc.target(surface);
        self.enc.instance(instance, bounds, inputs, blend);
        self.stats.instances += 1;
        Ok(())
    }

    /// The usual blend of prim instances.
    fn over(&self) -> Blend {
        if self.device.dual_source() {
            Blend::DualOver
        } else {
            Blend::Over
        }
    }

    /// Sends the recorded passes to the device.
    fn submit(&mut self) -> Result<(), GpuError> {
        self.enc.end();
        if self.enc.frame.is_empty() {
            return Ok(());
        }
        let data = self.records.upload(&mut self.device)?;
        for pass in &mut self.enc.frame.passes {
            let Pass::Render { draws, .. } = pass else {
                continue;
            };
            for draw in draws {
                if matches!(
                    draw.pipeline,
                    Pipeline::Builtin(
                        Builtin::Prim | Builtin::PrimSingle | Builtin::Composite | Builtin::Video
                    )
                ) {
                    draw.textures[0] = Some(data);
                }
            }
        }
        self.stats.passes += self.enc.frame.passes.len() as u32;
        self.device.submit(&self.enc.frame)?;
        if let Some(error) = self.device.shared_error() {
            self.video_error = Some(error);
        }
        self.enc.frame.clear();
        self.atlases.submitted();
        self.images.submitted(&mut self.device);
        self.lenses.submitted();
        self.epoch += 1;
        for (key, _) in &self.pinned {
            self.atlases.pin(key);
        }
        Ok(())
    }

    /// Submits early so atlas space can be reused.
    fn flush(&mut self) -> Result<(), GpuError> {
        self.stats.flushes += 1;
        self.submit()
    }

    /// Runs an atlas lookup, making room when it is full. `Ok(None)` also when
    /// the entry can never fit.
    fn cached(
        &mut self,
        mut lookup: impl FnMut(&mut Atlases, &mut D) -> Result<Option<Slot>, Crowded>,
    ) -> Result<Option<Slot>, GpuError> {
        let mut flushed = false;
        loop {
            let crowded = match lookup(&mut self.atlases, &mut self.device) {
                Ok(slot) => return Ok(slot),
                Err(crowded) => crowded,
            };
            // Submitting frees what queued draws held. A frame that needs more
            // than the atlas holds would otherwise refill it every time, so it
            // grows while it can.
            self.flush()?;
            if !self.grow(crowded.mask)? {
                if flushed || crowded.full == Full::TooLarge {
                    return Ok(None);
                }
                flushed = true;
            }
        }
    }

    /// Doubles an atlas right after a submission; false at its limit. Path
    /// clips still in use move into the new texture.
    fn grow(&mut self, mask: bool) -> Result<bool, GpuError> {
        if !mask {
            return self.atlases.color.grow(&mut self.device);
        }
        if !self.atlases.mask.grow(&mut self.device)? {
            return Ok(false);
        }
        for i in 0..self.pinned.len() {
            let (key, record) = &self.pinned[i];
            // They fitted the smaller atlas together, so they fit this one.
            if let Ok(Some(slot)) = self.atlases.coverage(&mut self.device, key) {
                self.records
                    .move_path_clip(*record, key.rect, (slot.x, slot.y));
            }
        }
        Ok(true)
    }

    /// Coverage of `key` as a mask texture and its offset: from the atlas, or
    /// from a texture of its own for large paths.
    fn mask(&mut self, key: &MaskKey) -> Result<Option<MaskPlace>, GpuError> {
        let rect = key.rect;
        if geom::area(rect) <= ATLAS_MASK_LIMIT && rect.width <= 1024 && rect.height <= 512 {
            let slot = self.cached(|atlases, device| atlases.coverage(device, key))?;
            return Ok(slot.map(|s| (None, [s.x as f32, s.y as f32])));
        }
        if let Some(mask) = self.masks.get_mut(key) {
            mask.used = self.epoch;
            return Ok(Some((Some(mask.texture), [0.0; 2])));
        }
        let Some(alpha) = path::rasterize(key) else {
            return Ok(None);
        };
        let desc = crate::device::TexDesc {
            width: rect.width as u32,
            height: rect.height as u32,
            format: crate::device::Format::R8,
            target: false,
        };
        let texture = self.device.create_texture(desc)?;
        self.device.upload(
            texture,
            [0, 0, desc.width, desc.height],
            &alpha,
            desc.width as usize,
        );
        self.masks.insert(
            key.clone(),
            LargeMask {
                texture,
                bytes: desc.bytes(),
                used: self.epoch,
            },
        );
        Ok(Some((Some(texture), [0.0; 2])))
    }

    fn evict_masks(&mut self) {
        let mut total: u64 = self.masks.values().map(|m| m.bytes).sum();
        while total > MASK_BUDGET {
            let Some(key) = self
                .masks
                .iter()
                .filter(|(_, m)| m.used + 1 < self.epoch)
                .min_by_key(|(_, m)| m.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(mask) = self.masks.remove(&key) {
                total -= mask.bytes;
                self.device.destroy_texture(mask.texture);
            }
        }
    }

    fn draw_ops(
        &mut self,
        ops: &[Op],
        start: usize,
        context: Context,
        glyphs: &mut dyn GlyphSource,
    ) -> Result<(), GpuError> {
        // A rect where an opaque image proves subpixel text is safe.
        let mut image = geom::EMPTY;
        let mut i = 0;
        while let Some(op) = ops.get(i) {
            match op {
                Op::PushLayer(layer) => {
                    let end = self.plans[start + i].end - start;
                    self.layer(layer, &ops[i + 1..end], start + i + 1, context, glyphs)?;
                    i = end;
                }
                Op::PopLayer => break,
                Op::Rect(op) => {
                    if let Some(Op::Border(border)) = ops.get(i + 1)
                        && shares_box(op.shape, op.transform, border)
                    {
                        self.border(border, Some(Fill::Brush(&op.brush)), context)?;
                        i += 2;
                        continue;
                    }
                    self.rect(op, context)?;
                    if !context.opaque
                        && context.node == NONE
                        && image.is_empty()
                        && matches!(op.brush, Brush::Solid(c) if c.a >= 1.0)
                        && op.transform == mara_types::Affine::IDENTITY
                        && op.shape.radii == mara_types::Corners::ZERO
                        && op.shape.rect.x.fract() == 0.0
                        && op.shape.rect.y.fract() == 0.0
                        && op.shape.rect.width.fract() == 0.0
                        && op.shape.rect.height.fract() == 0.0
                    {
                        image = geom::bounds(op.shape.rect);
                    }
                }
                Op::Border(op) => self.border(op, None, context)?,
                Op::Shadow(op) => {
                    if let Some(Op::Shadow(inner)) = ops.get(i + 1)
                        && draw::shares_hard_ring(op, inner)
                    {
                        let covered = under_box(inner, &ops[i + 2..], |at| {
                            self.plans[start + i + 2 + at].end - (start + i + 2)
                        });
                        self.shadow_ring(op, inner, covered, context)?;
                        i += 2;
                        continue;
                    }
                    self.shadow(
                        op,
                        under_box(op, &ops[i + 1..], |at| {
                            self.plans[start + i + 1 + at].end - (start + i + 1)
                        }),
                        context,
                    )?;
                }
                Op::Path(op) => self.path_op(op, context)?,
                Op::Image(op) => {
                    let mut taken = 0;
                    if let Some(Op::Border(border)) = ops.get(i + 1)
                        && shares_box(op.dest, op.transform, border)
                        // One primitive reads one image texture.
                        && !border.brushes.iter().any(|b| matches!(b, Brush::Image(_)))
                    {
                        self.border(border, Some(Fill::Image(op)), context)?;
                        taken = 1;
                    } else {
                        self.image(op, context)?;
                    }
                    if start == 0 && !context.opaque {
                        let proof = draw::image_opaque_rect(op);
                        if !proof.is_empty() {
                            image = proof;
                        }
                    }
                    i += taken;
                }
                Op::Glyphs(op) => {
                    let opaque = context.opaque
                        || (!image.is_empty() && self.glyphs_inside(op, image, glyphs)?);
                    self.glyph_run(op, context, glyphs, opaque)?;
                }
                Op::Shader(op) => self.shader(op, context)?,
                Op::Video(op) => self.video(op, context)?,
                #[cfg(feature = "3d")]
                Op::Space(op) => self.space(op, context)?,
                // `mara-scene/3d` can be unified on without `mara-gpu/3d`.
                #[cfg(not(feature = "3d"))]
                #[allow(unreachable_patterns)]
                _ => {}
            }
            i += 1;
        }
        Ok(())
    }
}
