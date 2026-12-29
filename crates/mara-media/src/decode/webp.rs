use crate::decode::finalize_pixels;
use crate::exif::Orientation;
use crate::pixel::{rgb8_to_premul_bgra8, rgba8_to_premul_bgra8};
use crate::{DecodeOptions, DecodedImage, ImageFormat, MediaError};
use image_webp::WebPDecoder;
use std::io::Cursor;

pub(crate) fn decode_webp(
    bytes: &[u8],
    options: &DecodeOptions,
) -> Result<DecodedImage, MediaError> {
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(webp_err)?;
    decoder.set_memory_limit(options.limits.memory_limit_usize());

    let (width, height) = decoder.dimensions();
    options.limits.check_dimensions(width, height)?;

    if decoder.is_animated() {
        options.limits.check_frame_count(decoder.num_frames())?;
    }

    let has_alpha = decoder.has_alpha();
    let buf_size = decoder
        .output_buffer_size()
        .ok_or_else(|| MediaError::LimitExceeded {
            message: "WebP output buffer size overflow".into(),
        })?;
    options
        .limits
        .check_alloc(buf_size as u64, "WebP output buffer")?;

    let orientation = decoder
        .exif_metadata()
        .ok()
        .flatten()
        .map(|exif| Orientation::from_exif(&exif))
        .unwrap_or_default();

    let mut raw = vec![0u8; buf_size];
    if decoder.is_animated() {
        decoder.read_frame(&mut raw).map_err(webp_err)?;
    } else {
        decoder.read_image(&mut raw).map_err(webp_err)?;
    }

    let pixels = if has_alpha {
        rgba8_to_premul_bgra8(&raw)
    } else {
        rgb8_to_premul_bgra8(&raw)
    };
    Ok(finalize_pixels(
        pixels,
        width,
        height,
        orientation,
        !has_alpha,
        ImageFormat::Webp,
        options,
    ))
}

fn webp_err(err: image_webp::DecodingError) -> MediaError {
    match err {
        image_webp::DecodingError::MemoryLimitExceeded
        | image_webp::DecodingError::ImageTooLarge => MediaError::LimitExceeded {
            message: err.to_string(),
        },
        other => MediaError::Decode {
            format: Some(ImageFormat::Webp),
            message: other.to_string(),
        },
    }
}
