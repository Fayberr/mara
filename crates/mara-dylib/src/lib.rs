//! Mara's crates as one shared library, so that rebuilding an app links only the app.
//!
//! Nothing uses this crate directly: enable the `dynamic` feature of `mara` for development.
//! Optional parts that are not listed here are linked into the app as usual.

// A crate is only part of the library if something names it.
pub use mara_cpu;
#[cfg(feature = "media")]
pub use mara_picture;
pub use mara_platform;
pub use mara_reactive;
pub use mara_scene;
pub use mara_text;
pub use mara_types;
pub use mara_ui;
pub use mara_widgets;
