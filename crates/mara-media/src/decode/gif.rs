use crate::decode::finalize_pixels;
use crate::exif::Orientation;
use crate::pixel::{pack_premul_bgra8, premul_u8};
use crate::{DecodeLimits, DecodeOptions, DecodedImage, ImageFormat, MediaError};
use gif::{ColorOutput, DecodeOptions as GifOptions, Decoder, DisposalMethod, Frame};
use std::io::Cursor;
use std::num::NonZeroU64;
use std::time::Duration;

/// Converts a GIF centisecond frame delay using browser rules: delays under 20 ms become 100 ms.
pub(crate) fn normalize_gif_delay(delay_cs: u16) -> Duration {
    let ms = u64::from(delay_cs).saturating_mul(10);
    if ms < 20 {
        Duration::from_millis(100)
    } else {
        Duration::from_millis(ms)
    }
}

pub(crate) fn open_gif_decoder<'a>(
    bytes: &'a [u8],
    limits: &DecodeLimits,
    skip_frame_decoding: bool,
) -> Result<Decoder<Cursor<&'a [u8]>>, MediaError> {
    let mut opts = GifOptions::new();
    opts.set_color_output(ColorOutput::RGBA);
    opts.check_frame_consistency(true);
    opts.skip_frame_decoding(skip_frame_decoding);
    if let Some(mem) = NonZeroU64::new(limits.max_memory_bytes.max(1)) {
        opts.set_memory_limit(gif::MemoryLimit::Bytes(mem));
    }
    let decoder = opts.read_info(Cursor::new(bytes)).map_err(gif_err)?;
    let (w, h) = (u32::from(decoder.width()), u32::from(decoder.height()));
    limits.check_dimensions(w, h)?;
    Ok(decoder)
}

/// Stateful GIF canvas compositor supporting all four GIF disposal methods.
pub(crate) struct GifCompositor {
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

impl GifCompositor {
    pub(crate) fn new(width: u32, height: u32, limits: &DecodeLimits) -> Result<Self, MediaError> {
        let bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|p| p.checked_mul(4))
            .ok_or_else(|| MediaError::LimitExceeded {
                message: "GIF canvas size overflow".into(),
            })?;
        limits.check_alloc(bytes, "GIF canvas")?;
        let len = usize::try_from(bytes).map_err(|_| MediaError::LimitExceeded {
            message: "GIF canvas size overflow".into(),
        })?;
        Ok(Self {
            width: width as usize,
            height: height as usize,
            canvas: vec![0u8; len],
            pending_disposal: PendingDisposal::None,
        })
    }

    pub(crate) fn apply_frame(&mut self, frame: &Frame<'_>) {
        // Apply previous frame's disposal before drawing the new frame.
        match std::mem::replace(&mut self.pending_disposal, PendingDisposal::None) {
            PendingDisposal::None => {}
            PendingDisposal::ClearRect {
                left,
                top,
                width,
                height,
            } => {
                // Modern browsers clear DisposalMethod::Background to transparent.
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

        let rect = self.clipped_rect(frame);
        self.pending_disposal = match frame.dispose {
            DisposalMethod::Any | DisposalMethod::Keep => PendingDisposal::None,
            DisposalMethod::Background => match rect {
                Some((left, top, width, height)) => PendingDisposal::ClearRect {
                    left,
                    top,
                    width,
                    height,
                },
                None => PendingDisposal::None,
            },
            DisposalMethod::Previous => match rect {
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
            return;
        };
        let frame_w = usize::from(frame.width);
        let src = &*frame.buffer;
        for dy in 0..draw_h {
            let dst_row = (top + dy) * self.width + left;
            let src_row = dy * frame_w;
            for dx in 0..draw_w {
                let si = (src_row + dx).saturating_mul(4);
                let Some(px) = src.get(si..si + 4) else {
                    break;
                };
                if px[3] != 0 {
                    let di = (dst_row + dx) * 4;
                    self.canvas[di..di + 4].copy_from_slice(px);
                }
            }
        }
    }

    /// Converts the current canvas to premultiplied BGRA8 `u32` pixels and reports opacity.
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

    fn clipped_rect(&self, frame: &Frame<'_>) -> Option<(usize, usize, usize, usize)> {
        let left = usize::from(frame.left);
        let top = usize::from(frame.top);
        if left >= self.width || top >= self.height {
            return None;
        }
        let max_w = self.width - left;
        let max_h = self.height - top;
        let draw_w = usize::from(frame.width).min(max_w);
        let draw_h = usize::from(frame.height).min(max_h);
        if draw_w == 0 || draw_h == 0 {
            return None;
        }
        Some((left, top, draw_w, draw_h))
    }
}

pub(crate) fn decode_gif(
    bytes: &[u8],
    options: &DecodeOptions,
) -> Result<DecodedImage, MediaError> {
    let mut decoder = open_gif_decoder(bytes, &options.limits, false)?;
    let width = u32::from(decoder.width());
    let height = u32::from(decoder.height());
    let frame = decoder
        .read_next_frame()
        .map_err(gif_err)?
        .ok_or(MediaError::EmptyAnimation)?;
    let mut compositor = GifCompositor::new(width, height, &options.limits)?;
    compositor.apply_frame(frame);
    let (pixels, is_opaque) = compositor.snapshot_premul_bgra8();
    Ok(finalize_pixels(
        pixels,
        width,
        height,
        Orientation::Normal,
        is_opaque,
        ImageFormat::Gif,
        options,
    ))
}

pub(crate) fn gif_err(err: gif::DecodingError) -> MediaError {
    match err {
        gif::DecodingError::MemoryLimit | gif::DecodingError::OutOfMemory => {
            MediaError::LimitExceeded {
                message: err.to_string(),
            }
        }
        other => MediaError::Decode {
            format: Some(ImageFormat::Gif),
            message: other.to_string(),
        },
    }
}
