use crate::{Sampling, Shape};
use mara_types::{Affine, Rect};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Stable identity for an image and subsequent revisions of its pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ImageId(pub u64);

impl ImageId {
    /// Allocates a process-wide unique [`ImageId`] from the high-bit namespace
    /// so generated IDs do not collide with small app-chosen values.
    pub fn unique() -> Self {
        // High bit keeps generated IDs out of the small ranges callers and examples use.
        static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Why raw image dimensions or pixel data were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageDataError {
    /// Width or height was zero.
    ZeroSize { width: u32, height: u32 },
    /// The pixel or byte count for `width x height` overflows `usize` or `isize::MAX` bytes.
    SizeOverflow { width: u32, height: u32 },
    /// The buffer length did not match the requested dimensions.
    LengthMismatch { expected: usize, actual: usize },
}

impl fmt::Display for ImageDataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroSize { width, height } => {
                write!(f, "image size {width}x{height} must be non-zero")
            }
            Self::SizeOverflow { width, height } => {
                write!(
                    f,
                    "image size {width}x{height} overflows addressable memory"
                )
            }
            Self::LengthMismatch { expected, actual } => {
                write!(f, "expected {expected} elements for image, got {actual}")
            }
        }
    }
}

impl std::error::Error for ImageDataError {}

fn checked_pixel_count(width: u32, height: u32) -> Result<usize, ImageDataError> {
    if width == 0 || height == 0 {
        return Err(ImageDataError::ZeroSize { width, height });
    }
    let w = usize::try_from(width).map_err(|_| ImageDataError::SizeOverflow { width, height })?;
    let h = usize::try_from(height).map_err(|_| ImageDataError::SizeOverflow { width, height })?;
    let pixels = w
        .checked_mul(h)
        .ok_or(ImageDataError::SizeOverflow { width, height })?;
    let byte_len = pixels
        .checked_mul(std::mem::size_of::<u32>())
        .ok_or(ImageDataError::SizeOverflow { width, height })?;
    if byte_len > isize::MAX as usize {
        return Err(ImageDataError::SizeOverflow { width, height });
    }
    Ok(pixels)
}

/// Premultiplies one sRGB channel byte by alpha with exact rounding.
///
/// Matches `mara_media::pixel::premul_u8` (`((c * a + 127) / 255)`) and
/// `((f64::from(c) * f64::from(a)) / 255.0).round() as u8` over all 0..=255 pairs.
#[inline]
const fn premul_u8(c: u8, a: u8) -> u8 {
    ((c as u32 * a as u32 + 127) / 255) as u8
}

#[inline]
const fn pack_premul_bgra8(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// A cheap image handle holding tightly packed, top-down, premultiplied BGRA8 pixels.
///
/// Each pixel is a `u32` packed numerically as `0xAARRGGBB` (blue in the low byte,
/// alpha in the high byte), with RGB already multiplied by alpha and no row padding.
/// Prefer [`Image::from_straight_rgba8`] for raw straight-alpha `[R, G, B, A]` bytes
/// or [`Image::from_premul_bgra8`] to validate and wrap an existing `Arc<[u32]>`.
#[derive(Clone, Debug)]
pub struct Image {
    pub id: ImageId,
    pub size: (u32, u32),
    pub revision: u64,
    /// True when every pixel is known to have alpha 255.
    /// Setting this manually on translucent pixels may cause renderers to skip blending.
    pub opaque: bool,
    /// Tightly packed top-down premultiplied BGRA8 pixels represented numerically as `0xAARRGGBB`.
    pub pixels: Arc<[u32]>,
}

impl Image {
    /// Creates a handle from pixels that are already tightly packed, top-down,
    /// premultiplied BGRA8 represented numerically as `0xAARRGGBB`.
    ///
    /// `opaque` defaults to `false`; call [`Image::with_opaque`] if every pixel has
    /// alpha 255. For straight-alpha `[R, G, B, A]` bytes use
    /// [`Image::from_straight_rgba8`]; to validate dimensions and derive `opaque`
    /// from an existing `Arc<[u32]>` without copying use [`Image::from_premul_bgra8`].
    /// Each change to the pixels, dimensions, or opacity needs a new revision.
    pub fn new(
        id: ImageId,
        size: (u32, u32),
        revision: u64,
        pixels: impl Into<Arc<[u32]>>,
    ) -> Self {
        Self {
            id,
            size,
            revision,
            opaque: false,
            pixels: pixels.into(),
        }
    }

    /// Creates an image from tightly packed, top-down, straight-alpha RGBA8 bytes.
    ///
    /// Validates `width x height` with checked arithmetic, converts once into
    /// premultiplied BGRA8 (`0xAARRGGBB`) directly in the final `Arc<[u32]>`
    /// allocation, derives `opaque` from the alpha channel, and assigns a unique
    /// [`ImageId`] with `revision: 0`.
    pub fn from_straight_rgba8(
        width: u32,
        height: u32,
        bytes: &[u8],
    ) -> Result<Self, ImageDataError> {
        let pixel_count = checked_pixel_count(width, height)?;
        let expected_bytes = pixel_count
            .checked_mul(4)
            .ok_or(ImageDataError::SizeOverflow { width, height })?;
        if bytes.len() != expected_bytes {
            return Err(ImageDataError::LengthMismatch {
                expected: expected_bytes,
                actual: bytes.len(),
            });
        }
        let mut opaque = true;
        // `as_chunks::<4>().0.iter().map(...)` is `ExactSizeIterator` + `TrustedLen`,
        // so `Arc::from_iter` populates the final `Arc<[u32]>` allocation directly.
        let pixels: Arc<[u32]> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, a]| {
                if a == 255 {
                    pack_premul_bgra8(r, g, b, 255)
                } else {
                    opaque = false;
                    if a == 0 {
                        0
                    } else {
                        pack_premul_bgra8(premul_u8(r, a), premul_u8(g, a), premul_u8(b, a), a)
                    }
                }
            })
            .collect();
        Ok(Self {
            id: ImageId::unique(),
            size: (width, height),
            revision: 0,
            opaque,
            pixels,
        })
    }

    /// Creates an image from tightly packed, top-down, premultiplied BGRA8 words
    /// represented numerically as `0xAARRGGBB`.
    ///
    /// Validates `width x height` and `pixels.len()`, shares `pixels` without copying,
    /// derives `opaque` by scanning alpha bytes, and assigns a unique [`ImageId`]
    /// with `revision: 0`.
    pub fn from_premul_bgra8(
        width: u32,
        height: u32,
        pixels: Arc<[u32]>,
    ) -> Result<Self, ImageDataError> {
        let expected = checked_pixel_count(width, height)?;
        if pixels.len() != expected {
            return Err(ImageDataError::LengthMismatch {
                expected,
                actual: pixels.len(),
            });
        }
        let opaque = pixels.iter().all(|&p| p >> 24 == 255);
        Ok(Self {
            id: ImageId::unique(),
            size: (width, height),
            revision: 0,
            opaque,
            pixels,
        })
    }

    /// Records the caller's promise that every pixel has alpha 255.
    ///
    /// Setting this on an image with translucent pixels may cause renderers to skip
    /// blending. [`Image::from_straight_rgba8`] and [`Image::from_premul_bgra8`]
    /// compute `opaque` automatically from the pixel data.
    pub const fn with_opaque(mut self, opaque: bool) -> Self {
        self.opaque = opaque;
        self
    }

    /// Whether the supplied data covers exactly one tightly packed image.
    pub fn has_valid_pixel_count(&self) -> bool {
        u64::from(self.size.0) * u64::from(self.size.1) == self.pixels.len() as u64
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        (self.id, self.size, self.revision, self.opaque)
            == (other.id, other.size, other.revision, other.opaque)
    }
}

impl Eq for Image {}

/// Draws an image into a destination shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageOp {
    pub image: Image,
    pub dest: Shape,
    /// The sampled rectangle in image pixels, or the full image when absent.
    pub src: Option<Rect>,
    pub quality: Sampling,
    pub opacity: f32,
    pub transform: Affine,
}

impl ImageOp {
    pub fn new(image: Image, dest: impl Into<Shape>) -> Self {
        Self {
            image,
            dest: dest.into(),
            src: None,
            quality: Sampling::Linear,
            opacity: 1.0,
            transform: Affine::IDENTITY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_straight_rgba8_rejects_zero_overflow_and_wrong_length() {
        assert_eq!(
            Image::from_straight_rgba8(0, 1, &[]),
            Err(ImageDataError::ZeroSize {
                width: 0,
                height: 1
            })
        );
        assert_eq!(
            Image::from_straight_rgba8(1, 0, &[]),
            Err(ImageDataError::ZeroSize {
                width: 1,
                height: 0
            })
        );
        assert_eq!(
            Image::from_straight_rgba8(u32::MAX, u32::MAX, &[]),
            Err(ImageDataError::SizeOverflow {
                width: u32::MAX,
                height: u32::MAX
            })
        );
        assert_eq!(
            Image::from_straight_rgba8(0x8000_0000, 0x4000_0000, &[]),
            Err(ImageDataError::SizeOverflow {
                width: 0x8000_0000,
                height: 0x4000_0000
            })
        );
        assert_eq!(
            Image::from_straight_rgba8(2, 1, &[0; 7]),
            Err(ImageDataError::LengthMismatch {
                expected: 8,
                actual: 7
            })
        );
        assert_eq!(
            Image::from_straight_rgba8(2, 1, &[0; 9]),
            Err(ImageDataError::LengthMismatch {
                expected: 8,
                actual: 9
            })
        );
    }

    #[test]
    fn from_premul_bgra8_rejects_zero_overflow_and_wrong_length() {
        let empty: Arc<[u32]> = Arc::from([]);
        assert_eq!(
            Image::from_premul_bgra8(0, 4, Arc::clone(&empty)),
            Err(ImageDataError::ZeroSize {
                width: 0,
                height: 4
            })
        );
        assert_eq!(
            Image::from_premul_bgra8(4, 0, Arc::clone(&empty)),
            Err(ImageDataError::ZeroSize {
                width: 4,
                height: 0
            })
        );
        assert_eq!(
            Image::from_premul_bgra8(u32::MAX, u32::MAX, Arc::clone(&empty)),
            Err(ImageDataError::SizeOverflow {
                width: u32::MAX,
                height: u32::MAX
            })
        );
        assert_eq!(
            Image::from_premul_bgra8(0x8000_0000, 0x4000_0000, Arc::clone(&empty)),
            Err(ImageDataError::SizeOverflow {
                width: 0x8000_0000,
                height: 0x4000_0000
            })
        );
        assert_eq!(
            Image::from_premul_bgra8(2, 2, Arc::from([0xff00_0000; 3])),
            Err(ImageDataError::LengthMismatch {
                expected: 4,
                actual: 3
            })
        );
        assert_eq!(
            Image::from_premul_bgra8(2, 2, Arc::from([0xff00_0000; 5])),
            Err(ImageDataError::LengthMismatch {
                expected: 4,
                actual: 5
            })
        );
    }

    #[test]
    fn premul_matches_decoder_rounding_for_all_pairs() {
        let round = |c: u8, a: u8| ((f64::from(c) * f64::from(a)) / 255.0).round() as u8;
        for a in 0u8..=255 {
            for c in 0u8..=255 {
                let g = c.wrapping_add(85);
                let b = c.wrapping_add(170);
                let image = Image::from_straight_rgba8(1, 1, &[c, g, b, a]).expect("1x1 image");
                let packed = image.pixels[0];
                let got_a = (packed >> 24) as u8;
                let got_r = (packed >> 16) as u8;
                let got_g = (packed >> 8) as u8;
                let got_b = packed as u8;
                assert_eq!(got_a, a, "alpha mismatch for c={c}, a={a}");
                assert_eq!(
                    (got_r, got_g, got_b),
                    (round(c, a), round(g, a), round(b, a)),
                    "channel mismatch for r={c}, g={g}, b={b}, a={a}"
                );
            }
        }
    }

    #[test]
    fn opacity_is_derived_from_pixels() {
        let opaque_rgba = Image::from_straight_rgba8(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255])
            .expect("opaque rgba");
        assert!(opaque_rgba.opaque);
        assert_eq!(opaque_rgba.size, (2, 1));
        assert_eq!(opaque_rgba.pixels.as_ref(), &[0xffff_0000, 0xff00_ff00]);

        let one_translucent_rgba =
            Image::from_straight_rgba8(2, 1, &[255, 0, 0, 255, 0, 255, 0, 254])
                .expect("translucent rgba");
        assert!(!one_translucent_rgba.opaque);

        let opaque_bgra_arc: Arc<[u32]> = Arc::from([0xffff_0000, 0xff00_00ff]);
        let opaque_bgra =
            Image::from_premul_bgra8(2, 1, Arc::clone(&opaque_bgra_arc)).expect("opaque bgra");
        assert!(opaque_bgra.opaque);
        assert!(Arc::ptr_eq(&opaque_bgra.pixels, &opaque_bgra_arc));

        let translucent_bgra_arc: Arc<[u32]> = Arc::from([0xffff_0000, 0xfe00_00fe]);
        let translucent_bgra = Image::from_premul_bgra8(2, 1, Arc::clone(&translucent_bgra_arc))
            .expect("translucent bgra");
        assert!(!translucent_bgra.opaque);
        assert!(Arc::ptr_eq(&translucent_bgra.pixels, &translucent_bgra_arc));

        assert_ne!(opaque_rgba.id, one_translucent_rgba.id);
        assert_ne!(opaque_bgra.id, translucent_bgra.id);
    }

    #[test]
    fn image_id_unique_uses_high_bit_and_advances() {
        let a = ImageId::unique();
        let b = ImageId::unique();
        assert_ne!(a, b);
        assert!(a.0 >= (1 << 63));
        assert!(b.0 >= (1 << 63));
    }

    #[test]
    fn image_data_error_display_is_clear() {
        assert!(
            ImageDataError::ZeroSize {
                width: 0,
                height: 3
            }
            .to_string()
            .contains("0x3")
        );
        assert!(
            ImageDataError::SizeOverflow {
                width: u32::MAX,
                height: u32::MAX
            }
            .to_string()
            .contains("overflow")
        );
        let mismatch = ImageDataError::LengthMismatch {
            expected: 8,
            actual: 4,
        }
        .to_string();
        assert!(mismatch.contains('8') && mismatch.contains('4'));
    }
}
