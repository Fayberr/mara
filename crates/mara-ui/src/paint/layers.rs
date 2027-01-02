//! Compositing layers for effects and clips.

use super::HitClipGeom;
use super::brush::brush_for;
use super::contour::Contour;
use super::fragment::{inner_radii, scale_corners};
use super::geom::{physical_affine, snap_rect, snap_widths};
use crate::style::{PaintStyle, Paints, ResolvedClip};
use mara_scene::{
    Backdrop, BlendMode, Clip, FillRule, Filter, Glass, Layer, Mask, MaskMode, Op, Path, PathVerb,
    Shape,
};
use mara_types::{Affine, Corners, Insets, Point, Rect};
use std::sync::Arc;

fn scaled(filter: Filter, s: f32) -> Filter {
    match filter {
        Filter::Blur(sigma) => Filter::Blur(sigma * s),
        Filter::DropShadow {
            offset,
            blur,
            color,
        } => Filter::DropShadow {
            offset: Point::new(offset.x * s, offset.y * s),
            blur: blur * s,
            color,
        },
        other => other,
    }
}

/// How far a node's filters spread content, in logical pixels.
pub(crate) fn filter_reach(style: &PaintStyle) -> f32 {
    filters_reach(&style.filters.0)
}

/// How far filters spread content, in the pixels they are given in.
pub(crate) fn filters_reach(filters: &[Filter]) -> f32 {
    filters.iter().fold(0.0, |reach, filter| {
        reach
            + match *filter {
                Filter::Blur(sigma) => 3.0 * sigma,
                Filter::DropShadow { offset, blur, .. } => {
                    offset.x.abs().max(offset.y.abs()) + 3.0 * blur
                }
                _ => 0.0,
            }
    })
}

/// Whether the filters color what is transparent, and so all of the box.
pub(crate) fn filters_fill(style: &PaintStyle) -> bool {
    !style.filters.0.iter().all(Filter::keeps_transparent)
}

/// A hidden element has no backdrop effect, but still groups its children.
pub(crate) fn needs_layer(style: &PaintStyle, backdrop: bool) -> bool {
    style.opacity < 1.0
        || style.isolated()
        || style.blend != mara_scene::BlendMode::Normal
        || !style.filters.0.is_empty()
        || backdrop
        || style.mask().is_some()
        || changes(style)
}

/// Whether an effect changes what the element looks like.
fn changes(style: &PaintStyle) -> bool {
    #[cfg(feature = "effects")]
    return style.effect(crate::effect::EffectSlot::Over).is_some();
    #[cfg(not(feature = "effects"))]
    {
        let _ = style;
        false
    }
}

/// The layer for a node's effects. `area` is its border box in device pixels.
/// Bounds are filled in once the contents are known.
pub(crate) fn effect_layer(style: &PaintStyle, area: Rect, s: f32, has_backdrop: bool) -> Layer {
    let mut layer = Layer::new(Rect::ZERO);
    layer.opacity = style.opacity;
    layer.blend = style.blend;
    layer.isolated = style.isolated();
    layer.filters = style.filters.0.iter().map(|&f| scaled(f, s)).collect();
    if has_backdrop {
        let mut backdrop = Backdrop::new(Shape::new(
            area,
            scale_corners(style.radius, s),
            style.smoothing,
        ));
        if style.is_bent() {
            // What is round stays so here; the rest is cut off afterwards.
            let contour = style.contour(area, s);
            let round = |r: [f32; 4]| {
                let kept = |i: usize| if contour.bends[i] >= 1.0 { r[i] } else { 0.0 };
                corners(std::array::from_fn(kept))
            };
            backdrop.shape.radii = round(contour.rx);
            backdrop.radii_down = Some(round(contour.ry));
        } else if let Some(oval) = style.oval() {
            let oval = oval.contour(area, style.smoothing, s);
            backdrop.shape.radii = corners(oval.rx);
            backdrop.radii_down = Some(corners(oval.ry));
        }
        let blur = (style.backdrop_blur > 0.0).then_some(Filter::Blur(style.backdrop_blur * s));
        backdrop.filters = blur
            .into_iter()
            .chain(style.backdrop_filters.0.iter().map(|&f| scaled(f, s)))
            .collect();
        backdrop.glass = style.glass.map(|g| Glass {
            refraction: g.refraction * s,
            thickness: g.thickness * s,
            dispersion: g.dispersion * s,
            ..g
        });
        layer.backdrop = Some(Arc::new(backdrop));
    }
    layer.mask = match style.mask().map(|mask| &mask.0) {
        Some(Paints::One(mask)) => Some(Mask::new(brush_for(mask, area, s), MaskMode::Alpha)),
        // These are drawn at the end of the layer.
        Some(Paints::Many(_)) | None => None,
    };
    layer
}

pub(crate) fn transform_path(path: &Path, m: Affine) -> Path {
    let t = |p| m.transform_point(p);
    let mut out = Path::new();
    out.set_hard_edges(path.hard_edges());
    for verb in path.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => out.move_to(t(p)),
            PathVerb::LineTo(p) => out.line_to(t(p)),
            PathVerb::QuadTo(c, p) => out.quad_to(t(c), t(p)),
            PathVerb::CubicTo(a, b, p) => out.cubic_to(t(a), t(b), t(p)),
            PathVerb::Close => out.close(),
        };
    }
    out
}

fn corners([a, b, c, d]: [f32; 4]) -> Corners {
    Corners::new(a, b, c, d)
}

/// The middle of a border, as distances from the outside.
pub(crate) fn half(w: Insets) -> Insets {
    Insets::new(w.top * 0.5, w.right * 0.5, w.bottom * 0.5, w.left * 0.5)
}

/// The shape content of an overflow container is cut to, in logical pixels.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PaddingClip {
    pub rect: Rect,
    pub radii: Corners,
    /// How far oval corners reach down. The same as `radii` for circular ones.
    pub down: Corners,
    pub smoothing: f32,
    /// In place of all the others, for corners that radii do not describe.
    pub bent: Option<Contour>,
    /// The box stands between pixels, see [`Geometry::exact`](super::fragment::Geometry).
    pub exact: bool,
    /// Cut at the middle of the border, which is painted over the content afterwards.
    pub middle: bool,
}

impl PaddingClip {
    /// The padding box of a node, following its rounded corners.
    pub fn padding_box(rect: Rect, border: Insets, style: &PaintStyle) -> Self {
        if let Some(oval) = style.odd_contour(rect, 1.0) {
            let inner = oval.inset(border);
            return Self {
                rect: inner.rect,
                radii: corners(inner.rx),
                down: corners(inner.ry),
                smoothing: style.smoothing,
                bent: style.is_bent().then_some(inner),
                exact: false,
                middle: false,
            };
        }
        let radii = Shape::new(rect, style.radius, style.smoothing).normalized_radii();
        let radii = inner_radii(radii, border);
        Self {
            rect: rect.inset(border),
            radii,
            down: radii,
            smoothing: style.smoothing,
            bent: None,
            exact: false,
            middle: false,
        }
    }

    /// The same box cut at the middle of its border.
    pub fn to_middle(rect: Rect, border: Insets, style: &PaintStyle) -> Self {
        Self {
            middle: true,
            ..Self::padding_box(rect, half(border), style)
        }
    }

    /// The outline at `rect`, with radii `x` and `y` times as large.
    fn contour(&self, rect: Rect, x: f32, y: f32) -> Contour {
        if let Some(bent) = self.bent {
            return bent.scaled(rect, x, y);
        }
        let list = |c: Corners, by: f32| {
            [c.top_left, c.top_right, c.bottom_right, c.bottom_left].map(|r| r * by)
        };
        Contour {
            rect,
            rx: list(self.radii, x),
            ry: list(self.down, y),
            smoothing: self.smoothing,
            bends: [1.0; 4],
            moved: Insets::ZERO,
        }
        .fitted()
    }

    /// Whether a shape of the scene can be it.
    fn is_round(&self) -> bool {
        self.radii == self.down && self.bent.is_none()
    }

    /// Whether it cuts anything off the corners of its box.
    pub fn is_curved(&self) -> bool {
        self.radii != Corners::ZERO || self.down != Corners::ZERO || self.bent.is_some()
    }

    /// What pointers are cut to.
    pub fn hit(&self) -> HitClipGeom {
        if self.is_round() {
            return HitClipGeom::Shape(Shape::new(self.rect, self.radii, self.smoothing));
        }
        let path = self.contour(self.rect, 1.0, 1.0).path();
        HitClipGeom::Path(Arc::new(path), FillRule::NonZero)
    }

    /// The clip of a box at `outer` before scrolling, which `shift` device
    /// pixels of scrolling moved.
    pub fn layer(
        &self,
        affine: Affine,
        border: Insets,
        (outer, shift): (Rect, Point),
        s: f32,
        snap: bool,
    ) -> Layer {
        // Snap the same way the border is painted, so no seam shows.
        let boxed = match self.exact {
            true => Rect::new(outer.x * s, outer.y * s, outer.width * s, outer.height * s),
            false => snap_rect(outer, s),
        };
        let widths = snap_widths(border, s);
        let snapped = boxed
            .translate(Point::new(-shift.x, -shift.y))
            .inset(if self.middle { half(widths) } else { widths });
        let m = physical_affine(affine, s, snap);
        let mut layer = Layer::new(m.transform_rect(snapped));
        let [a, b, c, d, _, _] = m.0;
        let round = self.is_round();
        if b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0 {
            // A plain rectangle needs only the bounds.
            if self.radii != Corners::ZERO && round {
                let radii = scale_corners(self.radii, s * a.min(d));
                layer.clip = Some(Clip::Shape(Shape::new(layer.bounds, radii, self.smoothing)));
            } else if !round {
                let path = self.contour(layer.bounds, s * a, s * d).path();
                layer.clip = Some(Clip::Path(Arc::new(path), FillRule::NonZero));
            }
        } else {
            let path = transform_path(&self.contour(snapped, s, s).path(), m);
            layer.clip = Some(Clip::Path(Arc::new(path), FillRule::NonZero));
        }
        layer
    }
}

/// Rounds a device rectangle outward to whole physical pixels so anti-aliased
/// clip edges are never truncated.
pub(crate) fn round_out(rect: Rect) -> Rect {
    if rect.is_empty() {
        return Rect::ZERO;
    }
    Rect::from_ltrb(
        (rect.x + 1.0 / 64.0).floor(),
        (rect.y + 1.0 / 64.0).floor(),
        (rect.right() - 1.0 / 64.0).ceil(),
        (rect.bottom() - 1.0 / 64.0).ceil(),
    )
}

/// `shape` where `to` moves it, as a clip, with its bounds. It stays a shape if it can, which
/// renderers cut faster and more exactly than a path.
pub(crate) fn clip_shape(shape: Shape, to: Affine) -> (Clip, Rect) {
    let [a, b, c, d, _, _] = to.0;
    if shape.rect.is_empty() {
        return (Clip::Shape(Shape::rect(Rect::ZERO)), Rect::ZERO);
    }
    let axis_aligned = b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0;
    let uniform = (a - d).abs() <= 1e-4;
    if axis_aligned && (uniform || shape.radii == Corners::ZERO) {
        let rect = to.transform_rect(shape.rect);
        let radii = if shape.radii == Corners::ZERO {
            Corners::ZERO
        } else {
            scale_corners(shape.radii, a)
        };
        (Clip::Shape(Shape::new(rect, radii, shape.smoothing)), rect)
    } else {
        clip_path(&shape.to_path(), FillRule::NonZero, to)
    }
}

/// `path` where `to` moves it, as a clip, with its bounds.
pub(crate) fn clip_path(path: &Path, rule: FillRule, to: Affine) -> (Clip, Rect) {
    let path = transform_path(path, to);
    let bounds = path.bounds().unwrap_or(Rect::ZERO);
    (Clip::Path(Arc::new(path), rule), bounds)
}

/// Whether a mode takes away from what is below, which then should be a group of its own.
pub(crate) fn cuts(blend: BlendMode) -> bool {
    blend.shares().is_some() && blend != BlendMode::PlusLighter
}

/// Gives the layers of a group that also change what is below where they are empty the
/// `bounds` of the group. `ops` is what is in it. Layers that are only clips are no groups.
pub(crate) fn spread_clearing(ops: &mut [Op], bounds: Rect) {
    // For each open layer: whether it is in one with a surface of its own, or has one.
    let mut nested = Vec::new();
    for op in ops {
        match op {
            Op::PushLayer(layer) => {
                let own = nested.last() == Some(&true);
                if !own && layer.blend.clears_outside() {
                    layer.bounds = bounds;
                }
                nested.push(own || layer.requires_offscreen());
            }
            Op::PopLayer => {
                nested.pop();
            }
            _ => {}
        }
    }
}

/// Moves a layer of a node's own operations with a transform. Its bounds become whole pixels
/// again. A backdrop is left alone, as only elements have one.
pub(crate) fn transform_layer(layer: &mut Layer, to: Affine) {
    if let Some(mask) = &mut layer.mask {
        super::moved_brush::transform_brush(&mut mask.brush, to, layer.bounds);
    }
    layer.bounds = round_out(to.transform_rect(layer.bounds));
    transform_filters(layer, to);
    if let Some(clip) = &mut layer.clip {
        *clip = match clip {
            Clip::Shape(shape) => clip_shape(*shape, to).0,
            Clip::Path(path, rule) => clip_path(path, *rule, to).0,
        };
    }
}

/// Rescales a painted layer without changing what it clips or reads.
#[cfg(feature = "export")]
pub(super) fn scale_for_export(layer: &mut Layer, scale: f32, to: Affine) {
    if let Some(backdrop) = &mut layer.backdrop {
        let backdrop = Arc::make_mut(backdrop);
        backdrop.shape.rect = to.transform_rect(backdrop.shape.rect);
        backdrop.shape.radii = scale_corners(backdrop.shape.radii, scale);
        backdrop.radii_down = backdrop.radii_down.map(|r| scale_corners(r, scale));
        #[cfg(feature = "effects")]
        {
            backdrop.place = backdrop.place.map(|(shape, own)| (shape, to * own));
            if let Some(shader) = &mut backdrop.shader {
                scale_effect(shader, scale);
                // Its box is given before the scaling, so that logical pixels stay the same.
                if backdrop.place.is_none() && shader.element.is_some() {
                    let mut shape = backdrop.shape;
                    if let Some(back) = to.inverse() {
                        shape.rect = back.transform_rect(shape.rect);
                        shape.radii = scale_corners(shape.radii, 1.0 / scale);
                    }
                    backdrop.place = Some((shape, to));
                }
            }
        }
        backdrop.filters = backdrop.filters.iter().map(|&f| scaled(f, scale)).collect();
        if let Some(glass) = &mut backdrop.glass {
            glass.refraction *= scale;
            glass.thickness *= scale;
            glass.dispersion *= scale;
        }
    }
    if let Some(projection) = &mut layer.projection {
        *projection = super::geom::physical_homography(*projection, scale);
    }
    let bounds = to.transform_rect(layer.bounds);
    transform_layer(layer, to);
    // Transforming a canvas layer rounds its extent. A scaled picture should
    // preserve any fractional hard bounds in the source scene.
    layer.bounds = bounds;
}

/// Blurs and shadow offsets of a node's own layers follow its transform.
pub(crate) fn transform_filters(layer: &mut Layer, matrix: Affine) {
    if layer.filters.is_empty() || matrix == Affine::IDENTITY {
        return;
    }
    let [a, b, c, d, _, _] = matrix.0;
    let grow = (a * d - b * c).abs().sqrt();
    layer.filters = layer
        .filters
        .iter()
        .map(|&filter| match filter {
            Filter::Blur(sigma) => Filter::Blur(sigma * grow),
            Filter::DropShadow {
                offset,
                blur,
                color,
            } => Filter::DropShadow {
                offset: Point::new(a * offset.x + c * offset.y, b * offset.x + d * offset.y),
                blur: blur * grow,
                color,
            },
            other => other,
        })
        .collect();
}

/// Converts a local logical [`ResolvedClip`] into a device-space [`Clip`] and
/// its rounded-out integer device bounds.
pub(crate) fn device_clip(
    resolved: &ResolvedClip,
    to_device: Affine,
    reuse: Option<&Arc<Path>>,
) -> (Clip, Rect) {
    match resolved {
        ResolvedClip::Shape(shape) => match clip_shape(*shape, to_device) {
            (Clip::Path(path, rule), bounds) => {
                let path = reuse.filter(|p| **p == path).cloned().unwrap_or(path);
                (Clip::Path(path, rule), round_out(bounds))
            }
            (clip, bounds) => (clip, round_out(bounds)),
        },
        ResolvedClip::Path(path, rule) => {
            let dev_path = transform_path(path, to_device);
            let dev_bounds = dev_path.bounds().map_or(Rect::ZERO, round_out);
            let arc = reuse
                .filter(|p| ***p == dev_path)
                .cloned()
                .unwrap_or_else(|| Arc::new(dev_path));
            (Clip::Path(arc, *rule), dev_bounds)
        }
    }
}

/// An effect reads further in a picture that is exported larger.
#[cfg(all(feature = "export", feature = "effects"))]
pub(super) fn scale_effect(shader: &mut mara_scene::ShaderEffect, scale: f32) {
    if let Some(element) = &mut shader.element {
        Arc::make_mut(element).reach *= scale;
    }
}
