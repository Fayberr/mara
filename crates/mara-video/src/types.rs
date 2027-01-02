//! Public value types for video playback.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Where a player reads its media stream from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaInput {
    /// Local filesystem path.
    Path(PathBuf),
    /// Media URL supported by the platform backend.
    Url(String),
    /// In-memory encoded bytes.
    Bytes(Arc<[u8]>),
}

impl MediaInput {
    /// Opens media from a local file path.
    pub fn path(path: impl Into<PathBuf>) -> Self {
        Self::Path(path.into())
    }

    /// Opens media from a URL string.
    pub fn url(url: impl Into<String>) -> Self {
        Self::Url(url.into())
    }

    /// Opens media from encoded bytes in memory.
    pub fn bytes(bytes: impl Into<Arc<[u8]>>) -> Self {
        Self::Bytes(bytes.into())
    }
}

impl From<PathBuf> for MediaInput {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

impl From<&Path> for MediaInput {
    fn from(path: &Path) -> Self {
        Self::Path(path.to_path_buf())
    }
}

/// Lifecycle state of a [`VideoPlayer`](crate::VideoPlayer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlaybackState {
    /// No media is open.
    #[default]
    Idle,
    /// Opening and probing media metadata.
    Loading,
    /// Media is ready to play and paused at the current position.
    Ready,
    /// Media is actively playing.
    Playing,
    /// Media playback is paused.
    Paused,
    /// Playback stalled while waiting for more data.
    Buffering,
    /// Playback reached the end with looping disabled.
    Ended,
    /// A fatal playback error occurred.
    Error,
}

/// Error reported by a [`VideoPlayer`](crate::VideoPlayer).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlaybackError {
    /// No playback backend is available for this platform or input kind.
    Unsupported { reason: String },
    /// A required system library or codec pack is missing.
    Unavailable { library: String, detail: String },
    /// The media input could not be opened or parsed.
    OpenFailed { detail: String },
    /// Decoding failed during playback.
    DecodeFailed { detail: String },
    /// The container or codec is not supported by installed decoders.
    UnsupportedFormat { detail: String },
    /// Audio output failed to initialize. Playback continues silently.
    AudioUnavailable { detail: String },
    /// A seek target was outside the valid media range.
    InvalidSeek { target: Duration },
    /// The player has already been closed.
    Closed,
}

#[cfg(not(any(target_os = "linux", windows)))]
impl PlaybackError {
    pub(crate) fn unsupported(reason: impl Into<String>) -> Self {
        Self::Unsupported {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for PlaybackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { reason } => write!(f, "video playback is not supported: {reason}"),
            Self::Unavailable { library, detail } => {
                write!(
                    f,
                    "video playback library '{library}' is unavailable: {detail}"
                )
            }
            Self::OpenFailed { detail } => write!(f, "failed to open video: {detail}"),
            Self::DecodeFailed { detail } => write!(f, "video decode error: {detail}"),
            Self::UnsupportedFormat { detail } => write!(f, "unsupported video format: {detail}"),
            Self::AudioUnavailable { detail } => write!(f, "audio output unavailable: {detail}"),
            Self::InvalidSeek { target } => write!(f, "invalid seek target: {target:?}"),
            Self::Closed => f.write_str("video player is closed"),
        }
    }
}

impl std::error::Error for PlaybackError {}
