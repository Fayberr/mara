//! CPU composition of Mara display lists into premultiplied BGRA8 buffers.

mod backdrop;
mod bands;
mod blur;
mod border;
mod border_pattern;
mod brush;
pub mod coverage;
mod draw;
#[cfg(feature = "effects")]
mod effects;
mod filter;
mod glyph;
mod hard;
mod layers;
mod lens;
mod patch;
mod path;
mod pixel;
mod project;
mod rim;
mod round_cache;
mod scroll;
mod shadow;
mod shadow_box;
mod shape;
mod shape_coverage;
mod simd;
mod storage;
mod stroke;
mod tangle;
mod video;

use crate::brush::ImageCache;
use crate::glyph::{GlyphCache, Glyphs, Snapshot};
use crate::layers::{ClipContext, Frame, LayerPlan, Pass, ReadRegion};
use crate::path::PathCache;
use crate::shadow::ShadowCache;
use crate::storage::{Cache, Pool, Surface, area, bounds, intersect, union};
pub use mara_scene::Damage;
use mara_scene::{Brush, GlyphSource, Op, Scene};
use mara_types::{Affine, Corners, IntRect};
pub use scroll::shift;

/// A borrowed top-down window buffer, packed as 0xAARRGGBB per pixel.
///
/// The row stride is measured in pixels. The backing buffer may have padding
/// at the end of each row. Only the visible area is ever written.
#[derive(Debug)]
pub struct Target<'a> {
    pub pixels: &'a mut [u32],
    pub width: u32,
    pub height: u32,
    pub stride: usize,
}

impl<'a> Target<'a> {
    /// Wraps a tightly packed window buffer.
    pub fn new(pixels: &'a mut [u32], width: u32, height: u32) -> Self {
        Self::with_stride(pixels, width, height, width as usize)
    }

    /// Wraps a window buffer with an explicit row stride in pixels.
    pub fn with_stride(pixels: &'a mut [u32], width: u32, height: u32, stride: usize) -> Self {
        Self {
            pixels,
            width,
            height,
            stride,
        }
    }

    fn surface(&mut self, size: (u32, u32)) -> Option<Surface<'_>> {
        let width = i32::try_from(self.width).ok()?;
        let height = i32::try_from(self.height).ok()?;
        let rect = IntRect::new(0, 0, width, height);
        if rect.is_empty()
            || size != (self.width, self.height)
            || self.stride < width as usize
            || self
                .stride
                .checked_mul(height as usize - 1)?
                .checked_add(width as usize)?
                > self.pixels.len()
        {
            return None;
        }
        Some(Surface {
            rect,
            pixels: self.pixels,
            stride: self.stride,
        })
    }
}

/// Accounted capacities of renderer-owned allocations, including its lanes.
/// Excludes the caller's target, scene resources and system allocator overhead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryStats {
    pub glyph_cache_bytes: usize,
    pub image_cache_bytes: usize,
    pub path_cache_bytes: usize,
    pub patch_cache_bytes: usize,
    pub shadow_cache_bytes: usize,
    pub lens_cache_bytes: usize,
    /// Row buffers for video pictures.
    pub video_bytes: usize,
    pub pooled_bytes: usize,
    /// Sum of lane scratch peaks from the last render, an upper bound on concurrent leases.
    pub peak_scratch_bytes: usize,
    pub traversal_bytes: usize,
    pub active_workers: usize,
}

/// Renders into a caller-owned window buffer. Reuse an instance to reuse its
/// allocation pool and its glyph, path, shadow and mipmap caches.
#[derive(Debug)]
pub struct CpuRenderer {
    pool: Pool,
    images: ImageCache,
    /// Scratch for drawing upright pictures.
    rows: brush::RowBuffer,
    paths: PathCache,
    border_patterns: border_pattern::PatternCache,
    patches: patch::PatchCache,
    rounds: round_cache::ShapeCache,
    shadows: ShadowCache,
    lenses: lens::LensCache,
    glyph_cache: GlyphCache,
    glyph_source: Option<usize>,
    plans: Vec<LayerPlan>,
    backdrop_reads: Vec<(IntRect, ReadRegion)>,
    stack: Vec<usize>,
    rim_tiles: Vec<(IntRect, u8)>,
    rim_saved: Vec<u32>,
    threads: usize,
    bands: bands::Bands,
    snapshot: Snapshot,
    video: video::VideoScratch,
}

/// Releases cached resources after rendering.
fn warn_skipped_shader() {
    static WARNED: std::sync::Once = std::sync::Once::new();
    WARNED.call_once(|| {
        eprintln!("mara: skipping shader without a CPU version; its content still draws");
    });
}

impl Default for CpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuRenderer {
    /// Creates an empty renderer. Allocations are deferred until rendering.
    pub fn new() -> Self {
        Self {
            pool: Pool::default(),
            images: Cache::new(8 * 1024 * 1024),
            rows: brush::RowBuffer::default(),
            paths: PathCache::new(3584 * 1024),
            border_patterns: Cache::new(512 * 1024),
            patches: Cache::for_shapes(1024 * 1024),
            rounds: Cache::for_shapes(1024 * 1024),
            shadows: Cache::for_shapes(4 * 1024 * 1024),
            lenses: lens::cache(),
            glyph_cache: Cache::new(4 * 1024 * 1024),
            glyph_source: None,
            plans: Vec::new(),
            backdrop_reads: Vec::new(),
            stack: Vec::new(),
            rim_tiles: Vec::new(),
            rim_saved: Vec::new(),
            threads: 1,
            bands: bands::Bands::default(),
            snapshot: Snapshot::default(),
            video: video::VideoScratch::default(),
        }
    }

    /// Reports retained cache and pool memory and the last render's scratch peak.
    pub fn memory(&self) -> MemoryStats {
        let mut stats = MemoryStats {
            glyph_cache_bytes: self.glyph_cache.bytes(),
            image_cache_bytes: self.images.bytes(),
            path_cache_bytes: self.paths.bytes() + self.border_patterns.bytes(),
            patch_cache_bytes: self.patches.bytes() + self.rounds.bytes(),
            shadow_cache_bytes: self.shadows.bytes(),
            lens_cache_bytes: self.lenses.bytes(),
            video_bytes: self.video.bytes(),
            pooled_bytes: self.pool.bytes(),
            peak_scratch_bytes: self.pool.peak_in_use,
            traversal_bytes: self.plans.capacity() * size_of::<LayerPlan>()
                + self.backdrop_reads.capacity() * size_of::<(IntRect, ReadRegion)>()
                + self.stack.capacity() * size_of::<usize>()
                + self.rim_tiles.capacity() * size_of::<(IntRect, u8)>()
                + self.rim_saved.capacity() * size_of::<u32>()
                + self.pool.metadata_bytes()
                + self.rows.bytes()
                + self.bands.workers.capacity() * size_of::<bands::Worker>()
                + self.bands.renderers.capacity() * size_of::<Self>()
                + self.snapshot.capacity()
                    * (size_of::<(
                        mara_scene::GlyphKey,
                        Option<std::sync::Arc<mara_scene::GlyphBitmap>>,
                    )>() + 1),
            active_workers: self.bands.workers.iter().filter(|w| w.running()).count(),
        };
        for renderer in &self.bands.renderers {
            let lane = renderer.memory();
            stats.glyph_cache_bytes += lane.glyph_cache_bytes;
            stats.image_cache_bytes += lane.image_cache_bytes;
            stats.path_cache_bytes += lane.path_cache_bytes;
            stats.patch_cache_bytes += lane.patch_cache_bytes;
            stats.shadow_cache_bytes += lane.shadow_cache_bytes;
            stats.lens_cache_bytes += lane.lens_cache_bytes;
            stats.video_bytes += lane.video_bytes;
            stats.pooled_bytes += lane.pooled_bytes;
            stats.peak_scratch_bytes += lane.peak_scratch_bytes;
            stats.traversal_bytes += lane.traversal_bytes;
        }
        stats
    }

    /// Sets the maximum number of threads for large damage rectangles,
    /// including the calling thread. Defaults to one. Idle workers exit after
    /// three seconds. Filters, projections, backdrops and CPU shaders run on
    /// the calling thread to avoid replaying the same work in multiple bands.
    pub fn set_threads(&mut self, threads: usize) {
        self.threads = threads.clamp(1, 8);
        self.bands.workers.truncate(self.threads - 1);
        self.bands.renderers.truncate(self.threads - 1);
    }

    /// Releases the renderer's caches, scratch buffers and worker resources.
    /// The caller can invoke this when the window is idle or hidden.
    pub fn trim(&mut self) {
        let threads = self.threads;
        *self = Self::new();
        self.threads = threads;
    }

    /// Drops cached font rasters when replacing the fonts associated with IDs.
    pub fn clear_glyph_cache(&mut self) {
        self.glyph_cache = Cache::new(4 * 1024 * 1024);
        for lane in &mut self.bands.renderers {
            lane.clear_glyph_cache();
        }
    }

    /// Replays the scene into the damaged pixels. Invalid targets and
    /// unbalanced scenes leave the target untouched.
    pub fn render(
        &mut self,
        scene: &Scene,
        damage: &Damage,
        glyphs: &mut dyn GlyphSource,
        target: &mut Target<'_>,
    ) {
        self.render_regions(scene, damage.rects(scene.size), glyphs, target);
    }

    /// Repaints explicit rectangles, for hosts that track invalidations themselves.
    pub fn render_rects(
        &mut self,
        scene: &Scene,
        damage: &[IntRect],
        glyphs: &mut dyn GlyphSource,
        target: &mut Target<'_>,
    ) {
        self.render_regions(scene, damage.iter().copied(), glyphs, target);
    }

    fn render_regions(
        &mut self,
        scene: &Scene,
        damage: impl ExactSizeIterator<Item = IntRect>,
        glyphs: &mut dyn GlyphSource,
        target: &mut Target<'_>,
    ) {
        self.pool.begin_frame();
        for lane in &mut self.bands.renderers {
            lane.pool.peak_in_use = 0;
        }
        if damage.len() == 0 {
            return;
        }
        let Some(mut target) = target.surface(scene.size) else {
            return;
        };
        if self.plan(scene.ops(), target.rect).is_none() {
            return;
        }
        let identity = (glyphs as *mut dyn GlyphSource).cast::<()>() as usize;
        if self.glyph_source != Some(identity) {
            self.clear_glyph_cache();
            self.glyph_source = Some(identity);
        }
        let viewport = target.rect;
        let mut frame = Frame {
            viewport,
            glyphs: Glyphs::Source(glyphs),
        };
        let parallel = self.threads > 1 && bands::worth_splitting(scene.ops());
        let mut captured = false;
        for rect in damage {
            let dirty = intersect(rect, viewport);
            if dirty.is_empty() {
                continue;
            }
            if parallel && area(dirty) >= bands::MIN_PIXELS && dirty.height >= self.threads as i32 {
                if !captured {
                    self.capture_glyphs(scene, &mut frame.glyphs);
                    captured = true;
                }
                self.draw_bands(scene, &mut target, dirty, viewport);
            } else {
                self.draw_region(scene, &mut target, dirty, &mut frame);
            }
        }
        self.snapshot.clear();
        self.trim_transients();
    }

    fn trim_transients(&mut self) {
        self.glyph_cache.trim();
        self.paths.trim();
        self.border_patterns.trim();
        self.patches.trim();
        self.rounds.trim();
        self.images.trim();
        self.shadows.trim();
        self.lenses.trim();
    }

    fn capture_glyphs(&mut self, scene: &Scene, source: &mut Glyphs<'_>) {
        self.stack.clear();
        let mut isolated = 0;
        let root_opaque = scene.clear.to_premul_bgra8() >> 24 == 255;
        let mut image = false;
        for (i, op) in scene.ops().iter().enumerate() {
            match op {
                Op::PushLayer(layer) if layer.requires_offscreen() => {
                    self.stack.push(self.plans[i].end);
                    isolated += 1;
                }
                Op::PopLayer if self.stack.last() == Some(&i) => {
                    self.stack.pop();
                    isolated -= 1;
                }
                Op::Image(op) if isolated == 0 && !root_opaque && op.image.opaque => image = true,
                Op::Glyphs(run) => {
                    glyph::capture(
                        run,
                        isolated == 0 && root_opaque,
                        &mut self.glyph_cache,
                        source,
                        &mut self.snapshot,
                    );
                    if image && isolated == 0 {
                        glyph::capture(
                            run,
                            true,
                            &mut self.glyph_cache,
                            source,
                            &mut self.snapshot,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn draw_region(
        &mut self,
        scene: &Scene,
        target: &mut Surface<'_>,
        dirty: IntRect,
        frame: &mut Frame<'_>,
    ) {
        let clear = scene.clear.to_premul_bgra8();
        let work = self.read_region(dirty, frame.viewport);
        let pass = Pass {
            clip: ClipContext::new(work),
            background: None,
            opaque: clear >> 24 == 255,
        };
        if dirty == work {
            if !covered_by_first(scene.ops(), dirty) {
                target.clear(dirty, clear);
            }
            self.draw_ops(scene.ops(), 0, target, pass, frame);
        } else {
            // Replay the halo into scratch. Only the band's dirty rows are copied.
            let mut pixels = self.pool.take(area(work));
            pixels.fill(clear);
            let mut scratch = Surface::packed(work, &mut pixels);
            self.draw_ops(scene.ops(), 0, &mut scratch, pass, frame);
            target.copy(dirty, scratch.view());
            self.pool.give(pixels);
        }
    }

    fn draw_bands(
        &mut self,
        scene: &Scene,
        target: &mut Surface<'_>,
        dirty: IntRect,
        viewport: IntRect,
    ) {
        let mut bands = std::mem::take(&mut self.bands);
        let snapshot = std::mem::take(&mut self.snapshot);
        let glyphs = &snapshot;
        let count = self.threads;
        bands.workers.resize_with(count - 1, bands::Worker::default);
        bands.renderers.resize_with(count - 1, Self::new);
        let stride = target.stride;
        let mut rest = &mut target.pixels[dirty.y as usize * stride..];
        let mut jobs: Vec<Box<dyn FnOnce() + Send + '_>> = Vec::with_capacity(count - 1);
        let height = dirty.height / count as i32;
        let mut y = dirty.y;
        for lane in &mut bands.renderers {
            let (rows, remainder) = rest.split_at_mut(height as usize * stride);
            rest = remainder;
            let surface = IntRect::new(0, y, viewport.width, height);
            let band = IntRect::new(dirty.x, y, dirty.width, height);
            jobs.push(Box::new(move || {
                lane.pool.begin_frame();
                lane.plan(scene.ops(), viewport);
                let mut target = Surface {
                    rect: surface,
                    pixels: rows,
                    stride,
                };
                let mut frame = Frame {
                    viewport,
                    glyphs: Glyphs::Snapshot(glyphs),
                };
                lane.draw_region(scene, &mut target, band, &mut frame);
                lane.trim_transients();
            }));
            y += height;
        }
        let height = dirty.bottom() - y;
        bands::run(&mut bands.workers, jobs, || {
            let mut band = Surface {
                rect: IntRect::new(0, y, viewport.width, height),
                pixels: rest,
                stride,
            };
            let mut frame = Frame {
                viewport,
                glyphs: Glyphs::Snapshot(glyphs),
            };
            self.draw_region(
                scene,
                &mut band,
                IntRect::new(dirty.x, y, dirty.width, height),
                &mut frame,
            );
        });
        self.bands = bands;
        self.snapshot = snapshot;
    }

    fn read_region(&self, dirty: IntRect, viewport: IntRect) -> IntRect {
        if dirty == viewport {
            return dirty;
        }
        let mut work = dirty;
        // Walk backwards through painting order. An earlier backdrop can
        // supply samples to a later one, but a reader never feeds itself.
        for &(output, read) in self.backdrop_reads.iter().rev() {
            let touched = intersect(output, work);
            if !touched.is_empty() {
                work = union(work, read.apply(touched, viewport));
                if work == viewport {
                    break;
                }
            }
        }
        work
    }

    fn plan(&mut self, ops: &[Op], viewport: IntRect) -> Option<()> {
        self.plans.clear();
        self.plans.resize(ops.len(), LayerPlan::default());
        self.stack.clear();
        self.backdrop_reads.clear();
        for (i, op) in ops.iter().enumerate() {
            match op {
                Op::PushLayer(_) => self.stack.push(i),
                Op::PopLayer => {
                    let start = self.stack.pop()?;
                    let Op::PushLayer(layer) = &ops[start] else {
                        return None;
                    };
                    let plan = &mut self.plans[start];
                    plan.end = i;
                    let mut read = plan.descendants;
                    read.blends &= !layer.requires_offscreen();
                    read.blends |= layer.blend != mara_scene::BlendMode::Normal;
                    if let Some(backdrop) = &layer.backdrop {
                        read.add(ReadRegion {
                            halo: backdrop::reach(backdrop),
                            unlimited: backdrop::reads_anywhere(backdrop),
                            blends: false,
                        });
                    }
                    if read.halo > 0 || read.unlimited {
                        read.halo = read
                            .halo
                            .saturating_add(filter::filter_halo(&layer.filters));
                        read.unlimited |= layer.projection.is_some();
                    }
                    if let Some(&parent) = self.stack.last() {
                        self.plans[parent].descendants.add(read);
                    } else if read.halo > 0 || read.unlimited {
                        let output = layer
                            .projection
                            .and_then(|transform| {
                                crate::project::Projection::new(transform, layer.bounds, viewport)
                                    .map(|p| p.output)
                            })
                            .unwrap_or_else(|| bounds(layer.bounds));
                        self.backdrop_reads.push((output, read));
                    }
                }
                #[cfg(feature = "effects")]
                Op::Shader(op) => {
                    if let Some(&layer) = self.stack.last() {
                        self.plans[layer].effect =
                            self.plans[layer].effect.max(effects::layer_halo(op));
                    }
                }
                _ => {}
            }
        }
        self.stack.is_empty().then_some(())
    }
}

/// Whether the first operation paints every pixel of `rect` with one opaque
/// color, such as a window background, so clearing it first is wasted.
fn covered_by_first(ops: &[Op], rect: IntRect) -> bool {
    let Some(Op::Rect(first)) = ops.first() else {
        return false;
    };
    // A rectangle that a border draws together with it follows other rules.
    if matches!(ops.get(1), Some(Op::Border(border)) if border::shares_box(first, border)) {
        return false;
    }
    let area = first.shape.rect;
    matches!(first.brush, Brush::Solid(color) if color.a >= 1.0)
        && first.transform == Affine::IDENTITY
        && first.shape.radii == Corners::ZERO
        && area.x <= rect.x as f32
        && area.y <= rect.y as f32
        && area.right() >= rect.right() as f32
        && area.bottom() >= rect.bottom() as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::{Backdrop, Layer, RectOp, ShaderEffect, ShaderOp, Shape};
    use mara_types::{Color, Rect};
    use std::sync::Arc;

    struct NoGlyphs;

    impl GlyphSource for NoGlyphs {
        fn rasterize(&mut self, _key: &mara_scene::GlyphKey) -> Option<mara_scene::GlyphBitmap> {
            None
        }
    }

    #[test]
    fn gpu_only_shaders_are_skipped_while_content_still_draws() {
        let mut scene = Scene::new((32, 32), Color::WHITE);
        let full = Rect::new(0.0, 0.0, 32.0, 32.0);
        // Standalone GPU-only shader op is skipped without crashing.
        scene.push(Op::Shader(ShaderOp::new(
            full,
            ShaderEffect::new("fn effect() {}", Vec::new()),
        )));
        // Backdrop with GPU-only shader still renders the layer's child content.
        let mut backdrop = Backdrop::new(Shape::rect(full));
        backdrop.shader = Some(ShaderEffect::new("fn effect() {}", Vec::new()));
        let mut layer = Layer::new(full);
        layer.backdrop = Some(Arc::new(backdrop));
        scene.push_layer(layer);
        scene.push(Op::Rect(RectOp::new(
            Shape::rect(Rect::new(8.0, 8.0, 16.0, 16.0)),
            Color::hex(0xdc2626),
        )));
        scene.pop_layer();

        let mut pixels = vec![0u32; 32 * 32];
        let mut target = Target::new(&mut pixels, 32, 32);
        let mut renderer = CpuRenderer::new();
        renderer.render(&scene, &Damage::Full, &mut NoGlyphs, &mut target);

        assert_eq!(pixels[0], Color::WHITE.to_premul_bgra8());
        assert_eq!(pixels[16 * 32 + 16], Color::hex(0xdc2626).to_premul_bgra8());
    }
}
