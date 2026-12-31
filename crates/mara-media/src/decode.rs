pub(crate) mod apng;
pub(crate) mod bmp;
pub(crate) mod gif;
pub(crate) mod ico;
pub(crate) mod jpeg;
pub(crate) mod png;
pub(crate) mod webp;

use crate::exif::Orientation;
use crate::pixel::{downscale_area_premul_bgra8, fit_within};
use crate::{DecodeLimits, ImageFormat, MediaError};
use mara_scene::{Image, ImageId};
use std::fs;
use std::path::Path;

/// Options controlling how a static image is decoded.
#[derive(Clone, Debug)]
pub struct DecodeOptions {
    /// Optional target bounding box `(max_width, max_height)`.
    /// Aspect ratio is preserved and images are never upscaled.
    pub target: Option<(u32, u32)>,
    /// Resource limits enforced before allocating large buffers.
    pub limits: DecodeLimits,
    /// Stable identity assigned to the produced [`Image`].
    ///
    /// `ImageId(0)` (the default) means "not chosen": the decoder assigns
    /// [`ImageId::unique()`] once per decoded image while keeping
    /// [`DecodeOptions::default()`] deterministic and comparable.
    /// Explicit non-zero IDs are preserved exactly.
    pub id: ImageId,
    /// Revision assigned to the produced [`Image`].
    pub revision: u64,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            target: None,
            limits: DecodeLimits::default(),
            id: ImageId(0),
            revision: 1,
        }
    }
}

impl DecodeOptions {
    /// Creates default decode options with no target size limit.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets an aspect-preserving downscale bounding box.
    pub fn with_target(mut self, max_width: u32, max_height: u32) -> Self {
        self.target = Some((max_width, max_height));
        self
    }

    /// Sets custom resource limits.
    pub fn with_limits(mut self, limits: DecodeLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Sets the [`ImageId`] and revision on the output [`Image`].
    pub fn with_identity(mut self, id: ImageId, revision: u64) -> Self {
        self.id = id;
        self.revision = revision;
        self
    }
}

/// Result of decoding an image into premultiplied BGRA8 pixels.
#[derive(Clone, Debug)]
pub struct DecodedImage {
    /// Ready-to-render scene image handle (`0xAARRGGBB` premultiplied BGRA8).
    pub image: Image,
    /// True when the source had no alpha channel or every decoded pixel has alpha 255.
    /// Mirrors `image.opaque`.
    pub is_opaque: bool,
    /// Format detected from file content.
    pub format: ImageFormat,
    /// Oriented dimensions before any target downscaling.
    pub original_size: (u32, u32),
}

/// Decodes an image from encoded bytes. Format is detected strictly from content.
pub fn decode_bytes(bytes: &[u8], options: &DecodeOptions) -> Result<DecodedImage, MediaError> {
    if (bytes.len() as u64) > options.limits.max_file_bytes {
        return Err(MediaError::LimitExceeded {
            message: format!(
                "input size {} bytes exceeds limit {} bytes",
                bytes.len(),
                options.limits.max_file_bytes
            ),
        });
    }
    let format = ImageFormat::detect(bytes).ok_or(MediaError::UnsupportedFormat)?;
    match format {
        ImageFormat::Png => png::decode_png(bytes, options),
        ImageFormat::Jpeg => jpeg::decode_jpeg(bytes, options),
        ImageFormat::Webp => webp::decode_webp(bytes, options),
        ImageFormat::Gif => gif::decode_gif(bytes, options),
        ImageFormat::Bmp => bmp::decode(bytes, options),
        ImageFormat::Ico => ico::decode(bytes, options),
    }
}

/// Decodes an image from disk. Format is detected from file content, never from the extension.
pub fn decode_file(
    path: impl AsRef<Path>,
    options: &DecodeOptions,
) -> Result<DecodedImage, MediaError> {
    decode_bytes(&read_file(path.as_ref(), &options.limits)?, options)
}

/// The bytes of an image file, if it is not larger than allowed.
pub(crate) fn read_file(path: &Path, limits: &DecodeLimits) -> Result<Vec<u8>, MediaError> {
    let meta = fs::metadata(path)?;
    if meta.len() > limits.max_file_bytes {
        return Err(MediaError::LimitExceeded {
            message: format!(
                "file size {} bytes exceeds limit {} bytes",
                meta.len(),
                limits.max_file_bytes
            ),
        });
    }
    Ok(fs::read(path)?)
}

pub(crate) fn finalize_pixels(
    pixels: Vec<u32>,
    width: u32,
    height: u32,
    orientation: Orientation,
    is_opaque: bool,
    format: ImageFormat,
    options: &DecodeOptions,
) -> DecodedImage {
    let (pixels, ow, oh) = orientation.apply(pixels, width, height);
    let (pixels, fw, fh) = match options.target {
        Some((tw, th)) => {
            let (dw, dh) = fit_within(ow, oh, tw, th);
            if dw < ow || dh < oh {
                downscale_area_premul_bgra8(&pixels, ow, oh, dw, dh, is_opaque)
            } else {
                (pixels, ow, oh)
            }
        }
        None => (pixels, ow, oh),
    };
    let id = if options.id == ImageId(0) {
        ImageId::unique()
    } else {
        options.id
    };
    let image = Image::new(id, (fw, fh), options.revision, pixels).with_opaque(is_opaque);
    DecodedImage {
        image,
        is_opaque,
        format,
        original_size: (ow, oh),
    }
}
