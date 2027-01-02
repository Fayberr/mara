use crate::CpuRenderer;
use crate::backdrop::Background;
use crate::brush::{Paint, brush_coverage};
use crate::draw::RUN;
use crate::filter::{filter_halo, filters};
use crate::path::{AlphaMask, MaskIdentity, path_mask};
use crate::pixel::{byte, composite, cover_composite, scale};
use crate::project::Projection;
use crate::round_cache::Edges;
use crate::shape::{Geometry, Round};
use crate::storage::{Surface, area, bounds, intersect, outset, point};
use mara_scene::{Clip, Layer, MaskMode, Op, PathPaint};
#[cfg(feature = "effects")]
use mara_scene::{ShaderEffect, ShaderOp};
use mara_types::{Affine, IntRect, Rect};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReadRegion {
    pub halo: i32,
    pub unlimited: bool,
    /// A layer in it mixes with the same pixels of what it is drawn on.
    pub blends: bool,
}

impl ReadRegion {
    pub fn add(&mut self, other: Self) {
        self.halo = self.halo.saturating_add(other.halo);
        self.unlimited |= other.unlimited;
        self.blends |= other.blends;
    }

    pub fn apply(self, dirty: IntRect, limit: IntRect) -> IntRect {
        if self.unlimited {
            limit
        } else {
            // Cap the expansion to the addressable extent before rounding
            // large effect parameters to integer pixel bounds.
            let halo = self.halo.min(limit.width.max(limit.height));
            intersect(outset(dirty, halo), limit)
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LayerPlan {
    pub end: usize,
    pub descendants: ReadRegion,
    /// How far an effect reads that changes what is in the layer.
    #[cfg(feature = "effects")]
    pub effect: i32,
}

pub(crate) struct Frame<'a> {
    pub viewport: IntRect,
    pub glyphs: crate::glyph::Glyphs<'a>,
}

#[derive(Clone, Copy)]
pub(crate) struct ClipContext<'a> {
    pub rect: IntRect,
    pub node: Option<&'a ClipNode<'a>>,
}

impl<'a> ClipContext<'a> {
    pub fn new(rect: IntRect) -> Self {
        Self { rect, node: None }
    }

    pub fn contained_edges(self, subject: Round) -> Option<&'a Edges> {
        let node = self.node?;
        if node.parent.is_none()
            && let Coverage::Shape(shape, Some(edges)) = &node.coverage
            && subject.contains_round(*shape)
            && node.bounds.is_none_or(|b| b.contains_round(*shape))
        {
            return Some(edges);
        }
        None
    }

    /// Without the clip if `shape`, moved by `transform`, stays where the
    /// clip covers every pixel, so that rows far from a round corner are
    /// painted as fast as under a square one. It depends only on the two
    /// shapes, so that a partial repaint decides as a full one does.
    pub fn clear_of(self, shape: Rect, transform: Affine) -> Self {
        let Some(node) = self.node else {
            return self;
        };
        let (None, None, Coverage::Shape(clip, _)) = (node.parent, node.bounds, &node.coverage)
        else {
            return self;
        };
        let within = bounds(clip.rect);
        if Rect::from(within) != clip.rect {
            return self;
        }
        // What reaches past the clip is cut by `rect` anyway.
        if intersect(self.rect, within) != self.rect {
            return self;
        }
        let drawn = intersect(bounds(transform.transform_rect(shape)), within);
        // Twice the radius, which also holds for a squircle's longer corner.
        let corner = |i: usize, right: bool, bottom: bool| {
            let (w, h) = (
                (clip.rx[i] * 2.0).ceil() as i32,
                (clip.ry[i] * 2.0).ceil() as i32,
            );
            let x = if right { within.right() - w } else { within.x };
            let y = if bottom {
                within.bottom() - h
            } else {
                within.y
            };
            !intersect(drawn, IntRect::new(x, y, w, h)).is_empty()
        };
        if !corner(0, false, false)
            && !corner(1, true, false)
            && !corner(2, true, true)
            && !corner(3, false, true)
        {
            Self::new(self.rect)
        } else {
            self
        }
    }

    #[inline]
    pub fn cover(self, x: i32, y: i32) -> f32 {
        self.intersect_cover(x, y, 1.0, None)
    }

    pub fn intersect_cover(self, x: i32, y: i32, coverage: f32, shape: Option<Round>) -> f32 {
        self.intersect(x, y, coverage, shape, None)
    }

    pub fn path_cover(self, x: i32, y: i32, mask: &AlphaMask) -> f32 {
        self.intersect(x, y, 1.0, None, Some(mask.identity()))
    }

    fn intersect(
        self,
        x: i32,
        y: i32,
        mut coverage: f32,
        mut shape: Option<Round>,
        mut path: Option<MaskIdentity>,
    ) -> f32 {
        if coverage <= 0.0 {
            return 0.0;
        }
        let mut node = self.node;
        while let Some(clip) = node {
            if let Coverage::Path(mask) = &clip.coverage
                && clip.bounds.is_none()
            {
                let identity = mask.identity();
                if path == Some(identity) {
                    node = clip.parent;
                    continue;
                }
                path = Some(identity);
            }
            let edge = clip.round();
            if let (Some(a), Some(b)) = (shape, edge) {
                if a != b {
                    if a.contains_round(b) {
                        let area = a.coverage(point(x, y), Affine::IDENTITY);
                        coverage *= if area > 0.0 {
                            (clip.cover(x, y) / area).min(1.0)
                        } else {
                            0.0
                        };
                        shape = Some(b);
                    } else if !b.contains_round(a) {
                        let p = point(x, y);
                        let a_area = a.coverage(p, Affine::IDENTITY);
                        let b_area = clip.cover(x, y);
                        coverage *= if a_area == 0.0 {
                            0.0
                        } else if a_area == 1.0 || b_area == 0.0 || b_area == 1.0 {
                            b_area
                        } else {
                            (crate::shape_coverage::intersection(a, b, p, Affine::IDENTITY)
                                / a_area)
                                .min(1.0)
                        };
                        shape = None;
                    }
                }
            } else {
                coverage *= clip.cover(x, y);
                shape = shape.or(edge);
            }
            if coverage == 0.0 {
                break;
            }
            node = clip.parent;
        }
        coverage
    }

    pub fn single_path_mask(self) -> Option<&'a AlphaMask> {
        let node = self.node?;
        if node.parent.is_none()
            && node.bounds.is_none()
            && let Coverage::Path(mask) = &node.coverage
        {
            return Some(mask);
        }
        None
    }

    pub fn active_span(self, y: i32) -> (i32, i32) {
        let (mut start, mut end) = (i32::MIN, i32::MAX);
        let mut node = self.node;
        while let Some(clip) = node {
            let (s, e) = clip.active_span(y);
            (start, end) = (start.max(s), end.min(e));
            if start >= end {
                return (0, 0);
            }
            node = clip.parent;
        }
        (start, end)
    }

    /// The pixels `x` of row `y` that every clip covers fully, as `[start, end)`.
    pub fn full_span(self, y: i32) -> (i32, i32) {
        let (mut start, mut end) = (i32::MIN, i32::MAX);
        let mut node = self.node;
        while let Some(clip) = node {
            let (s, e) = clip.full_span(y);
            (start, end) = (start.max(s), end.min(e));
            node = clip.parent;
        }
        (start, end.max(start))
    }
}

#[derive(Clone)]
pub(crate) enum Coverage {
    Full,
    Empty,
    Shape(Round, Option<Edges>),
    Path(Arc<AlphaMask>),
}

impl Coverage {
    /// The edge of the layer if it cuts pixels in part. One that the clip stays
    /// within takes nothing more away, and would be worked out for every pixel.
    fn cut_by(&self, layer: Rect) -> Option<Round> {
        let edge = Round::new(layer.into());
        let within = matches!(self, Self::Shape(shape, _) if edge.contains_round(*shape));
        (!within && Rect::from(bounds(layer)) != layer).then_some(edge)
    }
}

pub(crate) struct ClipNode<'a> {
    pub(crate) parent: Option<&'a ClipNode<'a>>,
    pub(crate) coverage: Coverage,
    pub(crate) bounds: Option<Round>,
}

impl ClipNode<'_> {
    fn round(&self) -> Option<Round> {
        match self.coverage {
            Coverage::Shape(shape, _) if self.bounds.is_none_or(|b| b.contains_round(shape)) => {
                Some(shape)
            }
            Coverage::Full => self.bounds,
            _ => None,
        }
    }

    pub(crate) fn full_span(&self, y: i32) -> (i32, i32) {
        let of = |shape: Round| shape.solid_span(y);
        let edge = self.bounds.map_or((i32::MIN, i32::MAX), of);
        let clip = match &self.coverage {
            Coverage::Full => (i32::MIN, i32::MAX),
            Coverage::Empty => (0, 0),
            Coverage::Path(mask) => mask.full_span(y),
            Coverage::Shape(round, edges) => edges
                .as_ref()
                .and_then(|e| e.row(y))
                .map_or_else(|| of(*round), |r| r.solid_span()),
        };
        (edge.0.max(clip.0), edge.1.min(clip.1))
    }

    fn active_span(&self, y: i32) -> (i32, i32) {
        let edge = self.bounds.map_or((i32::MIN, i32::MAX), |shape| {
            let b = bounds(shape.rect);
            (b.x, b.right())
        });
        let clip = match &self.coverage {
            Coverage::Full => (i32::MIN, i32::MAX),
            Coverage::Empty => (0, 0),
            Coverage::Path(mask) => mask.active_span(y),
            Coverage::Shape(_, Some(edges)) => edges.row(y).map_or((0, 0), |r| r.active_span()),
            Coverage::Shape(round, None) => {
                let b = bounds(round.rect);
                (b.x, b.right())
            }
        };
        (edge.0.max(clip.0), edge.1.min(clip.1))
    }

    pub(crate) fn cover(&self, x: i32, y: i32) -> f32 {
        let shape = |shape: Round| shape.coverage(point(x, y), Affine::IDENTITY);
        let edge = self.bounds.map_or(1.0, shape);
        let clip = match &self.coverage {
            Coverage::Full => 1.0,
            Coverage::Empty => 0.0,
            Coverage::Shape(round, edges) => edges
                .as_ref()
                .map_or_else(|| shape(*round), |edges| edges.at(x, y)),
            Coverage::Path(path) => f32::from(path.get(x, y)) * (1.0 / 255.0),
        };
        edge.min(clip)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Pass<'a> {
    pub clip: ClipContext<'a>,
    pub background: Option<&'a Background<'a>>,
    pub opaque: bool,
}

impl CpuRenderer {
    pub(crate) fn draw_ops(
        &mut self,
        ops: &[Op],
        start: usize,
        dst: &mut Surface<'_>,
        pass: Pass<'_>,
        frame: &mut Frame<'_>,
    ) {
        let mut image = crate::storage::EMPTY;
        let mut i = 0;
        while let Some(op) = ops.get(i) {
            match op {
                Op::PushLayer(layer) => {
                    let plan = self.plans[start + i];
                    let end = plan.end - start;
                    self.layer(layer, &ops[i + 1..end], start + i + 1, dst, pass, frame);
                    i = end;
                }
                Op::PopLayer => break,
                Op::Rect(op) => {
                    if let Some(Op::Border(border)) = ops.get(i + 1)
                        && crate::border::shares_box(op, border)
                    {
                        self.border(
                            border,
                            Some(crate::border::BoxFill::Brush(&op.brush)),
                            dst,
                            pass.clip.clear_of(border.shape.rect, border.transform),
                        );
                        i += 2;
                        continue;
                    }
                    let count = crate::draw::rect_batch(&ops[i..], dst, pass.clip);
                    if count == 0 {
                        self.rect(op, dst, pass.clip.clear_of(op.shape.rect, op.transform));
                        if !pass.opaque
                            && pass.clip.node.is_none()
                            && image.is_empty()
                            && matches!(op.brush, mara_scene::Brush::Solid(c) if c.a >= 1.0)
                            && op.transform == Affine::IDENTITY
                            && op.shape.radii == mara_types::Corners::ZERO
                            && op.shape.rect.x.fract() == 0.0
                            && op.shape.rect.y.fract() == 0.0
                            && op.shape.rect.width.fract() == 0.0
                            && op.shape.rect.height.fract() == 0.0
                        {
                            image = bounds(op.shape.rect);
                        }
                    } else {
                        i += count;
                        continue;
                    }
                }
                Op::Border(op) => {
                    let clip = pass.clip.clear_of(op.shape.rect, op.transform);
                    self.border(op, None, dst, clip);
                }
                Op::Path(op) => self.path(op, dst, pass.clip),
                Op::Shadow(op) => {
                    if let Some(Op::Shadow(inner)) = ops.get(i + 1)
                        && crate::shadow::shares_hard_ring(op, inner)
                    {
                        let covered = crate::shadow_box::under_box(inner, &ops[i + 2..], |at| {
                            self.plans[start + i + 2 + at].end - (start + i + 2)
                        });
                        self.shadow_ring(op, inner, covered, dst, pass.clip);
                        i += 2;
                        continue;
                    }
                    let covered = crate::shadow_box::under_box(op, &ops[i + 1..], |at| {
                        self.plans[start + i + 1 + at].end - (start + i + 1)
                    });
                    self.shadow(op, covered, dst, pass.clip);
                }
                Op::Image(op) => {
                    if let Some(Op::Border(border)) = ops.get(i + 1)
                        && crate::border::shares_shape(op.dest, op.transform, border)
                    {
                        self.border(
                            border,
                            Some(crate::border::BoxFill::Image(op)),
                            dst,
                            pass.clip,
                        );
                        i += 1;
                    } else {
                        self.image(op, dst, pass.clip);
                    }
                    if start == 0 && !pass.opaque {
                        let proof = crate::draw::image_opaque_rect(op);
                        if !proof.is_empty() {
                            image = proof;
                        }
                    }
                }
                Op::Glyphs(op) => {
                    let opaque = pass.opaque
                        || (!image.is_empty() && self.glyphs_inside(op, image, &mut frame.glyphs));
                    self.glyphs(op, dst, pass.clip, &mut frame.glyphs, opaque);
                }
                #[cfg(feature = "effects")]
                Op::Shader(ShaderOp {
                    effect:
                        ShaderEffect {
                            element: Some(effect),
                            ..
                        },
                    ..
                }) => {
                    if let Op::Shader(op) = op {
                        self.element_effect(effect, op, dst, pass.clip);
                    }
                }
                Op::Shader(op) => Self::shader(op, dst, pass.clip),
                Op::Video(op) => self.video(op, dst, pass.clip),
                // 3D needs a graphics card.
                #[cfg(feature = "3d")]
                Op::Space(op) => self.rect(&op.plain(), dst, pass.clip),
            }
            i += 1;
        }
    }

    fn coverage(&mut self, clip: Option<&Clip>, rect: IntRect) -> Coverage {
        match clip {
            None => Coverage::Full,
            Some(Clip::Shape(shape)) => {
                let round = Round::new(*shape);
                let edges = Geometry::from_round(round, Affine::IDENTITY)
                    .and_then(|geom| Edges::new(&mut self.rounds, geom));
                Coverage::Shape(round, edges)
            }
            Some(Clip::Path(path, rule)) => path_mask(
                &mut self.paths,
                path,
                &PathPaint::Fill(*rule),
                Affine::IDENTITY,
                rect,
            )
            .map_or(Coverage::Empty, Coverage::Path),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layer(
        &mut self,
        layer: &Layer,
        ops: &[Op],
        start: usize,
        dst: &mut Surface<'_>,
        pass: Pass<'_>,
        frame: &mut Frame<'_>,
    ) {
        let layer_bounds = bounds(layer.bounds);
        if layer_bounds.is_empty() || (byte(layer.opacity) == 0 && !layer.blend.clears_outside()) {
            return;
        }
        if ops.is_empty()
            && pass.opaque
            && pass.background.is_none()
            && pass.clip.node.is_none()
            && layer.opacity == 1.0
            && layer.blend == mara_scene::BlendMode::Normal
            && layer.projection.is_none()
            && layer.mask.is_none()
            && layer.clip.is_none()
            && layer.filters.is_empty()
            && pass.clip.rect == frame.viewport
            && dst.rect == frame.viewport
            && dst.stride == frame.viewport.width as usize
            && Rect::from(frame.viewport) == layer.bounds
            && let Some(backdrop) = &layer.backdrop
            && backdrop.glass.is_none()
            && backdrop.shader.is_none()
            && backdrop.shape.rect == layer.bounds
            && Round::backdrop(backdrop).is_rect()
            && backdrop.filters.iter().all(|f| f.keeps_opaque())
        {
            let len = crate::storage::area(dst.rect);
            filters(
                &backdrop.filters,
                dst.rect,
                &mut dst.pixels[..len],
                true,
                &mut self.pool,
            );
            return;
        }
        if !layer.requires_offscreen() {
            let rect = intersect(layer_bounds, pass.clip.rect);
            if rect.is_empty() {
                return;
            }
            let coverage = self.coverage(layer.clip.as_ref(), rect);
            let node = ClipNode {
                parent: pass.clip.node,
                bounds: coverage.cut_by(layer.bounds),
                coverage,
            };
            let clip = if matches!(node.coverage, Coverage::Full) && node.bounds.is_none() {
                ClipContext {
                    rect,
                    node: pass.clip.node,
                }
            } else {
                ClipContext {
                    rect,
                    node: Some(&node),
                }
            };
            let desc = self.plans[start - 1].descendants;
            if (!matches!(node.coverage, Coverage::Full) || node.bounds.is_some())
                && !matches!(node.coverage, Coverage::Empty)
                && desc.halo == 0
                && !desc.unlimited
                && self.try_rim_group(ops, start, dst, pass, (layer_bounds, rect), &node, frame)
            {
                return;
            }
            self.draw_ops(ops, start, dst, Pass { clip, ..pass }, frame);
            return;
        }

        let projection = if let Some(transform) = layer.projection {
            let Some(projection) = Projection::new(transform, layer.bounds, pass.clip.rect) else {
                return;
            };
            Some(projection)
        } else {
            None
        };
        let visible = intersect(
            pass.clip.rect,
            projection.as_ref().map_or(layer_bounds, |p| p.output),
        );
        if visible.is_empty() {
            return;
        }
        let needed = projection.as_ref().map_or(visible, |p| p.needed(visible));
        let halo = filter_halo(&layer.filters);
        #[cfg(feature = "effects")]
        let halo = halo.saturating_add(self.plans[start - 1].effect);
        let halo = halo.min(layer_bounds.width.max(layer_bounds.height));
        let filtered_area = intersect(layer_bounds, outset(needed, halo));
        let desc = self.plans[start - 1].descendants;
        let work = desc.apply(filtered_area, layer_bounds);
        if work.is_empty() {
            return;
        }
        let mut pixels = self.pool.take(area(work));
        pixels.fill(0);
        let inherited = Background {
            view: dst.view(),
            ancestor: pass.background,
        };
        let mut offscreen = Surface::packed(work, &mut pixels);
        if let Some(backdrop) = &layer.backdrop {
            self.backdrop(backdrop, &mut offscreen, &inherited, frame.viewport);
            #[cfg(feature = "effects")]
            self.backdrop_stand_in(backdrop, &mut offscreen);
        }
        self.draw_ops(
            ops,
            start,
            &mut offscreen,
            Pass {
                clip: ClipContext::new(work),
                background: Some(&inherited),
                opaque: false,
            },
            frame,
        );
        filters(&layer.filters, work, &mut pixels, false, &mut self.pool);

        let coverage = self.coverage(layer.clip.as_ref(), work);
        let node = ClipNode {
            parent: None,
            bounds: (projection.is_none())
                .then(|| coverage.cut_by(layer.bounds))
                .flatten(),
            coverage,
        };
        // A single painted surface already includes its own silhouette.
        // Compositing opacity or a blend mode must not reapply the same edge.
        let source_shape = if layer.filters.is_empty() && projection.is_none() {
            match (layer.backdrop.as_ref(), ops) {
                (Some(backdrop), []) => {
                    (backdrop.radii_down.is_none()).then(|| Round::new(backdrop.shape))
                }
                (None, [Op::Rect(fill), Op::Border(rim)])
                    if crate::border::shares_box(fill, rim) =>
                {
                    crate::shape::Geometry::new(rim.shape, rim.transform)
                        .and_then(crate::shape::Geometry::device_round)
                }
                (None, [Op::Image(fill), Op::Border(rim)])
                    if crate::border::shares_shape(fill.dest, fill.transform, rim) =>
                {
                    crate::shape::Geometry::new(rim.shape, rim.transform)
                        .and_then(crate::shape::Geometry::device_round)
                }
                (None, [Op::Rect(op)]) => crate::shape::Geometry::new(op.shape, op.transform)
                    .and_then(crate::shape::Geometry::device_round),
                (None, [Op::Image(op)]) => crate::shape::Geometry::new(op.dest, op.transform)
                    .and_then(crate::shape::Geometry::device_round),
                #[cfg(feature = "3d")]
                (None, [Op::Space(op)]) => crate::shape::Geometry::new(op.dest, op.transform)
                    .and_then(crate::shape::Geometry::device_round),
                (None, [Op::Video(op)]) => crate::shape::Geometry::new(op.dest, op.transform)
                    .and_then(crate::shape::Geometry::device_round),
                _ => None,
            }
        } else {
            None
        };
        let composite_clip = ClipNode {
            parent: pass.clip.node,
            coverage: node.coverage.clone(),
            bounds: node.bounds,
        };
        let composite_clip = ClipContext {
            rect: visible,
            node: Some(&composite_clip),
        };
        let mask = layer.mask.as_ref().map(|m| {
            (
                Paint::new(&m.brush, Affine::IDENTITY, &mut self.images),
                m.mode,
            )
        });
        let sample_mask = |x, y| {
            mask.as_ref().map_or(1.0, |(paint, mode)| {
                brush_coverage(
                    paint.sample(point(x, y), x, y),
                    *mode == MaskMode::Luminance,
                )
            })
        };
        let mut src = Surface::packed(work, &mut pixels);
        if projection.is_some() && (!matches!(node.coverage, Coverage::Full) || mask.is_some()) {
            for y in work.y..work.bottom() {
                for (i, dst) in src.row_mut(work.x, y, work.width).iter_mut().enumerate() {
                    let x = work.x + i as i32;
                    *dst = scale(*dst, byte(node.cover(x, y) * sample_mask(x, y)));
                }
            }
        }
        let src = src.view();
        if let Some(shares) = layer.blend.shares() {
            // What cuts the layer itself takes from it. The clips around it do not: outside
            // of them what is below stays.
            let own = ClipContext {
                rect: visible,
                node: Some(&node),
            };
            for y in visible.y..visible.bottom() {
                let row = dst.row_mut(visible.x, y, visible.width);
                for (x, dst) in (visible.x..).zip(row) {
                    let (color, cover) = if let Some(p) = &projection {
                        p.sample(point(x, y))
                            .map_or((0, 0.0), |(at, cover)| (src.sample(at, true), cover))
                    } else {
                        let color = src.get(x, y);
                        let cover = match source_shape {
                            _ if color == 0 => 0.0,
                            None => own.cover(x, y),
                            Some(shape) => {
                                let area = shape.coverage(point(x, y), Affine::IDENTITY);
                                let cut = own.intersect_cover(x, y, area, Some(shape));
                                if area > 0.0 { cut / area } else { 0.0 }
                            }
                        };
                        (color, cover * sample_mask(x, y))
                    };
                    if color == 0 && *dst == 0 {
                        continue;
                    }
                    let color = scale(color, byte(layer.opacity * cover));
                    let outer = byte(pass.clip.cover(x, y));
                    *dst = cover_composite(color, *dst, shares, outer);
                }
            }
            self.pool.give(pixels);
            return;
        }
        if projection.is_none()
            && pass.clip.node.is_none()
            && matches!(node.coverage, Coverage::Full)
            && node.bounds.is_none()
            && mask.is_none()
            && layer.opacity == 1.0
            && layer.blend == mara_scene::BlendMode::Normal
        {
            for y in visible.y..visible.bottom() {
                let input = src.row(visible.x, y, visible.width);
                crate::simd::over_span(dst.row_mut(visible.x, y, visible.width), input);
            }
            self.pool.give(pixels);
            return;
        }
        if let Some(p) = &projection {
            for y in visible.y..visible.bottom() {
                let row = dst.row_mut(visible.x, y, visible.width);
                for (x, dst) in (visible.x..).zip(row) {
                    let Some((source, coverage)) = p.sample(point(x, y)) else {
                        continue;
                    };
                    let color = src.sample(source, true);
                    let q = byte(layer.opacity * coverage * pass.clip.cover(x, y));
                    *dst = composite(scale(color, q), *dst, layer.blend);
                }
            }
            self.pool.give(pixels);
            return;
        }
        let cover = |x, y| {
            source_shape.map_or_else(
                || composite_clip.cover(x, y),
                |shape| {
                    let area = shape.coverage(point(x, y), Affine::IDENTITY);
                    if area > 0.0 {
                        composite_clip.intersect_cover(x, y, area, Some(shape)) / area
                    } else {
                        0.0
                    }
                },
            )
        };
        let plain =
            mask.is_none() && layer.opacity == 1.0 && layer.blend == mara_scene::BlendMode::Normal;
        let mut tints = [0; RUN];
        for y in visible.y..visible.bottom() {
            let (from, to) = composite_clip.active_span(y);
            let (from, to) = (from.max(visible.x), to.min(visible.right()));
            // Where every clip is full, only the mask and the opacity are left.
            let (full_from, full_to) = composite_clip.full_span(y);
            for x in (from..to).step_by(RUN) {
                let count = (to - x).min(RUN as i32);
                let input = src.row(x, y, count);
                if input.iter().all(|&color| color == 0) {
                    continue;
                }
                let row = dst.row_mut(x, y, count);
                if plain && full_from <= x && x + count <= full_to {
                    crate::simd::over_span(row, input);
                    continue;
                }
                if mask.is_none()
                    && layer.blend == mara_scene::BlendMode::Normal
                    && full_from <= x
                    && x + count <= full_to
                {
                    let faded = &mut tints[..count as usize];
                    crate::simd::scale_span(faded, input, byte(layer.opacity));
                    crate::simd::over_span(row, faded);
                    continue;
                }
                if let Some((paint, _)) = &mask {
                    paint.fill_row(x, y, &mut tints[..count as usize]);
                }
                for (i, (dst, &color)) in row.iter_mut().zip(input).enumerate() {
                    if color == 0 {
                        continue;
                    }
                    let x = x + i as i32;
                    let cover = if x >= full_from && x < full_to {
                        1.0
                    } else {
                        cover(x, y)
                    };
                    let tint = mask.as_ref().map_or(1.0, |(_, mode)| {
                        brush_coverage(tints[i], *mode == MaskMode::Luminance)
                    });
                    let q = byte(layer.opacity * (cover * tint));
                    *dst = composite(scale(color, q), *dst, layer.blend);
                }
            }
        }
        self.pool.give(pixels);
    }
}
