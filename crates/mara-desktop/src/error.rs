//! Error types for desktop integration.

use std::fmt;
use std::io;

/// Result alias returned by `mara-desktop` operations.
pub type Result<T> = std::result::Result<T, DesktopError>;

/// Errors produced by OS desktop integration calls.
#[derive(Debug)]
pub enum DesktopError {
    /// The feature is not supported on this platform or session.
    Unsupported(&'static str),
    /// Filesystem, socket, or pipe failure.
    Io(io::Error),
    /// Wire protocol or serialization failure (for example D-Bus).
    Protocol(String),
    /// OS API returned an error.
    Os(String),
    /// Invalid input supplied by the caller (for example a bad shortcut string).
    InvalidInput(String),
    /// Another instance or conflicting registration already exists.
    AlreadyExists(String),
}

impl fmt::Display for DesktopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "unsupported: {what}"),
            Self::Io(err) => write!(f, "io error: {err}"),
            Self::Protocol(msg) => write!(f, "protocol error: {msg}"),
            Self::Os(msg) => write!(f, "os error: {msg}"),
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
            Self::AlreadyExists(msg) => write!(f, "already exists: {msg}"),
        }
    }
}

impl std::error::Error for DesktopError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for DesktopError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}
