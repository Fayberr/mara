//! Object fit and object position placement math for decoded images.

use mara_types::{Rect, Size};

/// How an image fills a box whose aspect ratio differs from the image's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ObjectFit {
    /// Fill the box completely, preserving aspect ratio and cropping overflow.
    #[default]
    Cover,
    /// Fit the entire image inside the box, preserving aspect ratio.
    Contain,
    /// Stretch independently along X and Y to fill the box.
    Fill,
    /// Render at the image's intrinsic size, cropping overflow or leaving space.
    None,
    /// Behaves like `None` if the image fits within the box, otherwise `Contain`.
    ScaleDown,
}

/// Alignment of an image inside its box as fractions in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectPosition {
    pub x: f32,
    pub y: f32,
}

impl Default for ObjectPosition {
    fn default() -> Self {
        Self::CENTER
    }
}

impl ObjectPosition {
    pub const CENTER: Self = Self::new(0.5, 0.5);
    pub const TOP: Self = Self::new(0.5, 0.0);
    pub const BOTTOM: Self = Self::new(0.5, 1.0);
    pub const LEFT: Self = Self::new(0.0, 0.5);
    pub const RIGHT: Self = Self::new(1.0, 0.5);
    pub const TOP_LEFT: Self = Self::new(0.0, 0.0);
    pub const TOP_RIGHT: Self = Self::new(1.0, 0.0);
    pub const BOTTOM_LEFT: Self = Self::new(0.0, 1.0);
    pub const BOTTOM_RIGHT: Self = Self::new(1.0, 1.0);

    /// Creates a position clamped to `0.0..=1.0`.
    pub const fn new(x: f32, y: f32) -> Self {
        Self {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        }
    }
}

/// Computes the source crop rectangle (in decoded buffer pixels) and the
/// destination rectangle (in physical window pixels) for an image placement.
///
/// `original_size` is the image's intrinsic oriented pixel size before any
/// downscaling, while `decoded_size` is the actual pixel buffer size held in
/// `Image::pixels`. Keeping these separate prevents `None` and `ScaleDown` from
/// shrinking when a photo is decoded at a reduced target resolution.
pub fn compute_placement(
    fit: ObjectFit,
    position: ObjectPosition,
    original_size: Size,
    decoded_size: (u32, u32),
    dest_rect: Rect,
    scale: f32,
) -> Option<(Option<Rect>, Rect)> {
    let buf_w = decoded_size.0 as f32;
    let buf_h = decoded_size.1 as f32;
    if buf_w <= 0.0 || buf_h <= 0.0 || dest_rect.is_empty() {
        return None;
    }
    let orig_w = if original_size.width > 0.0 {
        original_size.width
    } else {
        buf_w
    };
    let orig_h = if original_size.height > 0.0 {
        original_size.height
    } else {
        buf_h
    };
    let dw = dest_rect.width;
    let dh = dest_rect.height;
    let px = position.x.clamp(0.0, 1.0);
    let py = position.y.clamp(0.0, 1.0);

    let effective_fit = match fit {
        ObjectFit::ScaleDown => {
            let nat_w = orig_w * scale;
            let nat_h = orig_h * scale;
            if nat_w <= dw && nat_h <= dh {
                ObjectFit::None
            } else {
                ObjectFit::Contain
            }
        }
        other => other,
    };

    match effective_fit {
        ObjectFit::Fill => Some((None, dest_rect)),
        ObjectFit::Contain => {
            let k = (dw / orig_w).min(dh / orig_h);
            let rw = orig_w * k;
            let rh = orig_h * k;
            let dx = dest_rect.x + (dw - rw) * px;
            let dy = dest_rect.y + (dh - rh) * py;
            // Whole pixels, or a letterboxed picture gets soft edges and, at its
            // own size, is resampled all over.
            let (x, y) = (dx.round(), dy.round());
            let size = ((dx + rw).round() - x, (dy + rh).round() - y);
            Some((None, Rect::new(x, y, size.0, size.1)))
        }
        ObjectFit::Cover => {
            let k = (dw / buf_w).max(dh / buf_h);
            let crop_w = (dw / k).min(buf_w);
            let crop_h = (dh / k).min(buf_h);
            let mut sx = (buf_w - crop_w) * px;
            let mut sy = (buf_h - crop_h) * py;
            // A crop at one buffer pixel per screen pixel starts on a whole one.
            if (k - 1.0).abs() < 1e-4 {
                (sx, sy) = (sx.round(), sy.round());
            }
            let full = (sx <= 0.0 && sy <= 0.0)
                && (crop_w - buf_w).abs() < 0.001
                && (crop_h - buf_h).abs() < 0.001;
            let src = if full {
                None
            } else {
                Some(Rect::new(sx, sy, crop_w, crop_h))
            };
            Some((src, dest_rect))
        }
        ObjectFit::None | ObjectFit::ScaleDown => {
            let nat_w = orig_w * scale;
            let nat_h = orig_h * scale;
            // Placed image rect before clipping to dest_rect.
            let x = (dest_rect.x + (dw - nat_w) * px).round();
            let y = (dest_rect.y + (dh - nat_h) * py).round();
            let placed = Rect::new(x, y, nat_w, nat_h);
            let clipped = placed.intersect(dest_rect)?;
            let sx = (clipped.x - placed.x) / nat_w * buf_w;
            let sy = (clipped.y - placed.y) / nat_h * buf_h;
            let sw = clipped.width / nat_w * buf_w;
            let sh = clipped.height / nat_h * buf_h;
            let full =
                sx <= 0.0 && sy <= 0.0 && (sw - buf_w).abs() < 0.001 && (sh - buf_h).abs() < 0.001;
            let src = if full {
                None
            } else {
                Some(Rect::new(sx, sy, sw, sh))
            };
            Some((src, clipped))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 0.05, "expected {a} ~= {b}");
    }

    #[test]
    fn cover_crops_along_overflowing_axis_using_position() {
        let dest = Rect::new(10.0, 20.0, 100.0, 100.0);
        let (src, out) = compute_placement(
            ObjectFit::Cover,
            ObjectPosition::RIGHT,
            Size::new(200.0, 100.0),
            (200, 100),
            dest,
            1.0,
        )
        .unwrap();
        let src = src.unwrap();
        assert_eq!(out, dest);
        approx(src.x, 100.0);
        approx(src.y, 0.0);
        approx(src.width, 100.0);
        approx(src.height, 100.0);
    }

    #[test]
    fn contain_aligns_letterboxed_image_with_position() {
        let dest = Rect::new(0.0, 0.0, 200.0, 200.0);
        let (src, out) = compute_placement(
            ObjectFit::Contain,
            ObjectPosition::BOTTOM,
            Size::new(200.0, 100.0),
            (200, 100),
            dest,
            1.0,
        )
        .unwrap();
        assert!(src.is_none());
        approx(out.x, 0.0);
        approx(out.y, 100.0);
        approx(out.width, 200.0);
        approx(out.height, 100.0);
    }

    #[test]
    fn placement_lands_on_whole_pixels() {
        let dest = Rect::new(0.0, 0.0, 61.0, 49.0);
        let size = Size::new(80.0, 48.0);
        let place = |fit| {
            compute_placement(fit, ObjectPosition::CENTER, size, (80, 48), dest, 1.0).unwrap()
        };
        let (src, out) = place(ObjectFit::None);
        assert_eq!(out, Rect::new(0.0, 1.0, 61.0, 48.0));
        assert_eq!(src.unwrap().x.fract(), 0.0);
        let (_, out) = place(ObjectFit::Contain);
        assert_eq!(
            [out.x, out.y, out.width, out.height].map(f32::fract),
            [0.0; 4]
        );
    }

    #[test]
    fn none_and_scale_down_respect_intrinsic_size() {
        let dest = Rect::new(0.0, 0.0, 100.0, 100.0);
        // Smaller than box: ScaleDown behaves like None.
        let (_, out) = compute_placement(
            ObjectFit::ScaleDown,
            ObjectPosition::CENTER,
            Size::new(40.0, 20.0),
            (40, 20),
            dest,
            1.0,
        )
        .unwrap();
        approx(out.x, 30.0);
        approx(out.y, 40.0);
        approx(out.width, 40.0);
        approx(out.height, 20.0);

        // Larger than box: ScaleDown behaves like Contain.
        let (_, out) = compute_placement(
            ObjectFit::ScaleDown,
            ObjectPosition::CENTER,
            Size::new(400.0, 200.0),
            (400, 200),
            dest,
            1.0,
        )
        .unwrap();
        approx(out.width, 100.0);
        approx(out.height, 50.0);
        approx(out.y, 25.0);

        // None crops when larger than box.
        let (src, out) = compute_placement(
            ObjectFit::None,
            ObjectPosition::CENTER,
            Size::new(200.0, 200.0),
            (200, 200),
            dest,
            1.0,
        )
        .unwrap();
        let src = src.unwrap();
        assert_eq!(out, dest);
        approx(src.x, 50.0);
        approx(src.y, 50.0);
        approx(src.width, 100.0);
        approx(src.height, 100.0);
    }
}
