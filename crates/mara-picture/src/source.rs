//! Sources accepted by [`picture`](crate::picture) and
//! [`animated_picture`](crate::animated_picture).

use mara_media::ImageKey;
use mara_reactive::{Memo, Signal};
use mara_scene::Image;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where a picture's pixels come from.
#[derive(Clone, Debug, PartialEq)]
pub enum PictureSource {
    /// A path on disk; format is detected from content when decoded.
    Path(PathBuf),
    /// Encoded PNG, JPEG, WebP, or GIF bytes.
    Bytes(Arc<[u8]>),
    /// Already decoded premultiplied BGRA8 image handle.
    Image(Image),
}

impl PictureSource {
    /// Builds a cache key for this source and optional target size.
    pub(crate) fn cache_key(&self, target: Option<(u32, u32)>) -> Option<ImageKey> {
        match self {
            Self::Path(path) => Some(ImageKey::path(path.clone(), target)),
            Self::Bytes(bytes) => Some(ImageKey::hash(content_hash(bytes), target)),
            Self::Image(_) => None,
        }
    }
}

impl From<PathBuf> for PictureSource {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

impl From<&Path> for PictureSource {
    fn from(path: &Path) -> Self {
        Self::Path(path.to_path_buf())
    }
}

impl From<&str> for PictureSource {
    fn from(path: &str) -> Self {
        Self::Path(PathBuf::from(path))
    }
}

impl From<String> for PictureSource {
    fn from(path: String) -> Self {
        Self::Path(PathBuf::from(path))
    }
}

impl From<Vec<u8>> for PictureSource {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes.into())
    }
}

impl From<Arc<[u8]>> for PictureSource {
    fn from(bytes: Arc<[u8]>) -> Self {
        Self::Bytes(bytes)
    }
}

impl From<&'static [u8]> for PictureSource {
    fn from(bytes: &'static [u8]) -> Self {
        Self::Bytes(Arc::from(bytes))
    }
}

impl From<Image> for PictureSource {
    fn from(image: Image) -> Self {
        Self::Image(image)
    }
}

/// Anything that converts into a static or reactive [`PictureSource`].
///
/// Implemented for file paths, encoded bytes, ready [`Image`] handles, and
/// [`Signal`]/[`Memo`] values wrapping any of them. For closures, use
/// [`picture_rx`](crate::picture_rx) or
/// [`animated_picture_rx`](crate::animated_picture_rx).
pub trait IntoPictureSource {
    fn into_source_fn(self) -> Box<dyn Fn() -> PictureSource>;
}

macro_rules! impl_static_source {
    ($($ty:ty),* $(,)?) => {
        $(
            impl IntoPictureSource for $ty {
                fn into_source_fn(self) -> Box<dyn Fn() -> PictureSource> {
                    let source = PictureSource::from(self);
                    Box::new(move || source.clone())
                }
            }
        )*
    };
}

impl_static_source!(
    PictureSource,
    PathBuf,
    &Path,
    &str,
    String,
    Vec<u8>,
    Arc<[u8]>,
    &'static [u8],
    Image,
);

impl<T> IntoPictureSource for Signal<T>
where
    T: Into<PictureSource> + Clone + 'static,
{
    fn into_source_fn(self) -> Box<dyn Fn() -> PictureSource> {
        Box::new(move || self.get().into())
    }
}

impl<T> IntoPictureSource for Memo<T>
where
    T: Into<PictureSource> + Clone + 'static,
{
    fn into_source_fn(self) -> Box<dyn Fn() -> PictureSource> {
        Box::new(move || self.get().into())
    }
}

pub(crate) fn content_hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    hash ^ (bytes.len() as u64).rotate_left(32)
}
