use crate::decode::apng::{
    ApngCompositor, apng_err, open_apng_reader, png_frame_to_rgba8, scan_apng_meta,
};
use crate::decode::gif::{GifCompositor, gif_err, normalize_gif_delay, open_gif_decoder};
use crate::exif::Orientation;
use crate::pixel::{
    downscale_area_premul_bgra8, fit_within, rgb8_to_premul_bgra8, rgba8_to_premul_bgra8,
};
use crate::{DecodeLimits, ImageFormat, MediaError};
use gif::Repeat;
use image_webp::{LoopCount as WebpLoopCount, WebPDecoder};
use mara_scene::{Image, ImageId};
use std::collections::VecDeque;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Default maximum number of decoded frames kept in memory by an [`Animation`].
pub const DEFAULT_MAX_ANIM_CACHE_FRAMES: usize = 4;

/// Number of times an animation should play in total.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoopCount {
    /// Loop forever.
    Infinite,
    /// Play a fixed number of total iterations (`Times(1)` plays once).
    Times(u32),
}

/// Result returned by [`Animation::frame_at`].
#[derive(Clone, Debug)]
pub struct FrameQuery {
    /// Premultiplied BGRA8 image for the requested timestamp.
    pub image: Image,
    /// True when the frame has no transparent pixels.
    pub is_opaque: bool,
    /// Time remaining until the next frame should be shown, or `None` when stopped.
    pub next_due: Option<Duration>,
    /// Zero-based index of the returned frame.
    pub frame_index: usize,
    /// True when the animation has finished all configured loops (or has only 1 frame).
    pub finished: bool,
}

#[derive(Clone)]
struct CachedFrame {
    index: usize,
    image: Image,
    is_opaque: bool,
}

enum DecoderState {
    Idle,
    Gif {
        // Boxed to keep enum size small.
        next_frame: usize,
        compositor: Box<GifCompositor>,
    },
    Webp {
        next_frame: usize,
    },
    Apng {
        next_frame: usize,
        compositor: Box<ApngCompositor>,
    },
}

/// On-demand animated image decoder supporting GIF, animated WebP, and APNG.
///
/// Frames are decoded sequentially on demand and at most a small bounded cache of decoded
/// frames is kept in memory (default 4).
pub struct Animation {
    bytes: Arc<[u8]>,
    format: ImageFormat,
    size: (u32, u32),
    loop_count: LoopCount,
    frame_delays: Vec<Duration>,
    total_duration: Duration,
    target: Option<(u32, u32)>,
    limits: DecodeLimits,
    image_id: ImageId,
    max_cached_frames: usize,
    cache: VecDeque<CachedFrame>,
    state: DecoderState,
    // Keep sequential decoders alive across calls via owned byte offsets / reset-on-backward.
    gif_decoder: Option<gif::Decoder<Cursor<ArcBytes>>>,
    webp_decoder: Option<WebPDecoder<Cursor<ArcBytes>>>,
    apng_decoder: Option<png::Reader<Cursor<ArcBytes>>>,
    webp_orientation: Orientation,
    webp_has_alpha: bool,
    apng_default_is_frame0: bool,
    apng_orientation: Orientation,
}

impl std::fmt::Debug for Animation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Animation")
            .field("format", &self.format)
            .field("size", &self.size)
            .field("frame_count", &self.frame_delays.len())
            .field("loop_count", &self.loop_count)
            .field("total_duration", &self.total_duration)
            .field("cached_frames", &self.cache.len())
            .finish()
    }
}

/// Read-only wrapper around `Arc<[u8]>` implementing `AsRef<[u8]>` for `Cursor`.
#[derive(Clone)]
struct ArcBytes(Arc<[u8]>);

impl AsRef<[u8]> for ArcBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Animation {
    /// Opens an animated GIF, WebP, or APNG from encoded bytes.
    pub fn from_bytes(
        bytes: impl Into<Arc<[u8]>>,
        image_id: ImageId,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
    ) -> Result<Self, MediaError> {
        let bytes: Arc<[u8]> = bytes.into();
        if (bytes.len() as u64) > limits.max_file_bytes {
            return Err(MediaError::LimitExceeded {
                message: format!(
                    "animation input {} bytes exceeds limit {} bytes",
                    bytes.len(),
                    limits.max_file_bytes
                ),
            });
        }
        let format = ImageFormat::detect(&bytes).ok_or(MediaError::UnsupportedFormat)?;
        match format {
            ImageFormat::Gif => Self::open_gif(bytes, image_id, target, limits),
            ImageFormat::Webp => Self::open_webp(bytes, image_id, target, limits),
            ImageFormat::Png => Self::open_apng(bytes, image_id, target, limits),
            _ => Err(MediaError::UnsupportedFormat),
        }
    }

    /// Opens an animated GIF, WebP, or APNG from disk.
    pub fn from_file(
        path: impl AsRef<Path>,
        image_id: ImageId,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
    ) -> Result<Self, MediaError> {
        let meta = fs::metadata(path.as_ref())?;
        if meta.len() > limits.max_file_bytes {
            return Err(MediaError::LimitExceeded {
                message: format!(
                    "file size {} bytes exceeds limit {} bytes",
                    meta.len(),
                    limits.max_file_bytes
                ),
            });
        }
        let bytes = fs::read(path)?;
        Self::from_bytes(bytes, image_id, target, limits)
    }

    /// Source canvas dimensions before target downscaling.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Detected container format (`Gif` or `Webp`).
    pub fn format(&self) -> ImageFormat {
        self.format
    }

    /// Number of frames in one loop.
    pub fn frame_count(&self) -> usize {
        self.frame_delays.len()
    }

    /// Configured loop behavior.
    pub fn loop_count(&self) -> LoopCount {
        self.loop_count
    }

    /// Normalized delay for each frame in order.
    pub fn frame_delays(&self) -> &[Duration] {
        &self.frame_delays
    }

    /// Duration of one full loop.
    pub fn total_duration(&self) -> Duration {
        self.total_duration
    }

    /// Number of decoded frames currently retained in the animation's small cache.
    pub fn cached_frame_count(&self) -> usize {
        self.cache.len()
    }

    /// Sets the maximum number of decoded frames kept cached (minimum 1).
    pub fn set_max_cached_frames(&mut self, max_frames: usize) {
        self.max_cached_frames = max_frames.max(1);
        while self.cache.len() > self.max_cached_frames {
            self.cache.pop_front();
        }
    }

    /// Returns the image frame active at `time` and when the next frame is due.
    pub fn frame_at(&mut self, time: Duration) -> Result<FrameQuery, MediaError> {
        let count = self.frame_delays.len();
        if count == 0 {
            return Err(MediaError::EmptyAnimation);
        }
        if count == 1 || self.total_duration.is_zero() {
            let (image, is_opaque) = self.decode_frame_index(0)?;
            return Ok(FrameQuery {
                image,
                is_opaque,
                next_due: None,
                frame_index: 0,
                finished: true,
            });
        }

        let (frame_index, next_due, finished) = match self.loop_count {
            LoopCount::Times(loops) => {
                let loops = loops.max(1);
                let total_nanos = self
                    .total_duration
                    .as_nanos()
                    .saturating_mul(u128::from(loops));
                if time.as_nanos() >= total_nanos {
                    (count - 1, None, true)
                } else {
                    let (idx, rem) = self.locate_time(time);
                    (idx, Some(rem), false)
                }
            }
            LoopCount::Infinite => {
                let (idx, rem) = self.locate_time(time);
                (idx, Some(rem), false)
            }
        };

        let (image, is_opaque) = self.decode_frame_index(frame_index)?;
        Ok(FrameQuery {
            image,
            is_opaque,
            next_due,
            frame_index,
            finished,
        })
    }

    fn locate_time(&self, time: Duration) -> (usize, Duration) {
        let loop_ns = self.total_duration.as_nanos();
        let mut cursor_ns = time.as_nanos() % loop_ns;
        for (idx, &delay) in self.frame_delays.iter().enumerate() {
            let d_ns = delay.as_nanos();
            if cursor_ns < d_ns {
                let rem_ns = d_ns - cursor_ns;
                let rem = Duration::from_nanos(u64::try_from(rem_ns).unwrap_or(u64::MAX));
                return (idx, rem);
            }
            cursor_ns -= d_ns;
        }
        let last = self.frame_delays.len() - 1;
        (last, self.frame_delays[last])
    }

    fn open_gif(
        bytes: Arc<[u8]>,
        image_id: ImageId,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
    ) -> Result<Self, MediaError> {
        let mut scanner = open_gif_decoder(&bytes, &limits, true)?;
        let size = (u32::from(scanner.width()), u32::from(scanner.height()));
        let mut frame_delays = Vec::new();
        while let Some(frame) = scanner.next_frame_info().map_err(gif_err)? {
            let next_count = u32::try_from(frame_delays.len() + 1).unwrap_or(u32::MAX);
            limits.check_frame_count(next_count)?;
            frame_delays.push(normalize_gif_delay(frame.delay));
        }
        if frame_delays.is_empty() {
            return Err(MediaError::EmptyAnimation);
        }
        let loop_count = if frame_delays.len() == 1 {
            LoopCount::Times(1)
        } else {
            match scanner.repeat() {
                Repeat::Infinite => LoopCount::Infinite,
                // gif stores the raw NETSCAPE2.0 extra-repeat count (0 when absent).
                Repeat::Finite(extra) => LoopCount::Times(u32::from(extra).saturating_add(1)),
            }
        };
        let total_duration = frame_delays
            .iter()
            .copied()
            .fold(Duration::ZERO, Duration::saturating_add);

        Ok(Self {
            bytes,
            format: ImageFormat::Gif,
            size,
            loop_count,
            frame_delays,
            total_duration,
            target,
            limits,
            image_id,
            max_cached_frames: DEFAULT_MAX_ANIM_CACHE_FRAMES,
            cache: VecDeque::new(),
            state: DecoderState::Idle,
            gif_decoder: None,
            webp_decoder: None,
            apng_decoder: None,
            webp_orientation: Orientation::Normal,
            webp_has_alpha: true,
            apng_default_is_frame0: false,
            apng_orientation: Orientation::Normal,
        })
    }

    fn open_apng(
        bytes: Arc<[u8]>,
        image_id: ImageId,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
    ) -> Result<Self, MediaError> {
        let meta = scan_apng_meta(&bytes, &limits)?;
        let (reader, orientation) =
            open_apng_reader(Cursor::new(ArcBytes(Arc::clone(&bytes))), &limits)?;
        let size = (reader.info().width, reader.info().height);
        let (frame_delays, loop_count, default_is_frame0) = match meta {
            Some(m) => (m.frame_delays, m.loop_count, m.default_is_frame0),
            None => (vec![Duration::ZERO], LoopCount::Times(1), true),
        };
        let total_duration = frame_delays
            .iter()
            .copied()
            .fold(Duration::ZERO, Duration::saturating_add);
        Ok(Self {
            bytes,
            format: ImageFormat::Png,
            size,
            loop_count,
            frame_delays,
            total_duration,
            target,
            limits,
            image_id,
            max_cached_frames: DEFAULT_MAX_ANIM_CACHE_FRAMES,
            cache: VecDeque::new(),
            state: DecoderState::Idle,
            gif_decoder: None,
            webp_decoder: None,
            apng_decoder: Some(reader),
            webp_orientation: Orientation::Normal,
            webp_has_alpha: true,
            apng_default_is_frame0: default_is_frame0,
            apng_orientation: orientation,
        })
    }

    fn open_webp(
        bytes: Arc<[u8]>,
        image_id: ImageId,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
    ) -> Result<Self, MediaError> {
        let mut decoder =
            WebPDecoder::new(Cursor::new(ArcBytes(Arc::clone(&bytes)))).map_err(webp_err)?;
        decoder.set_memory_limit(limits.memory_limit_usize());
        let size = decoder.dimensions();
        limits.check_dimensions(size.0, size.1)?;
        let has_alpha = decoder.has_alpha();
        let orientation = decoder
            .exif_metadata()
            .ok()
            .flatten()
            .map(|e| Orientation::from_exif(&e))
            .unwrap_or_default();

        let (frame_delays, loop_count) = if decoder.is_animated() {
            let num_frames = decoder.num_frames();
            if num_frames == 0 {
                return Err(MediaError::EmptyAnimation);
            }
            limits.check_frame_count(num_frames)?;
            let mut delays = scan_webp_anmf_delays(&bytes, limits.max_frames)?;
            if delays.is_empty() {
                let total_ms = decoder.loop_duration();
                let per_frame = (total_ms / u64::from(num_frames)).max(100);
                delays = vec![Duration::from_millis(per_frame); num_frames as usize];
            }
            let lc = match decoder.loop_count() {
                WebpLoopCount::Forever => LoopCount::Infinite,
                WebpLoopCount::Times(n) => LoopCount::Times(u32::from(n.get())),
            };
            (delays, lc)
        } else {
            (vec![Duration::ZERO], LoopCount::Times(1))
        };

        let total_duration = frame_delays
            .iter()
            .copied()
            .fold(Duration::ZERO, Duration::saturating_add);

        Ok(Self {
            bytes,
            format: ImageFormat::Webp,
            size,
            loop_count,
            frame_delays,
            total_duration,
            target,
            limits,
            image_id,
            max_cached_frames: DEFAULT_MAX_ANIM_CACHE_FRAMES,
            cache: VecDeque::new(),
            state: DecoderState::Idle,
            gif_decoder: None,
            webp_decoder: Some(decoder),
            apng_decoder: None,
            webp_orientation: orientation,
            webp_has_alpha: has_alpha,
            apng_default_is_frame0: false,
            apng_orientation: Orientation::Normal,
        })
    }

    fn decode_frame_index(&mut self, target_index: usize) -> Result<(Image, bool), MediaError> {
        if let Some(hit) = self.cache.iter().find(|f| f.index == target_index) {
            return Ok((hit.image.clone(), hit.is_opaque));
        }

        match self.format {
            ImageFormat::Gif => self.decode_gif_frame(target_index),
            ImageFormat::Webp => self.decode_webp_frame(target_index),
            ImageFormat::Png => self.decode_apng_frame(target_index),
            _ => Err(MediaError::UnsupportedFormat),
        }
    }

    fn decode_apng_frame(&mut self, target_index: usize) -> Result<(Image, bool), MediaError> {
        let needs_reset = match &self.state {
            DecoderState::Apng { next_frame, .. } => target_index < *next_frame,
            _ => true,
        };
        if needs_reset {
            let (mut reader, _) =
                open_apng_reader(Cursor::new(ArcBytes(Arc::clone(&self.bytes))), &self.limits)?;
            let is_static = self.frame_delays.len() == 1 && self.total_duration.is_zero();
            if !is_static && !self.apng_default_is_frame0 {
                let _ = reader.next_frame_info().map_err(apng_err)?;
            }
            let compositor = ApngCompositor::new(self.size.0, self.size.1, &self.limits)?;
            self.apng_decoder = Some(reader);
            self.state = DecoderState::Apng {
                next_frame: 0,
                compositor: Box::new(compositor),
            };
        }

        let is_static = self.frame_delays.len() == 1 && self.total_duration.is_zero();
        let reader = self
            .apng_decoder
            .as_mut()
            .ok_or(MediaError::EmptyAnimation)?;
        let DecoderState::Apng {
            next_frame,
            compositor,
        } = &mut self.state
        else {
            return Err(MediaError::EmptyAnimation);
        };

        let mut last = None;
        while *next_frame <= target_index {
            let idx = *next_frame;
            let fc = if is_static {
                None
            } else if idx > 0 {
                Some(*reader.next_frame_info().map_err(apng_err)?)
            } else {
                Some(
                    reader
                        .info()
                        .frame_control
                        .ok_or(MediaError::EmptyAnimation)?,
                )
            };
            let buf_size =
                reader
                    .output_buffer_size()
                    .ok_or_else(|| MediaError::LimitExceeded {
                        message: "APNG frame buffer overflow".into(),
                    })?;
            self.limits.check_alloc(buf_size as u64, "APNG frame")?;
            let mut raw = vec![0u8; buf_size];
            let info = reader.next_frame(&mut raw).map_err(apng_err)?;
            let rgba = png_frame_to_rgba8(
                &raw[..info.buffer_size()],
                info.width,
                info.height,
                info.color_type,
                info.bit_depth,
            )?;
            let fc = fc.unwrap_or(png::FrameControl {
                width: info.width,
                height: info.height,
                blend_op: png::BlendOp::Source,
                ..png::FrameControl::default()
            });
            compositor.apply_frame(&fc, &rgba)?;
            *next_frame += 1;
            if idx == target_index {
                let (pixels, is_opaque) = compositor.snapshot_premul_bgra8();
                let image = finalize_frame_image(
                    pixels,
                    self.size.0,
                    self.size.1,
                    self.apng_orientation,
                    is_opaque,
                    self.target,
                    self.image_id,
                    (idx as u64) + 1,
                );
                last = Some((idx, image, is_opaque));
            }
        }
        let (idx, image, is_opaque) = last.ok_or(MediaError::EmptyAnimation)?;
        self.push_cache(idx, image.clone(), is_opaque);
        Ok((image, is_opaque))
    }

    fn decode_gif_frame(&mut self, target_index: usize) -> Result<(Image, bool), MediaError> {
        let needs_reset = match &self.state {
            DecoderState::Gif { next_frame, .. } => target_index < *next_frame,
            _ => true,
        };
        if needs_reset {
            let mut opts = gif::DecodeOptions::new();
            opts.set_color_output(gif::ColorOutput::RGBA);
            opts.check_frame_consistency(true);
            if let Some(mem) = std::num::NonZeroU64::new(self.limits.max_memory_bytes.max(1)) {
                opts.set_memory_limit(gif::MemoryLimit::Bytes(mem));
            }
            let dec = opts
                .read_info(Cursor::new(ArcBytes(Arc::clone(&self.bytes))))
                .map_err(gif_err)?;
            let compositor = GifCompositor::new(self.size.0, self.size.1, &self.limits)?;
            self.gif_decoder = Some(dec);
            self.state = DecoderState::Gif {
                next_frame: 0,
                compositor: Box::new(compositor),
            };
        }

        let mut last_result = None;
        let dec = self
            .gif_decoder
            .as_mut()
            .ok_or(MediaError::EmptyAnimation)?;
        let DecoderState::Gif {
            next_frame,
            compositor,
        } = &mut self.state
        else {
            return Err(MediaError::EmptyAnimation);
        };

        while *next_frame <= target_index {
            let idx = *next_frame;
            let frame = dec
                .read_next_frame()
                .map_err(gif_err)?
                .ok_or(MediaError::EmptyAnimation)?;
            compositor.apply_frame(frame);
            *next_frame += 1;

            if idx == target_index {
                let (pixels, is_opaque) = compositor.snapshot_premul_bgra8();
                let image = finalize_frame_image(
                    pixels,
                    self.size.0,
                    self.size.1,
                    Orientation::Normal,
                    is_opaque,
                    self.target,
                    self.image_id,
                    (idx as u64) + 1,
                );
                last_result = Some((idx, image, is_opaque));
            }
        }
        let (idx, image, is_opaque) = last_result.ok_or(MediaError::EmptyAnimation)?;
        self.push_cache(idx, image.clone(), is_opaque);
        Ok((image, is_opaque))
    }

    fn decode_webp_frame(&mut self, target_index: usize) -> Result<(Image, bool), MediaError> {
        let dec = match self.webp_decoder.as_mut() {
            Some(d) => d,
            None => {
                let mut d = WebPDecoder::new(Cursor::new(ArcBytes(Arc::clone(&self.bytes))))
                    .map_err(webp_err)?;
                d.set_memory_limit(self.limits.memory_limit_usize());
                self.webp_decoder = Some(d);
                self.webp_decoder
                    .as_mut()
                    .ok_or(MediaError::EmptyAnimation)?
            }
        };

        let buf_size = dec
            .output_buffer_size()
            .ok_or_else(|| MediaError::LimitExceeded {
                message: "WebP animation buffer overflow".into(),
            })?;
        self.limits
            .check_alloc(buf_size as u64, "WebP animation frame")?;

        if !dec.is_animated() {
            let mut raw = vec![0u8; buf_size];
            dec.read_image(&mut raw).map_err(webp_err)?;
            let pixels = if self.webp_has_alpha {
                rgba8_to_premul_bgra8(&raw)
            } else {
                rgb8_to_premul_bgra8(&raw)
            };
            let image = finalize_frame_image(
                pixels,
                self.size.0,
                self.size.1,
                self.webp_orientation,
                !self.webp_has_alpha,
                self.target,
                self.image_id,
                1,
            );
            self.push_cache(0, image.clone(), !self.webp_has_alpha);
            return Ok((image, !self.webp_has_alpha));
        }

        let current_next = match &self.state {
            DecoderState::Webp { next_frame } => *next_frame,
            _ => 0,
        };
        let mut next_frame = if target_index < current_next {
            dec.reset_animation();
            0
        } else {
            current_next
        };

        let mut raw = vec![0u8; buf_size];
        let mut last_result = None;
        while next_frame <= target_index {
            let idx = next_frame;
            dec.read_frame(&mut raw).map_err(webp_err)?;
            next_frame += 1;

            if idx == target_index {
                let pixels = if self.webp_has_alpha {
                    rgba8_to_premul_bgra8(&raw)
                } else {
                    rgb8_to_premul_bgra8(&raw)
                };
                let image = finalize_frame_image(
                    pixels,
                    self.size.0,
                    self.size.1,
                    self.webp_orientation,
                    !self.webp_has_alpha,
                    self.target,
                    self.image_id,
                    (idx as u64) + 1,
                );
                last_result = Some((idx, image, !self.webp_has_alpha));
            }
        }
        self.state = DecoderState::Webp { next_frame };
        let (idx, image, is_opaque) = last_result.ok_or(MediaError::EmptyAnimation)?;
        self.push_cache(idx, image.clone(), is_opaque);
        Ok((image, is_opaque))
    }

    /// Keeps the newest frame, and older ones only as far as they fit in the
    /// memory limit beside it.
    fn push_cache(&mut self, index: usize, image: Image, is_opaque: bool) {
        let bytes = |image: &Image| image.pixels.len() as u64 * 4;
        let mut total = bytes(&image) + self.cache.iter().map(|f| bytes(&f.image)).sum::<u64>();
        while self.cache.len() >= self.max_cached_frames || total > self.limits.max_memory_bytes {
            let Some(old) = self.cache.pop_front() else {
                break;
            };
            total -= bytes(&old.image);
        }
        self.cache.push_back(CachedFrame {
            index,
            image,
            is_opaque,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_frame_image(
    pixels: Vec<u32>,
    width: u32,
    height: u32,
    orientation: Orientation,
    is_opaque: bool,
    target: Option<(u32, u32)>,
    image_id: ImageId,
    revision: u64,
) -> Image {
    let (pixels, ow, oh) = orientation.apply(pixels, width, height);
    let (pixels, fw, fh) = match target {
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
    Image::new(image_id, (fw, fh), revision, pixels).with_opaque(is_opaque)
}

/// Scans RIFF `ANMF` chunks in a WebP file to read per-frame durations without decoding pixels.
fn scan_webp_anmf_delays(bytes: &[u8], max_frames: u32) -> Result<Vec<Duration>, MediaError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Ok(Vec::new());
    }
    let mut delays = Vec::new();
    let mut pos = 12usize;
    while let Some(header) = bytes.get(pos..pos + 8) {
        let fourcc = &header[0..4];
        let chunk_size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let payload_start = match pos.checked_add(8) {
            Some(p) => p,
            None => break,
        };
        if fourcc == b"ANMF" {
            let next_count = u32::try_from(delays.len() + 1).unwrap_or(u32::MAX);
            if next_count > max_frames {
                return Err(MediaError::LimitExceeded {
                    message: format!("frame count {next_count} exceeds limit {max_frames}"),
                });
            }
            // ANMF header: 3+3 offset, 3+3 size, 3 duration LE (ms), 1 flags.
            if let Some(d) = bytes.get(payload_start + 12..payload_start + 15) {
                let raw_ms = u32::from_le_bytes([d[0], d[1], d[2], 0]);
                // Normalize ultra-short WebP delays like browsers (<= 10 ms -> 100 ms).
                let ms = if raw_ms <= 10 { 100 } else { raw_ms };
                delays.push(Duration::from_millis(u64::from(ms)));
            }
        }
        let padded = chunk_size.saturating_add(chunk_size & 1);
        pos = match payload_start.checked_add(padded) {
            Some(p) => p,
            None => break,
        };
    }
    Ok(delays)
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
