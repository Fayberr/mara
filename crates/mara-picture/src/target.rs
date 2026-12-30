//! How large the decode of a picture has to be for the box it is shown in.

use crate::fit::ObjectFit;

/// Only re-decode when the displayed physical size exceeds the current buffer by this ratio.
pub(crate) const REDECODE_GROWTH_FACTOR: f32 = 1.25;

/// A side of a decode target that the picture itself decides.
pub(crate) const UNBOUNDED: u32 = u32::MAX;

/// The side, in logical pixels, of the box of a picture whose size is not known
/// yet. Painting skips empty boxes, and painting is what asks for the content of
/// a picture that can be seen, so the box must not be empty: it is at least a
/// device pixel, which cannot be snapped away wherever it lies.
pub(crate) fn probe_side(scale: f32) -> f32 {
    if scale >= 1.0 {
        1.0
    } else {
        // A little over, against rounding in the division.
        1.01 / scale
    }
}

/// The buffer size `fit` needs in a box of `bounds` physical pixels, for a
/// picture of size `original`. The decoder fits pictures inside its target, so
/// a crop or a stretch has to ask for more than the box.
pub(crate) fn decode_target(
    fit: ObjectFit,
    bounds: (u32, u32),
    original: (u32, u32),
) -> (u32, u32) {
    let (width, height) = original;
    if width == 0 || height == 0 {
        return bounds;
    }
    // The box takes the picture's proportions, so there is nothing to crop.
    if (bounds.0 == UNBOUNDED || bounds.1 == UNBOUNDED) && fit != ObjectFit::None {
        return mara_media::fit_within(width, height, bounds.0, bounds.1);
    }
    match fit {
        ObjectFit::Contain | ObjectFit::ScaleDown => {
            mara_media::fit_within(width, height, bounds.0, bounds.1)
        }
        ObjectFit::Cover | ObjectFit::Fill => {
            let k = (f64::from(bounds.0) / f64::from(width))
                .max(f64::from(bounds.1) / f64::from(height))
                .min(1.0);
            let side = |v: u32| (f64::from(v) * k - 1e-6).ceil().max(1.0) as u32;
            (side(width), side(height))
        }
        ObjectFit::None => original,
    }
}

/// Whether a buffer serves `need` without a new decode. A picture shown at its
/// own size must be exact; a resampled one may be a little short.
pub(crate) fn sharp_enough(have: (u32, u32), original: (u32, u32), need: (u32, u32)) -> bool {
    let native = have.0 >= original.0 && have.1 >= original.1;
    native
        || (need != original
            && (need.0 as f32) <= (have.0 as f32) * REDECODE_GROWTH_FACTOR
            && (need.1 as f32) <= (have.1 as f32) * REDECODE_GROWTH_FACTOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_decode_enough_pixels_and_contain_does_not() {
        let original = (400, 200);
        assert_eq!(
            decode_target(ObjectFit::Cover, (100, 100), original),
            (200, 100)
        );
        assert_eq!(
            decode_target(ObjectFit::Fill, (100, 100), original),
            (200, 100)
        );
        assert_eq!(
            decode_target(ObjectFit::Contain, (100, 100), original),
            (100, 50)
        );
        assert_eq!(
            decode_target(ObjectFit::None, (100, 100), original),
            original
        );
        assert!(sharp_enough((100, 50), original, (110, 55)));
        // At its own size only the exact pixels will do.
        assert!(!sharp_enough((360, 180), original, original));
    }
}
