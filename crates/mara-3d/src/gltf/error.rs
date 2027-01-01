//! Why a model could not be read.

use std::fmt;
use std::sync::Arc;

/// Why a model file was refused. Its text says what is wrong, in words for a log or a developer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ModelError {
    /// The file, or one it names, could not be read.
    File(Arc<str>),
    /// It is no glTF 2.0, or contradicts itself.
    Broken(Arc<str>),
    /// It is fine, but needs something Mara cannot show.
    Unsupported(Arc<str>),
    /// It asks for more memory than a model may take.
    TooLarge(Arc<str>),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(what) => write!(f, "the model could not be read: {what}"),
            Self::Broken(what) => write!(f, "the model is broken: {what}"),
            Self::Unsupported(what) => write!(f, "the model needs what Mara cannot show: {what}"),
            Self::TooLarge(what) => write!(f, "the model is too large: {what}"),
        }
    }
}

impl std::error::Error for ModelError {}

pub(super) type Result<T, E = ModelError> = std::result::Result<T, E>;

pub(super) fn broken(what: impl AsRef<str>) -> ModelError {
    ModelError::Broken(what.as_ref().into())
}

pub(super) fn unsupported(what: impl AsRef<str>) -> ModelError {
    ModelError::Unsupported(what.as_ref().into())
}

pub(super) fn too_large(what: impl AsRef<str>) -> ModelError {
    ModelError::TooLarge(what.as_ref().into())
}
