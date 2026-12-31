//! An ICO directory selects one PNG or DIB payload.

use super::bmp::{self, le16, le32, malformed};
use super::{DecodeOptions, DecodedImage, png};
use crate::exif::Orientation;
use crate::{DecodeLimits, ImageFormat, MediaError};
use std::cmp::Reverse;

struct Entry<'a> {
    size: (u32, u32),
    depth: u16,
    bytes: &'a [u8],
}

impl<'a> Entry<'a> {
    fn select(bytes: &'a [u8], target: Option<(u32, u32)>) -> Option<Self> {
        let target = target.filter(|&(w, h)| w != 0 && h != 0);
        let count = usize::from(le16(bytes, 4)?);
        let end = 6 + count * 16;
        let dir = bytes.get(6..end)?;
        let side = |n: u8| if n == 0 { 256 } else { u32::from(n) };
        dir.as_chunks::<16>()
            .0
            .iter()
            .filter_map(|record| {
                let offset = le32(record, 12)? as usize;
                let length = le32(record, 8)? as usize;
                if offset < end || length == 0 {
                    return None;
                }
                let bytes = bytes.get(offset..)?.get(..length)?;
                let mut depth = le16(record, 6)?;
                if depth == 0 && ImageFormat::detect(bytes) == Some(ImageFormat::Png) {
                    depth = 32;
                }
                Some(Self {
                    size: (side(record[0]), side(record[1])),
                    depth,
                    bytes,
                })
            })
            .min_by_key(|entry| {
                let (w, h) = entry.size;
                let area = w * h;
                let (shortfall, size_order) = match target {
                    Some((tw, th)) => {
                        let shortfall =
                            u64::from(tw.saturating_sub(w)) + u64::from(th.saturating_sub(h));
                        // Prefer the smallest entry that can fill the target at native resolution.
                        // When all are too small, favor the closest size and then the largest.
                        (
                            shortfall,
                            if shortfall == 0 {
                                area
                            } else {
                                u32::MAX - area
                            },
                        )
                    }
                    None => (0, u32::MAX - area),
                };
                (shortfall, size_order, Reverse(entry.depth))
            })
    }

    fn header(&self, limits: &DecodeLimits) -> Option<(u32, u32, Orientation)> {
        let (w, h, orientation) = if ImageFormat::detect(self.bytes) == Some(ImageFormat::Png) {
            crate::probe::png_header(self.bytes, limits)?
        } else {
            let (w, h) = bmp::icon_size(self.bytes)?;
            (w, h, Orientation::Normal)
        };
        ((w, h) == self.size).then_some((w, h, orientation))
    }
}

pub(crate) fn size(
    bytes: &[u8],
    target: Option<(u32, u32)>,
    limits: &DecodeLimits,
) -> Option<(u32, u32, Orientation)> {
    Entry::select(bytes, target)?.header(limits)
}

pub(crate) fn decode(bytes: &[u8], options: &DecodeOptions) -> Result<DecodedImage, MediaError> {
    let format = ImageFormat::Ico;
    let entry = Entry::select(bytes, options.target)
        .ok_or_else(|| malformed(format, "missing or truncated icon directory entries"))?;
    options
        .limits
        .check_dimensions(entry.size.0, entry.size.1)?;
    if ImageFormat::detect(entry.bytes) == Some(ImageFormat::Png) {
        entry
            .header(&options.limits)
            .ok_or_else(|| malformed(format, "invalid icon PNG header or dimensions"))?;
        let mut decoded = png::decode_png(entry.bytes, options).map_err(|error| {
            if let MediaError::Decode { message, .. } = error {
                MediaError::Decode {
                    format: Some(format),
                    message,
                }
            } else {
                error
            }
        })?;
        decoded.format = format;
        Ok(decoded)
    } else {
        bmp::decode_icon(entry.bytes, entry.size, options)
    }
}
