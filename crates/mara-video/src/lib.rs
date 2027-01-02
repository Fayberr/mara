//! Optional video playback core and reactive player state for Mara.
//!
//! This crate manages playback state, clock extrapolation, seek generations,
//! late-frame dropping, and non-blocking teardown behind an internal backend
//! trait. Decoded frames flow through [`mara_scene::VideoSource`], keeping
//! `mara-ui` and the renderers independent of codecs.
//!
//! Linux uses GStreamer and Windows uses Media Foundation with WASAPI. Both
//! load their media libraries on a worker when the first input opens.
//!
mod backend;
#[cfg(target_os = "linux")]
mod gst;
#[cfg(windows)]
mod mf;
mod player;
mod types;

#[cfg(windows)]
pub use mf::WindowsVideoStats;
pub use player::VideoPlayer;
pub use types::{MediaInput, PlaybackError, PlaybackState};
