//! Decoded video frames and the operation that draws one.
//!
//! Mara has no codec. An app decodes, wraps the decoder's buffers in a
//! [`VideoFrame`] without copying them, and pushes it into a
//! [`VideoSource`](crate::VideoSource). Both renderers take the same frame,
//! the same color matrix and the same coordinate mapping from here, so they
//! draw the same pixels.

use std::any::Any;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use crate::Shape;
use mara_types::{Affine, Rect};

/// Frames larger than this on either side are refused.
pub const MAX_VIDEO_SIDE: u32 = 16384;

/// Which luma and chroma weights turn YUV into RGB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorMatrix {
    /// Standard definition: webcams and old material.
    Bt601,
    /// High definition, the usual choice.
    #[default]
    Bt709,
}

/// Whether luma and chroma use all 256 values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorRange {
    /// Luma 16 to 235, chroma 16 to 240 ("TV range").
    #[default]
    Limited,
    /// 0 to 255 ("PC range"), as most phone cameras and JPEG.
    Full,
}

/// How to read the YUV values of a frame. BGRA frames ignore it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct VideoColor {
    pub matrix: ColorMatrix,
    pub range: ColorRange,
}

impl VideoColor {
    pub const fn new(matrix: ColorMatrix, range: ColorRange) -> Self {
        Self { matrix, range }
    }

    /// The conversion in 16.16 fixed point.
    pub const fn fixed(self) -> YuvMatrix {
        // round(coefficient * 65536) of the exact definitions.
        let (rv, gu, gv, bu) = match (self.matrix, self.range) {
            (ColorMatrix::Bt601, ColorRange::Limited) => (104_597, 25_675, 53_279, 132_201),
            (ColorMatrix::Bt601, ColorRange::Full) => (91_881, 22_554, 46_802, 116_130),
            (ColorMatrix::Bt709, ColorRange::Limited) => (117_489, 13_975, 34_925, 138_438),
            (ColorMatrix::Bt709, ColorRange::Full) => (103_206, 12_276, 30_679, 121_609),
        };
        let (y_offset, y_scale) = match self.range {
            ColorRange::Limited => (16, 76_309),
            ColorRange::Full => (0, 65_536),
        };
        YuvMatrix {
            y_offset,
            y_scale,
            rv,
            gu,
            gv,
            bu,
        }
    }
}

/// A YUV to RGB conversion in 16.16 fixed point, used by both renderers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YuvMatrix {
    pub y_offset: i32,
    pub y_scale: i32,
    pub rv: i32,
    pub gu: i32,
    pub gv: i32,
    pub bu: i32,
}

impl YuvMatrix {
    /// Opaque `0xAARRGGBB` of one sample.
    #[inline]
    pub fn pixel(&self, y: u8, u: u8, v: u8) -> u32 {
        let luma = self.y_scale * (i32::from(y) - self.y_offset) + 32768;
        let (u, v) = (i32::from(u) - 128, i32::from(v) - 128);
        let clamp = |x: i32| (x >> 16).clamp(0, 255) as u32;
        let r = clamp(luma + self.rv * v);
        let g = clamp(luma - self.gu * u - self.gv * v);
        let b = clamp(luma + self.bu * u);
        0xff00_0000 | (r << 16) | (g << 8) | b
    }
}

/// How far the picture must be turned clockwise to stand upright.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VideoRotation {
    #[default]
    None,
    Cw90,
    Cw180,
    Cw270,
}

/// One plane of pixel data: the decoder's own buffer, shared, never copied by
/// Mara on the way in.
#[derive(Clone)]
pub struct VideoPlane {
    data: Arc<dyn AsRef<[u8]> + Send + Sync>,
    stride: usize,
}

impl VideoPlane {
    /// `stride` is the distance in bytes from one row to the next. Anything
    /// that lends out bytes works: a `Vec<u8>`, or a type that returns the
    /// buffer to the decoder when dropped.
    pub fn new(data: impl AsRef<[u8]> + Send + Sync + 'static, stride: usize) -> Self {
        Self {
            data: Arc::new(data),
            stride,
        }
    }

    /// The same buffer handed to several frames or a buffer the app pools.
    pub fn shared(data: Arc<dyn AsRef<[u8]> + Send + Sync>, stride: usize) -> Self {
        Self { data, stride }
    }

    pub fn bytes(&self) -> &[u8] {
        (*self.data).as_ref()
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    /// Whether `rows` rows of `row_bytes` bytes lie inside the buffer.
    fn holds(&self, row_bytes: usize, rows: usize) -> bool {
        rows == 0
            || (self.stride >= row_bytes
                && self
                    .stride
                    .checked_mul(rows - 1)
                    .and_then(|n| n.checked_add(row_bytes))
                    .is_some_and(|need| self.bytes().len() >= need))
    }
}

impl fmt::Debug for VideoPlane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VideoPlane")
            .field("len", &self.bytes().len())
            .field("stride", &self.stride)
            .finish()
    }
}

/// The pixel layout of a shared texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SharedFormat {
    /// One luma plane and one interleaved half size chroma plane.
    Nv12,
    Bgra8,
}

/// How a shared texture is handed between the decoder and the renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SharedSync {
    /// The producer finished all writes before pushing the frame.
    #[default]
    None,
    /// `IDXGIKeyedMutex`: Mara acquires `acquire`, draws, and releases
    /// `release`. A wait longer than `timeout_ms` leaves the picture out and
    /// is reported.
    ///
    /// A picture is drawn again whenever something over it changes, so give
    /// the same key for both unless every frame is drawn exactly once. The
    /// frame's `keep_alive` says when the texture may be written again.
    KeyedMutex {
        acquire: u64,
        release: u64,
        timeout_ms: u32,
    },
    /// An `ID3D11Fence` as a shared NT handle: the GPU waits for `wait` before
    /// sampling and signals `signal` once the draw is queued. Signalling needs
    /// a handle with write access, such as one made with `GENERIC_ALL`.
    Fence {
        handle: isize,
        wait: u64,
        signal: Option<u64>,
    },
}

/// One plane of a Linux dma-buf.
#[cfg(unix)]
#[derive(Clone, Debug)]
pub struct DmaBufPlane {
    pub fd: Arc<std::os::fd::OwnedFd>,
    pub offset: u64,
    pub stride: u64,
}

/// A picture the GPU already holds. Only the GPU tier can draw it; the CPU
/// tier leaves the element's background visible.
#[derive(Clone)]
pub enum SharedHandle {
    /// An NT handle from `IDXGIResource1::CreateSharedHandle` of a texture
    /// made by the same adapter. The handle stays the app's to close.
    D3d11 { handle: isize },
    /// Linear or tiled dma-buf planes (one for BGRA, two for NV12).
    #[cfg(unix)]
    DmaBuf {
        planes: Vec<DmaBufPlane>,
        modifier: u64,
    },
}

impl fmt::Debug for SharedHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::D3d11 { handle } => f.debug_struct("D3d11").field("handle", handle).finish(),
            #[cfg(unix)]
            Self::DmaBuf { planes, modifier } => f
                .debug_struct("DmaBuf")
                .field("planes", &planes.len())
                .field("modifier", modifier)
                .finish(),
        }
    }
}

/// A shared texture and how to use it.
#[derive(Clone)]
pub struct SharedTexture {
    pub handle: SharedHandle,
    /// Identifies the texture for caching. Give a new texture a new number,
    /// even if the system reuses a handle value.
    pub texture_id: u64,
    pub format: SharedFormat,
    pub sync: SharedSync,
    /// Dropped when Mara no longer needs the frame, so a decoder can learn
    /// that the texture is free again.
    pub keep_alive: Option<Arc<dyn Any + Send + Sync>>,
}

impl fmt::Debug for SharedTexture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedTexture")
            .field("handle", &self.handle)
            .field("texture_id", &self.texture_id)
            .field("format", &self.format)
            .field("sync", &self.sync)
            .finish_non_exhaustive()
    }
}

/// Where a frame's pixels are.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum VideoPixels {
    /// Full size luma, then half size chroma with U and V alternating.
    Nv12 { y: VideoPlane, uv: VideoPlane },
    /// Full size luma, then half size U and V.
    I420 {
        y: VideoPlane,
        u: VideoPlane,
        v: VideoPlane,
    },
    /// `B, G, R, A` bytes per pixel. Video is opaque: alpha is ignored.
    Bgra { data: VideoPlane },
    /// A texture on the GPU.
    Shared(SharedTexture),
}

/// Why a frame was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoError {
    /// Zero, or more than [`MAX_VIDEO_SIDE`].
    Size { width: u32, height: u32 },
    /// A plane is shorter than its size and stride need.
    Plane { plane: usize },
}

impl fmt::Display for VideoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Size { width, height } => {
                write!(f, "video size {width}x{height} is not supported")
            }
            Self::Plane { plane } => write!(f, "plane {plane} is too short for the frame"),
        }
    }
}

impl std::error::Error for VideoError {}

/// One decoded picture, immutable once made.
///
/// ```
/// use mara_scene::{VideoFrame, VideoPlane};
/// let (w, h) = (64, 36);
/// let frame = VideoFrame::nv12(
///     w,
///     h,
///     VideoPlane::new(vec![16; 64 * 36], 64),
///     VideoPlane::new(vec![128; 64 * 18], 64),
/// )
/// .expect("planes fit");
/// assert_eq!(frame.display_size(), (64, 36));
/// ```
#[derive(Clone, Debug)]
pub struct VideoFrame {
    size: (u32, u32),
    pixels: VideoPixels,
    color: VideoColor,
    rotation: VideoRotation,
    timestamp: Option<Duration>,
}

/// Size of a 4:2:0 chroma plane in samples.
pub const fn chroma_size(width: u32, height: u32) -> (u32, u32) {
    (width.div_ceil(2), height.div_ceil(2))
}

impl VideoFrame {
    fn checked(width: u32, height: u32, pixels: VideoPixels) -> Result<Self, VideoError> {
        if width == 0 || height == 0 || width > MAX_VIDEO_SIDE || height > MAX_VIDEO_SIDE {
            return Err(VideoError::Size { width, height });
        }
        let frame = Self {
            size: (width, height),
            pixels,
            color: VideoColor::default(),
            rotation: VideoRotation::default(),
            timestamp: None,
        };
        frame.check_planes()?;
        Ok(frame)
    }

    /// Luma and interleaved chroma.
    pub fn nv12(
        width: u32,
        height: u32,
        y: VideoPlane,
        uv: VideoPlane,
    ) -> Result<Self, VideoError> {
        Self::checked(width, height, VideoPixels::Nv12 { y, uv })
    }

    /// Luma and two chroma planes.
    pub fn i420(
        width: u32,
        height: u32,
        y: VideoPlane,
        u: VideoPlane,
        v: VideoPlane,
    ) -> Result<Self, VideoError> {
        Self::checked(width, height, VideoPixels::I420 { y, u, v })
    }

    /// Four bytes per pixel.
    pub fn bgra(width: u32, height: u32, data: VideoPlane) -> Result<Self, VideoError> {
        Self::checked(width, height, VideoPixels::Bgra { data })
    }

    /// A texture already on the GPU.
    pub fn shared(width: u32, height: u32, texture: SharedTexture) -> Result<Self, VideoError> {
        Self::checked(width, height, VideoPixels::Shared(texture))
    }

    pub fn with_color(mut self, color: VideoColor) -> Self {
        self.color = color;
        self
    }

    pub fn with_rotation(mut self, rotation: VideoRotation) -> Self {
        self.rotation = rotation;
        self
    }

    /// When the picture is meant to be shown, from the start of its stream.
    /// Older pictures than the newest one pushed count as late.
    pub fn with_timestamp(mut self, timestamp: Duration) -> Self {
        self.timestamp = Some(timestamp);
        self
    }

    /// Width and height of the coded picture, before rotation.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Width and height as shown.
    pub fn display_size(&self) -> (u32, u32) {
        let (w, h) = self.size;
        match self.rotation {
            VideoRotation::None | VideoRotation::Cw180 => (w, h),
            VideoRotation::Cw90 | VideoRotation::Cw270 => (h, w),
        }
    }

    pub fn pixels(&self) -> &VideoPixels {
        &self.pixels
    }

    pub fn color(&self) -> VideoColor {
        self.color
    }

    pub fn rotation(&self) -> VideoRotation {
        self.rotation
    }

    pub fn timestamp(&self) -> Option<Duration> {
        self.timestamp
    }

    /// Whether every plane still holds the whole picture. Renderers check
    /// this once per draw and may then index without further tests.
    pub fn check_planes(&self) -> Result<(), VideoError> {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let check = |plane: &VideoPlane, row: usize, rows: usize, index: usize| {
            if plane.holds(row, rows) {
                Ok(())
            } else {
                Err(VideoError::Plane { plane: index })
            }
        };
        match &self.pixels {
            VideoPixels::Nv12 { y, uv } => {
                check(y, w, h, 0)?;
                check(uv, cw * 2, ch, 1)
            }
            VideoPixels::I420 { y, u, v } => {
                check(y, w, h, 0)?;
                check(u, cw, ch, 1)?;
                check(v, cw, ch, 2)
            }
            VideoPixels::Bgra { data } => check(data, w * 4, h, 0),
            VideoPixels::Shared(_) => Ok(()),
        }
    }
}

/// Stable identity of the source a frame came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct VideoId(pub u64);

/// Draws a video picture into a shape.
#[derive(Clone, Debug)]
pub struct VideoOp {
    pub id: VideoId,
    /// Changes with every new picture from `id`; equal numbers mean equal
    /// pixels.
    pub revision: u64,
    pub frame: Arc<VideoFrame>,
    pub dest: Shape,
    /// The part of the upright picture to show, in its pixels; all of it when
    /// absent.
    pub src: Option<Rect>,
    /// Flip left and right, as for the user's own camera.
    pub mirror: bool,
    pub opacity: f32,
    pub transform: Affine,
}

impl VideoOp {
    pub fn new(id: VideoId, revision: u64, frame: Arc<VideoFrame>, dest: impl Into<Shape>) -> Self {
        Self {
            id,
            revision,
            frame,
            dest: dest.into(),
            src: None,
            mirror: false,
            opacity: 1.0,
            transform: Affine::IDENTITY,
        }
    }

    /// The shown part of the upright picture, inside the picture.
    pub fn source_rect(&self) -> Option<Rect> {
        let (w, h) = self.frame.display_size();
        let whole = Rect::new(0.0, 0.0, w as f32, h as f32);
        match self.src {
            Some(src) => src.intersect(whole),
            None => Some(whole),
        }
    }

    /// Maps a point in `dest`'s space to the coded picture, where pixel
    /// centers are at half integers. Rotation and mirroring are included, so
    /// renderers need no branches for them.
    pub fn frame_from_local(&self) -> Option<Affine> {
        let src = self.source_rect()?;
        let r = self.dest.rect;
        if src.is_empty() || r.is_empty() {
            return None;
        }
        let (w, h) = (self.frame.size.0 as f32, self.frame.size.1 as f32);
        let (sx, sy) = (src.width / r.width, src.height / r.height);
        // Local to upright picture pixels.
        let upright = if self.mirror {
            Affine::new(-sx, 0.0, 0.0, sy, src.right() + r.x * sx, src.y - r.y * sy)
        } else {
            Affine::new(sx, 0.0, 0.0, sy, src.x - r.x * sx, src.y - r.y * sy)
        };
        // Upright picture to coded picture.
        let coded = match self.frame.rotation {
            VideoRotation::None => Affine::IDENTITY,
            VideoRotation::Cw90 => Affine::new(0.0, -1.0, 1.0, 0.0, 0.0, h),
            VideoRotation::Cw180 => Affine::new(-1.0, 0.0, 0.0, -1.0, w, h),
            VideoRotation::Cw270 => Affine::new(0.0, 1.0, -1.0, 0.0, w, 0.0),
        };
        Some(coded * upright)
    }

    /// The shown part of the coded picture: samples never reach outside it.
    pub fn coded_crop(&self) -> Option<Rect> {
        // `dest` shows exactly the source rect, so mapping it gives the crop.
        Some(self.frame_from_local()?.transform_rect(self.dest.rect))
    }

    /// The first and last texel along one axis that samples of the coded span
    /// `lo..hi` may read, in a plane `len` texels long that is `scale` texels
    /// per coded pixel. Both tiers clamp with this, so that a cropped picture
    /// never bleeds in what lies outside it.
    pub fn texel_range(lo: f32, hi: f32, scale: f32, len: u32) -> (i32, i32) {
        let last = len.max(1) as i32 - 1;
        let first = ((lo * scale).floor().max(0.0) as i32).min(last);
        let end = ((hi * scale).ceil() as i32).min(last + 1) - 1;
        (first, end.max(first))
    }

    /// How many samples per axis one device pixel needs, so that a picture
    /// shown much smaller than it is does not shimmer. One bilinear tap spans
    /// two texels, so a tap for every two texels of the pixel's footprint reads
    /// them all, and at exactly half or a quarter size is a plain average.
    pub fn taps(map: Affine) -> u32 {
        let [a, b, c, d, _, _] = map.0;
        let footprint = a.hypot(b).max(c.hypot(d));
        if !footprint.is_finite() {
            return 1;
        }
        (((footprint - 0.02) / 2.0).ceil() as u32).clamp(1, 4)
    }
}

/// Lazy memory representation of a shared picture. Store this in the
/// texture's `keep_alive`. The loader also owns the producer's texture lease.
#[cfg(all(windows, feature = "video-readback"))]
pub struct SharedVideoReadback {
    load: Box<dyn Fn() -> Option<VideoFrame> + Send + Sync>,
    pixels: std::sync::OnceLock<VideoFrame>,
}

#[cfg(all(windows, feature = "video-readback"))]
impl SharedVideoReadback {
    pub fn new(load: impl Fn() -> Option<VideoFrame> + Send + Sync + 'static) -> Self {
        Self {
            load: Box::new(load),
            pixels: std::sync::OnceLock::new(),
        }
    }

    fn frame(&self) -> Option<&VideoFrame> {
        if let Some(frame) = self.pixels.get() {
            return Some(frame);
        }
        let frame = (self.load)()?;
        if matches!(frame.pixels(), VideoPixels::Shared(_)) {
            return None;
        }
        let _ = self.pixels.set(frame);
        self.pixels.get()
    }
}

#[cfg(windows)]
impl VideoFrame {
    /// Whether CPU drawing is possible without testing the producer. This
    /// does not read GPU memory or call into the producer.
    pub fn has_cpu_pixels(&self) -> bool {
        if let VideoPixels::Shared(_texture) = self.pixels() {
            #[cfg(feature = "video-readback")]
            return Self::readback(_texture).is_some();
            #[cfg(not(feature = "video-readback"))]
            return false;
        }
        true
    }

    /// A frame in CPU memory. Shared pictures that provide a readback also
    /// use this path in popups and when a GPU cannot import their texture.
    pub fn cpu_frame(&self) -> Option<&Self> {
        if let VideoPixels::Shared(_texture) = self.pixels() {
            #[cfg(feature = "video-readback")]
            return Self::readback(_texture)?.frame();
            #[cfg(not(feature = "video-readback"))]
            return None;
        }
        Some(self)
    }

    #[cfg(feature = "video-readback")]
    fn readback(texture: &SharedTexture) -> Option<&SharedVideoReadback> {
        texture
            .keep_alive
            .as_ref()?
            .downcast_ref::<SharedVideoReadback>()
    }
}

#[cfg(all(windows, feature = "video-readback"))]
impl fmt::Debug for SharedVideoReadback {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("SharedVideoReadback")
            .field("cached", &self.pixels.get().is_some())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "video_tests.rs"]
mod tests;
