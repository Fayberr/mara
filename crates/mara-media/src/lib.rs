//! Image decoding, animated images, lazy async loader, and bounded LRU cache for Mara.

mod animation;
mod cache;
mod decode;
mod error;
mod exif;
mod format;
mod loader;
mod pixel;
mod probe;

pub use animation::{Animation, DEFAULT_MAX_ANIM_CACHE_FRAMES, FrameQuery, LoopCount};
pub use cache::{DEFAULT_CACHE_BYTES, ImageCache, ImageKey, ImageKeySource};
pub use decode::{DecodeOptions, DecodedImage, decode_bytes, decode_file};
pub use error::{DecodeLimits, MediaError};
pub use exif::Orientation;
pub use format::ImageFormat;
pub use loader::{DEFAULT_IDLE_TIMEOUT, ImageLoader, LoadHandle, MAX_LOADER_THREADS};
pub use pixel::{downscale_area_premul_bgra8, fit_within, premul_u8};
pub use probe::probe_size;
