//! Reading how large an image is from its header, without decoding it.

use crate::decode::{bmp, ico};
use crate::exif::Orientation;
use crate::{DecodeLimits, ImageFormat};
use std::io::Cursor;
use zune_core::bytestream::ZCursor;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// The size an encoded image will decode to before any downscaling, with its
/// EXIF orientation applied, read from the header alone. For ICO files, this
/// reports the entry selected when no target is specified.
///
/// `None` if the header cannot be read or asks for more than `limits` allow.
/// A header may still lie about what follows it: what a decode says counts.
///
/// ```
/// use mara_media::{DecodeLimits, probe_size};
///
/// let gif = b"GIF89a\x20\x00\x10\x00\x00\x00\x00";
/// assert_eq!(probe_size(gif, &DecodeLimits::default()), Some((32, 16)));
/// ```
pub fn probe_size(bytes: &[u8], limits: &DecodeLimits) -> Option<(u32, u32)> {
    probe_size_for_target(bytes, limits, None)
}

pub(crate) fn probe_size_for_target(
    bytes: &[u8],
    limits: &DecodeLimits,
    target: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if bytes.len() as u64 > limits.max_file_bytes {
        return None;
    }
    let (width, height, orientation) = match ImageFormat::detect(bytes)? {
        ImageFormat::Png => png_header(bytes, limits)?,
        ImageFormat::Jpeg => jpeg_header(bytes, limits)?,
        ImageFormat::Webp => webp_header(bytes, limits)?,
        ImageFormat::Gif => gif_header(bytes)?,
        ImageFormat::Bmp => {
            let (w, h) = bmp::size(bytes)?;
            (w, h, Orientation::Normal)
        }
        ImageFormat::Ico => ico::size(bytes, target, limits)?,
    };
    limits.check_dimensions(width, height).ok()?;
    Some(if orientation.swaps_dimensions() {
        (height, width)
    } else {
        (width, height)
    })
}

pub(crate) fn png_header(bytes: &[u8], limits: &DecodeLimits) -> Option<(u32, u32, Orientation)> {
    let png_limits = png::Limits {
        bytes: limits.memory_limit_usize(),
    };
    let decoder = png::Decoder::new_with_limits(Cursor::new(bytes), png_limits);
    let reader = decoder.read_info().ok()?;
    let info = reader.info();
    let orientation = info
        .exif_metadata
        .as_deref()
        .map(Orientation::from_exif)
        .unwrap_or_default();
    Some((info.width, info.height, orientation))
}

fn jpeg_header(bytes: &[u8], limits: &DecodeLimits) -> Option<(u32, u32, Orientation)> {
    let options = DecoderOptions::new_safe()
        .set_max_width(usize::try_from(limits.max_width).unwrap_or(usize::MAX))
        .set_max_height(usize::try_from(limits.max_height).unwrap_or(usize::MAX))
        .jpeg_set_max_scans(512)
        .jpeg_set_max_metadata_size(16 * 1024 * 1024);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    let info = decoder.info()?;
    let orientation = decoder
        .exif()
        .map(|exif| Orientation::from_exif(exif))
        .unwrap_or_default();
    Some((u32::from(info.width), u32::from(info.height), orientation))
}

fn webp_header(bytes: &[u8], limits: &DecodeLimits) -> Option<(u32, u32, Orientation)> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
    decoder.set_memory_limit(limits.memory_limit_usize());
    let (width, height) = decoder.dimensions();
    let orientation = decoder
        .exif_metadata()
        .ok()
        .flatten()
        .map(|exif| Orientation::from_exif(&exif))
        .unwrap_or_default();
    Some((width, height, orientation))
}

/// The logical screen, which every frame is drawn onto.
fn gif_header(bytes: &[u8]) -> Option<(u32, u32, Orientation)> {
    let side = |at: usize| {
        let pair = bytes.get(at..at + 2)?;
        Some(u32::from(u16::from_le_bytes([pair[0], pair[1]])))
    };
    Some((side(6)?, side(8)?, Orientation::Normal))
}
