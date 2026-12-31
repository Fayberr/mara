//! UI picture, animated picture, and simple SVG icon elements built on `mara-media`.

mod animated;
mod context;
mod emoji;
mod fit;
mod loading;
mod picture;
mod residency;
mod sizes;
mod source;
mod svg_icon;
mod target;
mod viewer;

pub use animated::{AnimatedPicture, animated_picture, animated_picture_rx};
pub use context::{MediaContext, provide_image_cache, provide_media_context, use_media_context};
pub use emoji::{
    EmojiStats, EmojiStore, emoji, emoji_from, inline_emoji, inline_emoji_from,
    provide_emoji_store, sticker, use_emoji_store,
};
pub use fit::{ObjectFit, ObjectPosition, compute_placement};
pub use mara_media::{DEFAULT_CACHE_BYTES, DecodeLimits, ImageCache, ImageFormat, MediaError};
pub use picture::{DEFAULT_FADE_IN, Picture, picture, picture_rx};
pub use source::{IntoPictureSource, PictureSource};
pub use svg_icon::{
    Icon, SvgClip, SvgGroup, SvgIcon, SvgIconError, SvgPaint, SvgShape, icon, svg_icon,
};
pub use viewer::{ImageViewer, image_viewer};

/// Common imports for apps using `mara-picture`.
pub mod prelude {
    pub use crate::{
        AnimatedPicture, EmojiStore, Icon, ImageViewer, MediaContext, ObjectFit, ObjectPosition,
        Picture, PictureSource, SvgIcon, animated_picture, animated_picture_rx, emoji, icon,
        image_viewer, inline_emoji, picture, picture_rx, provide_emoji_store, provide_image_cache,
        provide_media_context, sticker, svg_icon, use_emoji_store, use_media_context,
    };
}
