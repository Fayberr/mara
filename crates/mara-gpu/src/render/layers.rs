//! Layers: painting order dependencies, clips, offscreen groups and their
//! composite, ported from mara-cpu's layers.rs.

use mara_cpu::coverage::shares_box;
use mara_scene::{BlendMode, Clip, GlyphSource, Layer, MaskMode, Op, PathPaint};
use mara_types::{Affine, IntRect, Rect};

use super::backdrop::{reach, reads_anywhere};
use super::draw::{Geometry, byte};
use super::encode::Surface;
use super::filter::filter_halo;
use super::geom::{bounds, corners, intersect, outset, union, xywh};
use super::project::Projection;
use super::records::NONE;
use super::{Context, Renderer, path};
use crate::device::{Blend, Device, Draw, GpuError, Pipeline};
use crate::shader::Builtin;

/// How far outside a damaged rect a layer's effects read.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ReadRegion {
    pub(super) halo: i32,
    pub(super) unlimited: bool,
    /// A layer in it mixes with the same pixels of what it is drawn on.
    pub(super) blends: bool,
}

impl ReadRegion {
    fn add(&mut self, other: Self) {
        self.halo = self.halo.saturating_add(other.halo);
        self.unlimited |= other.unlimited;
        self.blends |= other.blends;
    }

    pub(super) fn apply(self, dirty: IntRect, limit: IntRect) -> IntRect {
        if self.unlimited {
            limit
        } else {
            let halo = self.halo.min(limit.width.max(limit.height));
            intersect(outset(dirty, halo), limit)
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LayerPlan {
    pub(super) end: usize,
    pub(super) descendants: ReadRegion,
    /// How far an effect reads that changes what is in the layer.
    #[cfg(feature = "effects")]
    pub(super) effect: i32,
}

/// A shape in device space: rect, radii and smoothing.
type DeviceShape = ([f32; 4], [f32; 4], f32);

/// The device areas of an offscreen layer.
pub(super) struct Offscreen {
    projection: Option<Projection>,
    visible: IntRect,
    /// What the layer's own target covers.
    pub(super) work: IntRect,
}

/// A finished layer and where it goes.
struct Composite<'a> {
    source: Surface,
    work: IntRect,
    visible: IntRect,
    projection: Option<&'a Projection>,
    /// The single surface the layer painted, see [`source_shape`].
    shape: Option<DeviceShape>,
}

/// A single painted surface already includes its own silhouette: compositing
/// it must not apply the same edge again (as mara-cpu).
fn source_shape(layer: &Layer, ops: &[Op]) -> Option<DeviceShape> {
    let surface = |shape, transform| Geometry::new(shape, transform)?.device_shape();
    match (layer.backdrop.as_ref(), ops) {
        (Some(backdrop), []) if backdrop.radii_down.is_none() => {
            surface(backdrop.shape, Affine::IDENTITY)
        }
        (None, [Op::Rect(fill), Op::Border(rim)])
            if shares_box(fill.shape, fill.transform, rim) =>
        {
            surface(rim.shape, rim.transform)
        }
        (None, [Op::Image(fill), Op::Border(rim)])
            if shares_box(fill.dest, fill.transform, rim) =>
        {
            surface(rim.shape, rim.transform)
        }
        (None, [Op::Rect(op)]) => surface(op.shape, op.transform),
        (None, [Op::Image(op)]) => surface(op.dest, op.transform),
        #[cfg(feature = "3d")]
        (None, [Op::Space(op)]) => surface(op.dest, op.transform),
        (None, [Op::Video(op)]) => surface(op.dest, op.transform),
        _ => None,
    }
}

const PROJECTED: u32 = 1;
const HAS_QUAD: u32 = 2;
const LUMINANCE: u32 = 4;

/// The mode of `composite.wgsl` that goes by [`BlendMode::shares`].
pub(super) const COVER_MODES: u32 = 16;

fn blend_index(mode: BlendMode) -> u32 {
    match mode {
        BlendMode::Normal => 0,
        BlendMode::Multiply => 1,
        BlendMode::Screen => 2,
        BlendMode::Overlay => 3,
        BlendMode::Darken => 4,
        BlendMode::Lighten => 5,
        BlendMode::ColorDodge => 6,
        BlendMode::ColorBurn => 7,
        BlendMode::HardLight => 8,
        BlendMode::SoftLight => 9,
        BlendMode::Difference => 10,
        BlendMode::Exclusion => 11,
        BlendMode::Hue => 12,
        BlendMode::Saturation => 13,
        BlendMode::Color => 14,
        BlendMode::Luminosity => 15,
        BlendMode::PlusLighter
        | BlendMode::In
        | BlendMode::Out
        | BlendMode::Atop
        | BlendMode::Xor
        | BlendMode::Erase
        | BlendMode::Keep => COVER_MODES,
    }
}

pub(super) fn push_vec4(out: &mut Vec<u8>, v: [f32; 4]) {
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
}

impl<D: Device> Renderer<D> {
    /// Matches layers and records what each needs to read, as mara-cpu.
    pub(super) fn plan(&mut self, ops: &[Op], viewport: IntRect) -> Option<()> {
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
                    read.blends |= layer.blend != BlendMode::Normal;
                    if let Some(backdrop) = &layer.backdrop {
                        read.add(ReadRegion {
                            halo: reach(backdrop),
                            // Application shaders may sample anywhere.
                            unlimited: reads_anywhere(backdrop),
                            blends: false,
                        });
                    }
                    if read.halo > 0 || read.unlimited {
                        read.halo = read.halo.saturating_add(filter_halo(&layer.filters));
                        read.unlimited |= layer.projection.is_some();
                    }
                    if let Some(&parent) = self.stack.last() {
                        self.plans[parent].descendants.add(read);
                    } else if read.halo > 0 || read.unlimited {
                        let output = layer
                            .projection
                            .and_then(|t| Projection::new(t, layer.bounds, viewport))
                            .map_or_else(|| bounds(layer.bounds), |p| p.output);
                        self.backdrop_reads.push((output, read));
                    }
                }
                #[cfg(feature = "effects")]
                Op::Shader(op) => {
                    if let Some(&layer) = self.stack.last() {
                        self.plans[layer].effect =
                            self.plans[layer].effect.max(super::custom::layer_halo(op));
                    }
                }
                _ => {}
            }
        }
        self.stack.is_empty().then_some(())
    }

    /// The region that must be redrawn so that `dirty` comes out right.
    pub(super) fn read_region(&self, dirty: IntRect, viewport: IntRect) -> IntRect {
        if dirty == viewport {
            return dirty;
        }
        let mut work = dirty;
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

    /// A record for `clip` over `parent`, restricted to `rect`, plus the
    /// layer's `edges` when its bounds are fractional. Path masks are pinned in
    /// the atlas until the caller pops them.
    pub(super) fn clip_record(
        &mut self,
        parent: u32,
        clip: Option<&Clip>,
        rect: IntRect,
        edges: Option<Rect>,
    ) -> Result<u32, GpuError> {
        Ok(match clip {
            None => match edges {
                Some(edges) => self.records.bounds_clip(parent, edges, false),
                None => parent,
            },
            Some(Clip::Shape(shape)) => self.records.shape_clip(parent, *shape, edges),
            Some(Clip::Path(shape, rule)) => {
                let key = path::path_key(shape, &PathPaint::Fill(*rule), Affine::IDENTITY, rect);
                let empty = |r: &mut Self| {
                    r.records
                        .bounds_clip(parent, edges.unwrap_or(Rect::from(rect)), true)
                };
                if key.rect.is_empty() {
                    return Ok(empty(self));
                }
                let Some(slot) = self.cached(|atlases, device| atlases.coverage(device, &key))?
                else {
                    return Ok(empty(self));
                };
                let record = self
                    .records
                    .path_clip(parent, key.rect, (slot.x, slot.y), edges);
                self.pinned.push((key, record));
                record
            }
        })
    }

    /// Whether the partly covered pixels of an in place layer may be grouped:
    /// it has an edge of its own, draws twice and reads nothing behind it.
    pub(super) fn groupable(&self, layer: &Layer, ops: &[Op], start: usize) -> bool {
        let desc = self.plans[start - 1].descendants;
        ops.len() >= 2
            && (layer.clip.is_some() || Rect::from(bounds(layer.bounds)) != layer.bounds)
            && desc.halo == 0
            && !desc.unlimited
    }

    pub(super) fn layer(
        &mut self,
        layer: &Layer,
        ops: &[Op],
        start: usize,
        context: Context,
        glyphs: &mut dyn GlyphSource,
    ) -> Result<(), GpuError> {
        let layer_bounds = bounds(layer.bounds);
        if layer_bounds.is_empty() || (byte(layer.opacity) == 0 && !layer.blend.clears_outside()) {
            return Ok(());
        }
        let fractional = Rect::from(layer_bounds) != layer.bounds;
        let pinned = self.pinned.len();
        if !layer.requires_offscreen() {
            let rect = intersect(layer_bounds, context.clip);
            if rect.is_empty() {
                return Ok(());
            }
            let edges = fractional.then_some(layer.bounds);
            if self.groupable(layer, ops, start)
                && self.try_rim_group(layer, ops, start, context, rect, edges, glyphs)?
            {
                self.pinned.truncate(pinned);
                return Ok(());
            }
            let node = self.clip_record(context.node, layer.clip.as_ref(), rect, edges)?;
            let inner = Context {
                clip: rect,
                node,
                ..context
            };
            let result = self.draw_ops(ops, start, inner, glyphs);
            self.pinned.truncate(pinned);
            return result;
        }

        let Some(Offscreen {
            projection,
            visible,
            work,
        }) = self.offscreen_area(layer, start, context.clip)
        else {
            return Ok(());
        };
        let surface = self.offscreen(work)?;
        self.enc.clear(surface, [0.0; 4]);
        if let Some(backdrop) = &layer.backdrop {
            self.backdrop(backdrop, surface, work, context.surface)?;
        }
        self.ancestors.push(context.surface);
        let inner = Context {
            surface,
            clip: work,
            node: NONE,
            opaque: false,
        };
        let drawn = self.draw_ops(ops, start, inner, glyphs);
        self.ancestors.pop();
        drawn?;
        let surface = self.filters(&layer.filters, surface, work, false)?;
        let source = match projection {
            None if layer.filters.is_empty() => source_shape(layer, ops),
            _ => None,
        };
        let composite = Composite {
            source: surface,
            work,
            visible,
            projection: projection.as_ref(),
            shape: source,
        };
        self.composite(layer, composite, context)?;
        self.pool.give(surface.texture);
        self.pinned.truncate(pinned);
        Ok(())
    }

    /// Where an offscreen layer drawn under `clip` paints; `None` when nothing
    /// of it shows. `start` is the index of its first op.
    pub(super) fn offscreen_area(
        &self,
        layer: &Layer,
        start: usize,
        clip: IntRect,
    ) -> Option<Offscreen> {
        let layer_bounds = bounds(layer.bounds);
        let projection = match layer.projection {
            Some(transform) => Some(Projection::new(transform, layer.bounds, clip)?),
            None => None,
        };
        let visible = intersect(clip, projection.as_ref().map_or(layer_bounds, |p| p.output));
        if visible.is_empty() {
            return None;
        }
        let needed = projection.as_ref().map_or(visible, |p| p.needed(visible));
        let halo = filter_halo(&layer.filters);
        #[cfg(feature = "effects")]
        let halo = halo.saturating_add(self.plans[start - 1].effect);
        let halo = halo.min(layer_bounds.width.max(layer_bounds.height));
        let filtered = intersect(layer_bounds, outset(needed, halo));
        let work = self.plans[start - 1]
            .descendants
            .apply(filtered, layer_bounds);
        (!work.is_empty()).then_some(Offscreen {
            projection,
            visible,
            work,
        })
    }

    /// A pooled target covering `rect` in device coordinates.
    pub(super) fn offscreen(&mut self, rect: IntRect) -> Result<Surface, GpuError> {
        let (texture, width, height) =
            self.pool
                .take(&mut self.device, rect.width as u32, rect.height as u32)?;
        Ok(Surface {
            texture,
            x: rect.x,
            y: rect.y,
            width,
            height,
        })
    }

    fn composite(
        &mut self,
        layer: &Layer,
        composite: Composite<'_>,
        context: Context,
    ) -> Result<(), GpuError> {
        let Composite {
            source,
            work,
            visible,
            projection,
            shape,
        } = composite;
        let edges = (projection.is_none() && Rect::from(bounds(layer.bounds)) != layer.bounds)
            .then_some(layer.bounds);
        let shares = layer.blend.shares();
        // The parent's clips are part of the layer's own chain, unless it is
        // projected or cuts what is below: then they apply to its output.
        let (parent_node, outer_node) = match projection.is_some() || shares.is_some() {
            false => (context.node, NONE),
            true => (NONE, context.node),
        };
        let node = self.clip_record(parent_node, layer.clip.as_ref(), work, edges)?;
        let (mask_record, image) = match &layer.mask {
            Some(mask) => {
                let ([paint], _) = self.paints([&mask.brush], Affine::IDENTITY, false)?;
                (paint.record, paint.image)
            }
            None => (NONE, None),
        };
        let mut flags = 0;
        let mut inverse = [[0.0; 4]; 3];
        let mut lines = [[0.0; 4]; 4];
        if let Some(p) = projection {
            flags |= PROJECTED;
            let h = p.inverse.0;
            inverse = [
                [h[0], h[1], h[2], 0.0],
                [h[3], h[4], h[5], 0.0],
                [h[6], h[7], h[8], 0.0],
            ];
            if let Some(quad) = p.quad {
                flags |= HAS_QUAD;
                lines = quad.map(|[a, b, c]| [a, b, c, 0.0]);
            }
        }
        if layer
            .mask
            .as_ref()
            .is_some_and(|m| m.mode == MaskMode::Luminance)
        {
            flags |= LUMINANCE;
        }

        let parent = context.surface;
        let mode = blend_index(layer.blend);
        let mut below = None;
        if mode != 0 {
            let copy = self.offscreen(visible)?;
            self.enc.copy(
                parent.texture,
                copy.texture,
                parent.scissor(visible),
                [0, 0],
            );
            below = Some(copy.texture);
        }

        let mut params = Vec::with_capacity(12 * 16);
        push_vec4(&mut params, corners(visible));
        push_vec4(&mut params, xywh(work));
        push_vec4(&mut params, [visible.x as f32, visible.y as f32, 0.0, 0.0]);
        for row in inverse {
            push_vec4(&mut params, row);
        }
        for line in lines {
            push_vec4(&mut params, line);
        }
        let b = layer.bounds;
        push_vec4(&mut params, [b.x, b.y, b.width, b.height]);
        for id in [mode, node, outer_node, mask_record] {
            params.extend_from_slice(&id.to_le_bytes());
        }
        let (rect, radii, smoothing) = shape.unwrap_or_default();
        let has_shape = f32::from(u8::from(shape.is_some()));
        push_vec4(
            &mut params,
            [layer.opacity, flags as f32, has_shape, smoothing],
        );
        push_vec4(&mut params, rect);
        push_vec4(&mut params, radii);
        let shares = shares.unwrap_or_default();
        let [[a, b], [c, d]] = shares.map(|share| share.map(|v| v as f32));
        push_vec4(&mut params, [a, b, c, d]);

        self.enc.target(parent);
        let params = self.enc.frame.block(&params);
        self.enc.draw(Draw {
            pipeline: Pipeline::Builtin(Builtin::Composite),
            blend: if mode == 0 {
                Blend::Over
            } else {
                Blend::Replace
            },
            textures: [
                None,
                Some(self.atlases.mask.texture),
                image,
                Some(source.texture),
                below,
            ],
            params: Some(params),
            app: None,
            instances: 0..1,
            scissor: parent.scissor(visible),
        });
        if let Some(below) = below {
            self.pool.give(below);
        }
        Ok(())
    }
}
