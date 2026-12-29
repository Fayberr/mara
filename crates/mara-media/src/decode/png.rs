use crate::decode::finalize_pixels;
use crate::exif::Orientation;
use crate::pixel::{
    gray_alpha8_to_premul_bgra8, gray8_to_premul_bgra8, pack_premul_bgra8, premul_u8,
    rgb8_to_premul_bgra8, rgba8_to_premul_bgra8, sample_16_to_8,
};
use crate::{DecodeOptions, DecodedImage, ImageFormat, MediaError};
use png::{BitDepth, ColorType, Decoder, Limits, Transformations};
use std::io::Cursor;

pub(crate) fn decode_png(
    bytes: &[u8],
    options: &DecodeOptions,
) -> Result<DecodedImage, MediaError> {
    let mut limits = Limits::default();
    limits.bytes = options.limits.memory_limit_usize();

    let mut decoder = Decoder::new_with_limits(Cursor::new(bytes), limits);
    // Expand palette, sub-8-bit samples, and tRNS chunks to standard color types.
    decoder.set_transformations(Transformations::EXPAND);

    let mut reader = decoder.read_info().map_err(png_err)?;
    let (width, height) = (reader.info().width, reader.info().height);
    options.limits.check_dimensions(width, height)?;

    let orientation = reader
        .info()
        .exif_metadata
        .as_deref()
        .map(Orientation::from_exif)
        .unwrap_or_default();

    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| MediaError::LimitExceeded {
            message: "PNG output buffer size overflow".into(),
        })?;
    options
        .limits
        .check_alloc(buf_size as u64, "PNG output buffer")?;

    let (color_type, bit_depth) = reader.output_color_type();
    let mut raw = vec![0u8; buf_size];
    let info = reader.next_frame(&mut raw).map_err(png_err)?;
    let used = info.buffer_size();
    let data = raw.get(..used).ok_or_else(|| MediaError::Decode {
        format: Some(ImageFormat::Png),
        message: "decoded PNG buffer shorter than reported frame size".into(),
    })?;

    let (pixels, is_opaque) = convert_png_pixels(data, width, height, color_type, bit_depth)?;
    Ok(finalize_pixels(
        pixels,
        width,
        height,
        orientation,
        is_opaque,
        ImageFormat::Png,
        options,
    ))
}

fn convert_png_pixels(
    data: &[u8],
    width: u32,
    height: u32,
    color_type: ColorType,
    bit_depth: BitDepth,
) -> Result<(Vec<u32>, bool), MediaError> {
    let pixel_count = usize::try_from(u64::from(width) * u64::from(height)).map_err(|_| {
        MediaError::LimitExceeded {
            message: "PNG pixel count overflow".into(),
        }
    })?;

    match (color_type, bit_depth) {
        (ColorType::Rgb, BitDepth::Eight) => {
            check_len(data, pixel_count, 3)?;
            Ok((rgb8_to_premul_bgra8(data), true))
        }
        (ColorType::Rgba, BitDepth::Eight) => {
            check_len(data, pixel_count, 4)?;
            Ok((rgba8_to_premul_bgra8(data), false))
        }
        (ColorType::Grayscale, BitDepth::Eight) => {
            check_len(data, pixel_count, 1)?;
            Ok((gray8_to_premul_bgra8(data), true))
        }
        (ColorType::GrayscaleAlpha, BitDepth::Eight) => {
            check_len(data, pixel_count, 2)?;
            Ok((gray_alpha8_to_premul_bgra8(data), false))
        }
        (ColorType::Rgb, BitDepth::Sixteen) => {
            check_len(data, pixel_count, 6)?;
            let mut out = Vec::with_capacity(pixel_count);
            for px in data.as_chunks::<6>().0 {
                let r = sample_16_to_8(px[0], px[1]);
                let g = sample_16_to_8(px[2], px[3]);
                let b = sample_16_to_8(px[4], px[5]);
                out.push(pack_premul_bgra8(r, g, b, 255));
            }
            Ok((out, true))
        }
        (ColorType::Rgba, BitDepth::Sixteen) => {
            check_len(data, pixel_count, 8)?;
            let mut out = Vec::with_capacity(pixel_count);
            for px in data.as_chunks::<8>().0 {
                let r = sample_16_to_8(px[0], px[1]);
                let g = sample_16_to_8(px[2], px[3]);
                let b = sample_16_to_8(px[4], px[5]);
                let a = sample_16_to_8(px[6], px[7]);
                out.push(pack_premul_bgra8(
                    premul_u8(r, a),
                    premul_u8(g, a),
                    premul_u8(b, a),
                    a,
                ));
            }
            Ok((out, false))
        }
        (ColorType::Grayscale, BitDepth::Sixteen) => {
            check_len(data, pixel_count, 2)?;
            let mut out = Vec::with_capacity(pixel_count);
            for px in data.as_chunks::<2>().0 {
                let y = sample_16_to_8(px[0], px[1]);
                out.push(pack_premul_bgra8(y, y, y, 255));
            }
            Ok((out, true))
        }
        (ColorType::GrayscaleAlpha, BitDepth::Sixteen) => {
            check_len(data, pixel_count, 4)?;
            let mut out = Vec::with_capacity(pixel_count);
            for px in data.as_chunks::<4>().0 {
                let y = sample_16_to_8(px[0], px[1]);
                let a = sample_16_to_8(px[2], px[3]);
                let py = premul_u8(y, a);
                out.push(pack_premul_bgra8(py, py, py, a));
            }
            Ok((out, false))
        }
        (ct, bd) => Err(MediaError::Decode {
            format: Some(ImageFormat::Png),
            message: format!("unsupported PNG output format ({ct:?}, {bd:?})"),
        }),
    }
}

fn check_len(data: &[u8], pixels: usize, bpp: usize) -> Result<(), MediaError> {
    let expected = pixels.checked_mul(bpp).ok_or_else(|| MediaError::Decode {
        format: Some(ImageFormat::Png),
        message: "PNG buffer length overflow".into(),
    })?;
    if data.len() < expected {
        return Err(MediaError::Decode {
            format: Some(ImageFormat::Png),
            message: format!("PNG buffer truncated ({} < {expected})", data.len()),
        });
    }
    Ok(())
}

fn png_err(err: png::DecodingError) -> MediaError {
    match err {
        png::DecodingError::LimitsExceeded => MediaError::LimitExceeded {
            message: "PNG decoder exceeded memory limit".into(),
        },
        other => MediaError::Decode {
            format: Some(ImageFormat::Png),
            message: other.to_string(),
        },
    }
}
