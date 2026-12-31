use std::fmt;
use std::io;

/// Errors returned by `mara-media` decoding and loading operations.
#[derive(Debug)]
pub enum MediaError {
    /// File or byte stream could not be read.
    Io(io::Error),
    /// Content did not match the signature of a supported image format.
    UnsupportedFormat,
    /// Image data was malformed, truncated, or rejected by its decoder.
    Decode {
        format: Option<crate::ImageFormat>,
        message: String,
    },
    /// Image dimensions, frame count, file size, or memory exceeded [`DecodeLimits`].
    LimitExceeded { message: String },
    /// An animated image contained no decodable frames.
    EmptyAnimation,
    /// A requested decode was cancelled before completion.
    Cancelled,
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "media I/O error: {err}"),
            Self::UnsupportedFormat => write!(f, "unsupported or unrecognized image format"),
            Self::Decode { format, message } => match format {
                Some(fmt) => write!(f, "{fmt} decode error: {message}"),
                None => write!(f, "image decode error: {message}"),
            },
            Self::LimitExceeded { message } => write!(f, "image limit exceeded: {message}"),
            Self::EmptyAnimation => write!(f, "animated image contains no frames"),
            Self::Cancelled => write!(f, "image decode cancelled"),
        }
    }
}

impl std::error::Error for MediaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for MediaError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// Resource limits enforced on untrusted image inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeLimits {
    /// Maximum allowed image width in pixels.
    pub max_width: u32,
    /// Maximum allowed image height in pixels.
    pub max_height: u32,
    /// Maximum allowed pixel count (`width * height`) for a single frame.
    pub max_pixels: u64,
    /// Maximum allowed decoded working memory in bytes.
    pub max_memory_bytes: u64,
    /// Maximum allowed frames in an animated image.
    pub max_frames: u32,
    /// Maximum allowed encoded input file size in bytes.
    pub max_file_bytes: u64,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self {
            max_width: 16_384,
            max_height: 16_384,
            // 64 MP single-frame cap (256 MB at 4 bytes/pixel).
            max_pixels: 64 * 1024 * 1024,
            max_memory_bytes: 256 * 1024 * 1024,
            max_frames: 1_000,
            max_file_bytes: 128 * 1024 * 1024,
        }
    }
}

impl DecodeLimits {
    /// Validates image dimensions against width, height, pixel, and memory limits.
    pub fn check_dimensions(&self, width: u32, height: u32) -> Result<(), MediaError> {
        if width == 0 || height == 0 {
            return Err(MediaError::Decode {
                format: None,
                message: format!("zero image dimension ({width}x{height})"),
            });
        }
        if width > self.max_width || height > self.max_height {
            return Err(MediaError::LimitExceeded {
                message: format!(
                    "dimensions {width}x{height} exceed limit {}x{}",
                    self.max_width, self.max_height
                ),
            });
        }
        let pixels = u64::from(width) * u64::from(height);
        if pixels > self.max_pixels {
            return Err(MediaError::LimitExceeded {
                message: format!("pixel count {pixels} exceeds limit {}", self.max_pixels),
            });
        }
        let bgra_bytes = pixels
            .checked_mul(4)
            .ok_or_else(|| MediaError::LimitExceeded {
                message: "image byte size overflow".into(),
            })?;
        if bgra_bytes > self.max_memory_bytes {
            return Err(MediaError::LimitExceeded {
                message: format!(
                    "decoded size {bgra_bytes} bytes exceeds limit {} bytes",
                    self.max_memory_bytes
                ),
            });
        }
        Ok(())
    }

    /// Validates an allocation request in bytes against `max_memory_bytes`.
    pub fn check_alloc(&self, bytes: u64, what: &str) -> Result<(), MediaError> {
        if bytes > self.max_memory_bytes {
            return Err(MediaError::LimitExceeded {
                message: format!(
                    "{what} ({bytes} bytes) exceeds limit {} bytes",
                    self.max_memory_bytes
                ),
            });
        }
        Ok(())
    }

    /// Validates an animation frame count against `max_frames`.
    pub fn check_frame_count(&self, frames: u32) -> Result<(), MediaError> {
        if frames > self.max_frames {
            return Err(MediaError::LimitExceeded {
                message: format!("frame count {frames} exceeds limit {}", self.max_frames),
            });
        }
        Ok(())
    }

    /// Returns the memory limit clamped to `usize::MAX` for decoder crates.
    pub fn memory_limit_usize(&self) -> usize {
        usize::try_from(self.max_memory_bytes).unwrap_or(usize::MAX)
    }
}
