//! APNG metadata scanner and stateful frame compositor.

use crate::exif::Orientation;
use crate::pixel::{pack_premul_bgra8, premul_u8, sample_16_to_8};
use crate::{DecodeLimits, ImageFormat, LoopCount, MediaError};
use png::{
    BitDepth, BlendOp, ColorType, Decoder, DisposeOp, FrameControl, Limits, Transformations,
};
use std::time::Duration;

/// Parsed `acTL` / `fcTL` metadata from a PNG byte stream.
pub(crate) struct ApngMeta {
    pub(crate) loop_count: LoopCount,
    pub(crate) frame_delays: Vec<Duration>,
    /// True when an `fcTL` appears before the first `IDAT`, making the default image frame 0.
    pub(crate) default_is_frame0: bool,
}

/// Converts an APNG `delay_num / delay_den` fraction into a normalized frame delay.
/// Per APNG spec, `delay_den == 0` means 100. Delays under 20 ms become 100 ms like browsers.
pub(crate) fn normalize_apng_delay(delay_num: u16, delay_den: u16) -> Duration {
    let den = if delay_den == 0 {
        100u64
    } else {
        u64::from(delay_den)
    };
    let num = u64::from(delay_num);
    let ms = (num.saturating_mul(1000) + den / 2) / den;
    if ms < 20 {
        Duration::from_millis(100)
    } else {
        Duration::from_millis(ms)
    }
}

/// Scans PNG chunks for APNG animation headers without decompressing any pixel data.
/// Returns `Ok(None)` for static (non-animated) PNGs.
pub(crate) fn scan_apng_meta(
    bytes: &[u8],
    limits: &DecodeLimits,
) -> Result<Option<ApngMeta>, MediaError> {
    if bytes.len() < 8 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Err(MediaError::UnsupportedFormat);
    }
    let mut pos = 8usize;
    let mut saw_actl = false;
    let mut saw_idat = false;
    let mut default_is_frame0 = false;
    let mut loop_count = LoopCount::Infinite;
    let mut delays = Vec::new();
    let mut declared_frames: Option<u32> = None;

    while let Some(header) = bytes.get(pos..pos + 8) {
        let len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let kind = &header[4..8];
        let payload_start = match pos.checked_add(8) {
            Some(p) => p,
            None => break,
        };
        let payload_end = match payload_start.checked_add(len) {
            Some(p) => p,
            None => break,
        };
        let payload = match bytes.get(payload_start..payload_end) {
            Some(p) => p,
            None => break,
        };
        match kind {
            b"acTL" if payload.len() >= 8 => {
                let num_frames =
                    u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                let num_plays =
                    u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                if num_frames == 0 {
                    return Err(MediaError::EmptyAnimation);
                }
                limits.check_frame_count(num_frames)?;
                saw_actl = true;
                declared_frames = Some(num_frames);
                loop_count = if num_plays == 0 {
                    LoopCount::Infinite
                } else {
                    LoopCount::Times(num_plays)
                };
            }
            b"fcTL" if payload.len() >= 26 => {
                let next_count = u32::try_from(delays.len() + 1).unwrap_or(u32::MAX);
                limits.check_frame_count(next_count)?;
                if !saw_idat {
                    default_is_frame0 = true;
                }
                let delay_num = u16::from_be_bytes([payload[20], payload[21]]);
                let delay_den = u16::from_be_bytes([payload[22], payload[23]]);
                delays.push(normalize_apng_delay(delay_num, delay_den));
            }
            b"IDAT" => saw_idat = true,
            b"IEND" => break,
            _ => {}
        }
        // Skip payload + 4-byte CRC.
        pos = match payload_end.checked_add(4) {
            Some(p) => p,
            None => break,
        };
    }

    if !saw_actl {
        return Ok(None);
    }
    if delays.is_empty() {
        return Err(MediaError::EmptyAnimation);
    }
    if let Some(expected) = declared_frames {
        let count = delays.len().min(expected as usize);
        delays.truncate(count);
    }
    Ok(Some(ApngMeta {
        loop_count,
        frame_delays: delays,
        default_is_frame0,
    }))
}

/// Opens a PNG reader configured for APNG frame extraction.
pub(crate) fn open_apng_reader<R: std::io::BufRead + std::io::Seek>(
    reader: R,
    limits: &DecodeLimits,
) -> Result<(png::Reader<R>, Orientation), MediaError> {
    let png_limits = Limits {
        bytes: limits.memory_limit_usize(),
    };
    let mut decoder = Decoder::new_with_limits(reader, png_limits);
    decoder.set_transformations(Transformations::EXPAND);
    let reader = decoder.read_info().map_err(apng_err)?;
    let (w, h) = (reader.info().width, reader.info().height);
    limits.check_dimensions(w, h)?;
    let orientation = reader
        .info()
        .exif_metadata
        .as_deref()
        .map(Orientation::from_exif)
        .unwrap_or_default();
    Ok((reader, orientation))
}

/// Stateful APNG compositor supporting all APNG dispose and blend operations.
pub(crate) struct ApngCompositor {
    width: usize,
    height: usize,
    canvas: Vec<u8>,
    pending_disposal: PendingDisposal,
}

struct SavedRegion {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

enum PendingDisposal {
    None,
    ClearRect {
        left: usize,
        top: usize,
        width: usize,
        height: usize,
    },
    RestorePrevious(SavedRegion),
}

impl ApngCompositor {
    pub(crate) fn new(width: u32, height: u32, limits: &DecodeLimits) -> Result<Self, MediaError> {
        let bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|p| p.checked_mul(4))
            .ok_or_else(|| MediaError::LimitExceeded {
                message: "APNG canvas size overflow".into(),
            })?;
        limits.check_alloc(bytes, "APNG canvas")?;
        let len = usize::try_from(bytes).map_err(|_| MediaError::LimitExceeded {
            message: "APNG canvas size overflow".into(),
        })?;
        Ok(Self {
            width: width as usize,
            height: height as usize,
            canvas: vec![0u8; len],
            pending_disposal: PendingDisposal::None,
        })
    }

    pub(crate) fn apply_frame(&mut self, fc: &FrameControl, rgba: &[u8]) -> Result<(), MediaError> {
        // Apply previous frame's disposal before drawing this frame.
        match std::mem::replace(&mut self.pending_disposal, PendingDisposal::None) {
            PendingDisposal::None => {}
            PendingDisposal::ClearRect {
                left,
                top,
                width,
                height,
            } => {
                for y in top..top + height {
                    let start = (y * self.width + left) * 4;
                    let end = start + width * 4;
                    self.canvas[start..end].fill(0);
                }
            }
            PendingDisposal::RestorePrevious(saved) => {
                for dy in 0..saved.height {
                    let dst_start = ((saved.top + dy) * self.width + saved.left) * 4;
                    let src_start = dy * saved.width * 4;
                    let row_bytes = saved.width * 4;
                    self.canvas[dst_start..dst_start + row_bytes]
                        .copy_from_slice(&saved.pixels[src_start..src_start + row_bytes]);
                }
            }
        }

        let rect = self.clipped_rect(fc);
        self.pending_disposal = match fc.dispose_op {
            DisposeOp::None => PendingDisposal::None,
            DisposeOp::Background => match rect {
                Some((left, top, width, height)) => PendingDisposal::ClearRect {
                    left,
                    top,
                    width,
                    height,
                },
                None => PendingDisposal::None,
            },
            DisposeOp::Previous => match rect {
                Some((left, top, width, height)) => {
                    let mut pixels = vec![0u8; width * height * 4];
                    for dy in 0..height {
                        let src_start = ((top + dy) * self.width + left) * 4;
                        let dst_start = dy * width * 4;
                        let row_bytes = width * 4;
                        pixels[dst_start..dst_start + row_bytes]
                            .copy_from_slice(&self.canvas[src_start..src_start + row_bytes]);
                    }
                    PendingDisposal::RestorePrevious(SavedRegion {
                        left,
                        top,
                        width,
                        height,
                        pixels,
                    })
                }
                None => PendingDisposal::None,
            },
        };

        let Some((left, top, draw_w, draw_h)) = rect else {
            return Ok(());
        };
        let fw = usize::try_from(fc.width).map_err(|_| MediaError::LimitExceeded {
            message: "APNG frame width overflow".into(),
        })?;
        for dy in 0..draw_h {
            let dst_row = (top + dy) * self.width + left;
            let src_row = dy.saturating_mul(fw);
            for dx in 0..draw_w {
                let si = src_row.saturating_add(dx).saturating_mul(4);
                let Some(src_px) = rgba.get(si..si + 4) else {
                    break;
                };
                let di = (dst_row + dx) * 4;
                let dst_px = &mut self.canvas[di..di + 4];
                match fc.blend_op {
                    BlendOp::Source => dst_px.copy_from_slice(src_px),
                    BlendOp::Over => {
                        let [sr, sg, sb, sa] = [src_px[0], src_px[1], src_px[2], src_px[3]];
                        if sa == 255 {
                            dst_px.copy_from_slice(src_px);
                        } else if sa > 0 {
                            let [dr, dg, db, da] = [dst_px[0], dst_px[1], dst_px[2], dst_px[3]];
                            if da == 0 {
                                dst_px.copy_from_slice(src_px);
                            } else {
                                let inv_sa = u32::from(255 - sa);
                                let da_term = u32::from(da) * inv_sa;
                                let out_a_num = u32::from(sa) * 255 + da_term;
                                let out_a = ((out_a_num + 127) / 255) as u8;
                                if out_a == 0 {
                                    dst_px.fill(0);
                                } else {
                                    let blend_ch = |sc: u8, dc: u8| -> u8 {
                                        let num = u32::from(sc) * u32::from(sa) * 255
                                            + u32::from(dc) * da_term;
                                        ((num + out_a_num / 2) / out_a_num).min(255) as u8
                                    };
                                    dst_px[0] = blend_ch(sr, dr);
                                    dst_px[1] = blend_ch(sg, dg);
                                    dst_px[2] = blend_ch(sb, db);
                                    dst_px[3] = out_a;
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn snapshot_premul_bgra8(&self) -> (Vec<u32>, bool) {
        let mut out = Vec::with_capacity(self.width * self.height);
        let mut opaque = true;
        for px in self.canvas.as_chunks::<4>().0 {
            let a = px[3];
            if a == 255 {
                out.push(pack_premul_bgra8(px[0], px[1], px[2], 255));
            } else if a == 0 {
                opaque = false;
                out.push(0);
            } else {
                opaque = false;
                out.push(pack_premul_bgra8(
                    premul_u8(px[0], a),
                    premul_u8(px[1], a),
                    premul_u8(px[2], a),
                    a,
                ));
            }
        }
        (out, opaque)
    }

    fn clipped_rect(&self, fc: &FrameControl) -> Option<(usize, usize, usize, usize)> {
        let left = usize::try_from(fc.x_offset).ok()?;
        let top = usize::try_from(fc.y_offset).ok()?;
        if left >= self.width || top >= self.height {
            return None;
        }
        let max_w = self.width - left;
        let max_h = self.height - top;
        let draw_w = usize::try_from(fc.width).ok()?.min(max_w);
        let draw_h = usize::try_from(fc.height).ok()?.min(max_h);
        if draw_w == 0 || draw_h == 0 {
            return None;
        }
        Some((left, top, draw_w, draw_h))
    }
}

/// Converts a decoded PNG frame buffer into tightly packed straight RGBA8 bytes.
pub(crate) fn png_frame_to_rgba8(
    data: &[u8],
    width: u32,
    height: u32,
    color_type: ColorType,
    bit_depth: BitDepth,
) -> Result<Vec<u8>, MediaError> {
    let pixel_count = usize::try_from(u64::from(width) * u64::from(height)).map_err(|_| {
        MediaError::LimitExceeded {
            message: "APNG frame pixel count overflow".into(),
        }
    })?;
    let mut out = Vec::with_capacity(pixel_count.saturating_mul(4));
    match (color_type, bit_depth) {
        (ColorType::Rgba, BitDepth::Eight) => {
            let need = pixel_count.saturating_mul(4);
            let slice = data.get(..need).ok_or_else(truncated_err)?;
            out.extend_from_slice(slice);
        }
        (ColorType::Rgb, BitDepth::Eight) => {
            let need = pixel_count.saturating_mul(3);
            let slice = data.get(..need).ok_or_else(truncated_err)?;
            for px in slice.as_chunks::<3>().0 {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        (ColorType::Grayscale, BitDepth::Eight) => {
            let slice = data.get(..pixel_count).ok_or_else(truncated_err)?;
            for &y in slice {
                out.extend_from_slice(&[y, y, y, 255]);
            }
        }
        (ColorType::GrayscaleAlpha, BitDepth::Eight) => {
            let need = pixel_count.saturating_mul(2);
            let slice = data.get(..need).ok_or_else(truncated_err)?;
            for px in slice.as_chunks::<2>().0 {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        (ColorType::Rgba, BitDepth::Sixteen) => {
            let need = pixel_count.saturating_mul(8);
            let slice = data.get(..need).ok_or_else(truncated_err)?;
            for px in slice.as_chunks::<8>().0 {
                out.extend_from_slice(&[
                    sample_16_to_8(px[0], px[1]),
                    sample_16_to_8(px[2], px[3]),
                    sample_16_to_8(px[4], px[5]),
                    sample_16_to_8(px[6], px[7]),
                ]);
            }
        }
        (ColorType::Rgb, BitDepth::Sixteen) => {
            let need = pixel_count.saturating_mul(6);
            let slice = data.get(..need).ok_or_else(truncated_err)?;
            for px in slice.as_chunks::<6>().0 {
                out.extend_from_slice(&[
                    sample_16_to_8(px[0], px[1]),
                    sample_16_to_8(px[2], px[3]),
                    sample_16_to_8(px[4], px[5]),
                    255,
                ]);
            }
        }
        (ColorType::Grayscale, BitDepth::Sixteen) => {
            let need = pixel_count.saturating_mul(2);
            let slice = data.get(..need).ok_or_else(truncated_err)?;
            for px in slice.as_chunks::<2>().0 {
                let y = sample_16_to_8(px[0], px[1]);
                out.extend_from_slice(&[y, y, y, 255]);
            }
        }
        (ColorType::GrayscaleAlpha, BitDepth::Sixteen) => {
            let need = pixel_count.saturating_mul(4);
            let slice = data.get(..need).ok_or_else(truncated_err)?;
            for px in slice.as_chunks::<4>().0 {
                let y = sample_16_to_8(px[0], px[1]);
                let a = sample_16_to_8(px[2], px[3]);
                out.extend_from_slice(&[y, y, y, a]);
            }
        }
        (ct, bd) => {
            return Err(MediaError::Decode {
                format: Some(ImageFormat::Png),
                message: format!("unsupported APNG color format ({ct:?}, {bd:?})"),
            });
        }
    }
    Ok(out)
}

fn truncated_err() -> MediaError {
    MediaError::Decode {
        format: Some(ImageFormat::Png),
        message: "APNG frame buffer truncated".into(),
    }
}

pub(crate) fn apng_err(err: png::DecodingError) -> MediaError {
    match err {
        png::DecodingError::LimitsExceeded => MediaError::LimitExceeded {
            message: "APNG decoder exceeded memory limit".into(),
        },
        other => MediaError::Decode {
            format: Some(ImageFormat::Png),
            message: other.to_string(),
        },
    }
}
