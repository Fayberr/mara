//! Optional video playback core and reactive player state for Mara.
//!
//! This crate manages playback state, clock extrapolation, seek generations,
//! late-frame dropping, and non-blocking teardown behind an internal backend
//! trait. Decoded frames flow through [`mara_scene::VideoSource`], keeping
//! `mara-ui` and the renderers independent of codecs.
//!
//! No platform playback backend is registered on non-Linux targets yet, so
//! [`VideoPlayer::open`] returns [`PlaybackError::Unsupported`] there. On Linux
//! the GStreamer 1.x backend is loaded at run time via `dlopen` when opening
//! media.

mod backend;
#[cfg(target_os = "linux")]
mod gst;
mod player;
mod types;

pub use player::VideoPlayer;
pub use types::{MediaInput, PlaybackError, PlaybackState};
