//! Compositing layers for effects and clips.

use super::brush::brush_for;
use super::fragment::{inner_radii, scale_corners};
use super::geom::{physical_affine, snap_rect, snap_width};
use crate::style::{PaintStyle, ResolvedClip};
use mara_scene::{
    Backdrop, Clip, FillRule, Filter, Glass, Layer, Mask, MaskMode, Path, PathVerb, Shape,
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

/// A hidden element has no backdrop effect, but still groups its children.
pub(crate) fn needs_layer(style: &PaintStyle, backdrop: bool) -> bool {
    style.opacity < 1.0
        || style.blend != mara_scene::BlendMode::Normal
        || !style.filters.0.is_empty()
        || backdrop
        || style.mask().is_some()
}

/// The layer for a node's effects. `area` is its border box in device pixels.
/// Bounds are filled in once the contents are known.
pub(crate) fn effect_layer(style: &PaintStyle, area: Rect, s: f32, has_backdrop: bool) -> Layer {
    let mut layer = Layer::new(Rect::ZERO);
    layer.opacity = style.opacity;
    layer.blend = style.blend;
    layer.filters = style.filters.0.iter().map(|&f| scaled(f, s)).collect();
    if has_backdrop {
        let mut backdrop = Backdrop::new(Shape::new(
            area,
            scale_corners(style.radius, s),
            style.smoothing,
        ));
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
    layer.mask = style
        .mask()
        .map(|mask| Mask::new(brush_for(mask, area, s), MaskMode::Alpha));
    layer
}

pub(crate) fn transform_path(path: &Path, m: Affine) -> Path {
    let t = |p| m.transform_point(p);
    let mut out = Path::new();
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

/// The shape content of an overflow container is cut to, in logical pixels.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PaddingClip {
    pub rect: Rect,
    pub radii: Corners,
    pub smoothing: f32,
}

impl PaddingClip {
    /// The padding box of a node, following its rounded corners.
    pub fn padding_box(rect: Rect, border: Insets, style: &PaintStyle) -> Self {
        let radii = Shape::new(rect, style.radius, style.smoothing).normalized_radii();
        Self {
            rect: rect.inset(border),
            radii: inner_radii(radii, border),
            smoothing: style.smoothing,
        }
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
        let snapped = snap_rect(outer, s)
            .translate(Point::new(-shift.x, -shift.y))
            .inset(Insets::new(
                snap_width(border.top, s),
                snap_width(border.right, s),
                snap_width(border.bottom, s),
                snap_width(border.left, s),
            ));
        let m = physical_affine(affine, s, snap);
        let mut layer = Layer::new(m.transform_rect(snapped));
        let [a, b, c, d, _, _] = m.0;
        if b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0 {
            // A plain rectangle needs only the bounds.
            if self.radii != Corners::ZERO {
                let radii = scale_corners(self.radii, s * a.min(d));
                layer.clip = Some(Clip::Shape(Shape::new(layer.bounds, radii, self.smoothing)));
            }
        } else {
            let shape = Shape::new(snapped, scale_corners(self.radii, s), self.smoothing);
            let path = transform_path(&shape.to_path(), m);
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
