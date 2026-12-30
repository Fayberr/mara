//! Compositing layers for effects and clips.

use super::brush::brush_for;
use super::fragment::{inner_radii, scale_corners};
use super::geom::{physical_affine, snap_rect, snap_width};
use crate::style::PaintStyle;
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

/// How far filters spread content, in logical pixels.
pub(crate) fn filter_reach(style: &PaintStyle) -> f32 {
    style.filters.0.iter().fold(0.0, |reach, filter| {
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
        || style.mask.is_some()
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
        .mask
        .as_ref()
        .map(|mask| Mask::new(brush_for(mask, area, s), MaskMode::Alpha));
    layer
}

pub(super) fn transform_path(path: &Path, m: Affine) -> Path {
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
#[derive(Clone, Copy)]
pub(crate) struct ClipShape {
    pub rect: Rect,
    pub radii: Corners,
    pub smoothing: f32,
}

impl ClipShape {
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
