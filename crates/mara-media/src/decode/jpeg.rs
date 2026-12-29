use crate::decode::finalize_pixels;
use crate::exif::Orientation;
use crate::pixel::{fit_within, gray8_to_premul_bgra8, opaque_bgra8_to_u32, opaque_rgba8_to_u32};
use crate::{DecodeOptions, DecodedImage, ImageFormat, MediaError};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::{JpegDecoder, JpegScale};

pub(crate) fn decode_jpeg(
    bytes: &[u8],
    options: &DecodeOptions,
) -> Result<DecodedImage, MediaError> {
    let decoder_opts = DecoderOptions::new_safe()
        .set_max_width(usize::try_from(options.limits.max_width).unwrap_or(usize::MAX))
        .set_max_height(usize::try_from(options.limits.max_height).unwrap_or(usize::MAX))
        .jpeg_set_max_scans(512)
        .jpeg_set_max_metadata_size(16 * 1024 * 1024)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);

    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), decoder_opts);
    decoder.decode_headers().map_err(jpeg_err)?;

    let out_cs = match decoder.input_colorspace() {
        Some(ColorSpace::Luma) => ColorSpace::Luma,
        // zune-jpeg converts CMYK/YCCK to RGBA, not BGRA.
        Some(ColorSpace::CMYK | ColorSpace::YCCK) => ColorSpace::RGBA,
        _ => ColorSpace::BGRA,
    };
    if out_cs != ColorSpace::BGRA {
        decoder.set_options(decoder_opts.jpeg_set_out_colorspace(out_cs));
    }

    let info = decoder.info().ok_or_else(|| MediaError::Decode {
        format: Some(ImageFormat::Jpeg),
        message: "missing JPEG frame header".into(),
    })?;
    let orig_w = u32::from(info.width);
    let orig_h = u32::from(info.height);
    options.limits.check_dimensions(orig_w, orig_h)?;

    let orientation = decoder
        .exif()
        .map(|exif| Orientation::from_exif(exif))
        .unwrap_or_default();

    let (orient_w, orient_h) = if orientation.swaps_dimensions() {
        (orig_h, orig_w)
    } else {
        (orig_w, orig_h)
    };

    let scale = options.target.and_then(|(tw, th)| {
        let (dst_w, dst_h) = fit_within(orient_w, orient_h, tw, th);
        choose_jpeg_scale(orig_w, orig_h, dst_w, dst_h, orientation.swaps_dimensions())
    });

    if let Some(scale) = scale
        && let Some((sw, sh)) = decoder.scaled_dimensions(scale)
        && let Some(buf_size) = decoder.scaled_output_buffer_size(scale)
    {
        options
            .limits
            .check_alloc(buf_size as u64, "JPEG scaled output buffer")?;
        let mut raw = vec![0u8; buf_size];
        if decoder.decode_scaled_into(scale, &mut raw).is_ok() {
            let decoded_w = u32::try_from(sw).map_err(|_| MediaError::LimitExceeded {
                message: "JPEG width overflow".into(),
            })?;
            let decoded_h = u32::try_from(sh).map_err(|_| MediaError::LimitExceeded {
                message: "JPEG height overflow".into(),
            })?;
            let pixels = convert_jpeg_pixels(&raw, out_cs);
            let mut decoded = finalize_pixels(
                pixels,
                decoded_w,
                decoded_h,
                orientation,
                true,
                ImageFormat::Jpeg,
                options,
            );
            decoded.original_size = (orient_w, orient_h);
            return Ok(decoded);
        }
        // Fall through to full decode if reduced-IDCT scaling is unsupported (e.g. lossless JPEG).
    }

    let buf_size = decoder
        .output_buffer_size()
        .ok_or_else(|| MediaError::LimitExceeded {
            message: "JPEG output buffer size overflow".into(),
        })?;
    options
        .limits
        .check_alloc(buf_size as u64, "JPEG output buffer")?;

    let mut raw = vec![0u8; buf_size];
    decoder.decode_into(&mut raw).map_err(jpeg_err)?;
    let pixels = convert_jpeg_pixels(&raw, out_cs);
    Ok(finalize_pixels(
        pixels,
        orig_w,
        orig_h,
        orientation,
        true,
        ImageFormat::Jpeg,
        options,
    ))
}

fn convert_jpeg_pixels(raw: &[u8], out_cs: ColorSpace) -> Vec<u32> {
    match out_cs {
        ColorSpace::Luma => gray8_to_premul_bgra8(raw),
        ColorSpace::RGBA => opaque_rgba8_to_u32(raw),
        _ => opaque_bgra8_to_u32(raw),
    }
}

/// Chooses the smallest reduced-IDCT scale whose oriented output is at least `(dst_w, dst_h)`.
fn choose_jpeg_scale(
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    swaps: bool,
) -> Option<JpegScale> {
    const CANDIDATES: [JpegScale; 7] = [
        JpegScale::Eighth,
        JpegScale::Quarter,
        JpegScale::ThreeEighths,
        JpegScale::Half,
        JpegScale::FiveEighths,
        JpegScale::ThreeQuarters,
        JpegScale::SevenEighths,
    ];
    let (req_w, req_h) = if swaps {
        (u64::from(dst_h), u64::from(dst_w))
    } else {
        (u64::from(dst_w), u64::from(dst_h))
    };
    for scale in CANDIDATES {
        let num = scale.numerator() as u64;
        let den = scale.denominator() as u64;
        let sw = (u64::from(src_w) * num).div_ceil(den);
        let sh = (u64::from(src_h) * num).div_ceil(den);
        if sw >= req_w && sh >= req_h {
            return Some(scale);
        }
    }
    None
}

fn jpeg_err(err: zune_jpeg::errors::DecodeErrors) -> MediaError {
    MediaError::Decode {
        format: Some(ImageFormat::Jpeg),
        message: err.to_string(),
    }
}
