//! Pixel snapping and transforms.

use crate::style::PaintStyle;
use mara_types::{Affine, Homography, Insets, Point, Rect, Transform3d};

/// The whole pixel an edge falls on.
pub(super) fn pixel(edge: f32) -> f32 {
    // The same edge reached over two sums, a box's own place or its parent's
    // plus a border, can miss half a pixel by a hair on one of them. Rounded
    // to 1/256 first, both count as the half and land together.
    // Halves go up on both sides of zero, or a box that right to left puts left
    // of it would be wider or narrower than the same box on the right.
    ((edge * 256.0).round() / 256.0 + 0.5).floor()
}

/// Snaps the edges, not the size, so that neighbors never leave a gap.
pub(crate) fn snap_rect(rect: Rect, scale: f32) -> Rect {
    let left = pixel(rect.x * scale);
    let top = pixel(rect.y * scale);
    let right = pixel(rect.right() * scale);
    let bottom = pixel(rect.bottom() * scale);
    Rect::from_ltrb(left, top, right, bottom)
}

/// A line's width in whole physical pixels, as browsers have it: rounded down,
/// and never less than one unless it is zero.
pub(crate) fn snap_width(width: f32, scale: f32) -> f32 {
    if width > 0.0 {
        // A width already snapped and divided by the scale may come back as
        // a hair under its whole number.
        (width * scale + 1e-3).floor().max(1.0)
    } else {
        0.0
    }
}

pub(crate) fn snap_widths(widths: Insets, scale: f32) -> Insets {
    Insets::new(
        snap_width(widths.top, scale),
        snap_width(widths.right, scale),
        snap_width(widths.bottom, scale),
        snap_width(widths.left, scale),
    )
}

/// The node's own transform around its origin, in logical window coordinates.
pub(crate) fn local_transform(style: &PaintStyle, rect: Rect) -> Homography {
    node_transform(style, rect).0
}

/// The transform plus whether backface hiding removes this subtree.
pub(crate) fn node_transform(style: &PaintStyle, rect: Rect) -> (Homography, bool) {
    let origin = Point::new(
        rect.x + rect.width * style.origin.0,
        rect.y + rect.height * style.origin.1,
    );
    let extra = style.extra_transform();
    let added = extra.added;
    let to = Affine::translate(
        origin.x + style.translate.x + added.translate.x,
        origin.y + style.translate.y + added.translate.y,
    );
    let mut linear = Affine::rotate((style.rotate + added.rotate).to_radians())
        * Affine::scale(style.scale.0 * added.scale, style.scale.1 * added.scale);
    if extra.skew != (0.0, 0.0) {
        linear = linear * Affine::skew(extra.skew.0.to_radians(), extra.skew.1.to_radians());
    }
    if extra.affine != Affine::IDENTITY {
        linear = linear * extra.affine;
    }
    let mut matrix = Homography::from(to * linear);
    let mut back_facing = false;
    let camera_offset = extra.perspective_origin.map_or(Point::ZERO, |(x, y)| {
        Point::new(
            rect.width * (x - style.origin.0),
            rect.height * (y - style.origin.1),
        )
    });
    if style.rotate_x != 0.0 || style.rotate_y != 0.0 {
        let tilt = Transform3d::new()
            .perspective(style.perspective)
            .rotate_x(style.rotate_x.to_radians())
            .rotate_y(style.rotate_y.to_radians());
        matrix = matrix * tilt.project_at(camera_offset);
        back_facing = style.backface_hidden() && tilt.is_back_facing(camera_offset);
    }
    if let Some(transform) = style.transform {
        matrix = matrix * transform.project_at(camera_offset);
        // As with their projections, the two 3D stages are flattened separately.
        back_facing ^= style.backface_hidden() && transform.is_back_facing(camera_offset);
    }
    (
        matrix * Homography::from(Affine::translate(-origin.x, -origin.y)),
        back_facing,
    )
}

/// The 2D transform equal to `matrix`, if it has no perspective.
pub(crate) fn as_affine(matrix: Homography) -> Option<Affine> {
    let [a, c, e, b, d, f, g, h, w] = matrix.0;
    (g.abs() < 1e-7 && h.abs() < 1e-7 && w.abs() > 1e-7)
        .then(|| Affine::new(a / w, b / w, c / w, d / w, e / w, f / w))
}

/// Re-expresses a logical transform in physical pixels. With `snap`, pure
/// translations land on whole pixels; a moving one must not.
pub(crate) fn physical_affine(transform: Affine, scale: f32, snap: bool) -> Affine {
    let [a, b, c, d, e, f] = transform.0;
    let mut out = Affine::new(a, b, c, d, e * scale, f * scale);
    // Pure translations land on whole pixels, which keeps text and edges sharp.
    if snap && a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 {
        out.0[4] = out.0[4].round();
        out.0[5] = out.0[5].round();
    }
    out
}

/// The nearest shift by a quarter pixel across and a whole one down. Renderers
/// place each glyph on that grid, so with a shift on it all letters of a moving
/// text step together and never drift against each other.
pub(crate) fn glyph_steps(mut shift: Affine) -> Affine {
    shift.0[4] = (shift.0[4] * 4.0).round() * 0.25;
    shift.0[5] = shift.0[5].round();
    shift
}

pub(crate) fn physical_homography(matrix: Homography, scale: f32) -> Homography {
    Homography::from(Affine::scale(scale, scale))
        * matrix
        * Homography::from(Affine::scale(1.0 / scale, 1.0 / scale))
}

/// Bounds of the four projected corners. Falls back to `fallback` when a corner
/// is behind the camera.
pub(crate) fn project_rect(matrix: Homography, rect: Rect, fallback: Rect) -> Rect {
    let corners = [
        Point::new(rect.x, rect.y),
        Point::new(rect.right(), rect.y),
        Point::new(rect.right(), rect.bottom()),
        Point::new(rect.x, rect.bottom()),
    ];
    let [_, _, _, _, _, _, g, h, i] = matrix.0;
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    for corner in corners {
        let w = g * corner.x + h * corner.y + i;
        let Some(p) = matrix.transform_point(corner).filter(|_| w > 0.0) else {
            return fallback;
        };
        let b = bounds.get_or_insert((p.x, p.y, p.x, p.y));
        *b = (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y));
    }
    bounds.map_or(fallback, |b| Rect::from_ltrb(b.0, b.1, b.2, b.3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_is_as_wide_left_of_zero_as_right_of_it() {
        for at in [-45.5, -0.5, 0.5, 45.5] {
            let snapped = snap_rect(Rect::new(at, 0.0, 80.0, 1.0), 1.0);
            assert_eq!((snapped.x, snapped.width), (at + 0.5, 80.0));
        }
        // One edge on either side of zero.
        assert_eq!(snap_rect(Rect::new(-10.5, 0.0, 21.0, 1.0), 1.0).width, 21.0);
    }
}
