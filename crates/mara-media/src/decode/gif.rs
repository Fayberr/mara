use crate::pixel::{fit_within, pack_premul_bgra8, resample_area_premul_bgra8};
use crate::{DecodeLimits, DecodeOptions, DecodedImage, ImageFormat, MediaError};
use gif::{ColorOutput, DecodeOptions as GifOptions, Decoder, DisposalMethod, Frame};
use mara_scene::{Image, ImageId};
use std::io::{BufRead, Cursor};
use std::num::NonZeroU64;
use std::sync::Arc;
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

pub(crate) fn open_gif_decoder<R: BufRead>(
    reader: R,
    limits: &DecodeLimits,
    skip_frame_decoding: bool,
) -> Result<Decoder<R>, MediaError> {
    let mut opts = GifOptions::new();
    opts.set_color_output(ColorOutput::Indexed);
    opts.check_frame_consistency(true);
    opts.skip_frame_decoding(skip_frame_decoding);
    if let Some(mem) = NonZeroU64::new(limits.max_memory_bytes.max(1)) {
        opts.set_memory_limit(gif::MemoryLimit::Bytes(mem));
    }
    let decoder = opts.read_info(reader).map_err(gif_err)?;
    let (w, h) = (u32::from(decoder.width()), u32::from(decoder.height()));
    limits.check_dimensions(w, h)?;
    Ok(decoder)
}

/// Stateful GIF canvas compositor supporting all four GIF disposal methods.
pub(crate) struct GifCompositor {
    width: usize,
    height: usize,
    canvas: Vec<u32>,
    indices: Vec<u8>,
    pending_disposal: PendingDisposal,
}

struct SavedRegion {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    pixels: Vec<u32>,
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
        })? / size_of::<u32>();
        Ok(Self {
            width: width as usize,
            height: height as usize,
            canvas: vec![0; len],
            indices: Vec::new(),
            pending_disposal: PendingDisposal::None,
        })
    }

    pub(crate) fn read_frame(
        &mut self,
        decoder: &mut Decoder<impl BufRead>,
    ) -> Result<(), MediaError> {
        let frame = decoder
            .next_frame_info()
            .map_err(gif_err)?
            .ok_or(MediaError::EmptyAnimation)?;
        // Frame consistency checking keeps this within the checked canvas size.
        // The GIF decoder handles interlacing while writing into this reused buffer.
        self.indices
            .resize(usize::from(frame.width) * usize::from(frame.height), 0);
        decoder
            .read_into_buffer(&mut self.indices)
            .map_err(gif_err)?;
        let frame = decoder
            .current_frame_info()
            .ok_or(MediaError::EmptyAnimation)?;
        self.apply_frame(frame, decoder.global_palette());
        Ok(())
    }

    fn apply_frame(&mut self, frame: &Frame<'_>, global_palette: Option<&[u8]>) {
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
                    let start = y * self.width + left;
                    self.canvas[start..start + width].fill(0);
                }
            }
            PendingDisposal::RestorePrevious(saved) => {
                for dy in 0..saved.height {
                    let dst_start = (saved.top + dy) * self.width + saved.left;
                    let src_start = dy * saved.width;
                    self.canvas[dst_start..dst_start + saved.width]
                        .copy_from_slice(&saved.pixels[src_start..src_start + saved.width]);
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
                    let mut pixels = Vec::with_capacity(width * height);
                    for dy in 0..height {
                        let start = (top + dy) * self.width + left;
                        pixels.extend_from_slice(&self.canvas[start..start + width]);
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
        let mut palette = [0; 256];
        let colors = frame
            .palette
            .as_deref()
            .or(global_palette)
            .unwrap_or_default();
        for (dst, &[r, g, b]) in palette.iter_mut().zip(colors.as_chunks::<3>().0) {
            *dst = pack_premul_bgra8(r, g, b, 255);
        }
        if let Some(transparent) = frame.transparent {
            palette[usize::from(transparent)] = 0;
        }
        // Zero denotes a transparent or absent palette entry. GIF has binary
        // alpha, so opaque palette colors already have their final BGRA value.
        for (dy, src_row) in self
            .indices
            .chunks_exact(usize::from(frame.width))
            .take(draw_h)
            .enumerate()
        {
            let dst_row = (top + dy) * self.width + left;
            for (dst, &index) in self.canvas[dst_row..dst_row + draw_w]
                .iter_mut()
                .zip(src_row)
            {
                let pixel = palette[usize::from(index)];
                if pixel != 0 {
                    *dst = pixel;
                }
            }
        }
    }

    /// Publishes an immutable snapshot, writing pixels into the shared allocation.
    pub(crate) fn snapshot_image(
        &self,
        target: Option<(u32, u32)>,
        id: ImageId,
        revision: u64,
    ) -> Image {
        let size = (self.width as u32, self.height as u32);
        let out_size = target.map_or(size, |(w, h)| fit_within(size.0, size.1, w, h));
        let opaque = !self.canvas.contains(&0);
        let pixels: Arc<[u32]> = if out_size == size {
            Arc::from(self.canvas.as_slice())
        } else {
            let out = (out_size.0 as usize, out_size.1 as usize);
            let mut pixels: Arc<[u32]> = std::iter::repeat_n(0, out.0 * out.1).collect();
            resample_area_premul_bgra8(
                &self.canvas,
                (self.width, self.height),
                Arc::get_mut(&mut pixels).expect("a new snapshot is uniquely owned"),
                out,
                opaque,
            );
            pixels
        };
        Image::new(id, out_size, revision, pixels).with_opaque(opaque)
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
    let mut decoder = open_gif_decoder(Cursor::new(bytes), &options.limits, false)?;
    let width = u32::from(decoder.width());
    let height = u32::from(decoder.height());
    let mut compositor = GifCompositor::new(width, height, &options.limits)?;
    compositor.read_frame(&mut decoder)?;
    let image = compositor.snapshot_image(options.target, options.id, options.revision);
    Ok(DecodedImage {
        is_opaque: image.opaque,
        image,
        format: ImageFormat::Gif,
        original_size: (width, height),
    })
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
