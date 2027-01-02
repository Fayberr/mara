//! Internal backend contract between the player state machine and decoders.
//!
//! # Contract
//! - Backends pace video frames and emit each frame when it is due (for
//!   example `appsink sync=true` on Linux or Source Reader with an audio clock on
//!   Windows). The core does not buffer or delay early frames.
//! - Timeline-changing commands (`open`, `stop`, `seek`) carry the player's
//!   monotonic `generation: u64`. Every [`BackendEvent`] echoes the generation
//!   it belongs to, and the core drops events from older generations.
//! - Events are delivered from any thread through [`EventSender`], which wraps
//!   a `mara_reactive::channel` sender and keeps at most one waiting frame in
//!   [`FrameSlot`].
//! - [`PlaybackBackend::close`] must not block the UI thread. It signals the
//!   worker thread to abort and release its own resources.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mara_reactive::Sender;
use mara_scene::{VideoFrame, VideoSource};

use crate::types::{MediaInput, PlaybackError};

/// Monotonic time source for playback extrapolation and tests.
pub(crate) trait ClockSource: fmt::Debug {
    fn now(&self) -> Duration;
}

/// Production clock backed by [`Instant`].
#[derive(Debug)]
pub(crate) struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl ClockSource for SystemClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }
}

/// Media properties discovered when a backend opens an input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BackendMeta {
    pub(crate) duration: Option<Duration>,
    pub(crate) video_size: Option<(u32, u32)>,
    pub(crate) has_audio: bool,
}

/// A seek request tagged with the player's monotonic seek generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SeekRequest {
    pub(crate) generation: u64,
    pub(crate) target: Duration,
}

/// Single-frame hand-off slot so a busy UI thread holds at most one waiting
/// video frame (newest wins) instead of queueing every frame in the channel.
#[derive(Debug, Default)]
pub(crate) struct FrameSlot {
    state: Mutex<FrameSlotState>,
}

#[derive(Debug, Default)]
struct FrameSlotState {
    pending: Option<(u64, Duration, VideoFrame)>,
    notified: bool,
}

impl FrameSlot {
    pub(crate) fn put(&self, generation: u64, pts: Duration, frame: VideoFrame) -> bool {
        let (old, should_notify) = {
            let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let old = s.pending.replace((generation, pts, frame));
            let notify = !s.notified;
            s.notified = true;
            (old, notify)
        };
        drop(old);
        should_notify
    }

    pub(crate) fn take(&self) -> Option<(u64, Duration, VideoFrame)> {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.notified = false;
        s.pending.take()
    }

    pub(crate) fn clear(&self) {
        let old = {
            let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            s.notified = false;
            s.pending.take()
        };
        drop(old);
    }
}

/// Message delivered into the player's UI task.
#[derive(Clone, Debug)]
pub(crate) enum UiMsg {
    #[cfg_attr(
        all(not(test), not(any(target_os = "linux", windows))),
        allow(dead_code)
    )]
    Event(BackendEvent),
    FrameReady,
}

/// `Send` handle used by a backend worker thread to deliver events to the UI
/// thread. Frames are coalesced in [`FrameSlot`] (at most one waiting). Drops
/// events without waking once the player closes or replaces the active session.
#[derive(Clone, Debug)]
pub(crate) struct EventSender {
    tx: Sender<UiMsg>,
    frame_slot: Arc<FrameSlot>,
}

impl EventSender {
    pub(crate) fn new(tx: Sender<UiMsg>, frame_slot: Arc<FrameSlot>) -> Self {
        Self { tx, frame_slot }
    }

    /// Sends an event to the player. Returns `false` if the session is closed.
    #[cfg_attr(
        all(not(test), not(any(target_os = "linux", windows))),
        allow(dead_code)
    )]
    pub(crate) fn send(&self, event: BackendEvent) -> bool {
        if self.tx.is_closed() {
            return false;
        }
        if let BackendEvent::Frame {
            generation,
            pts,
            frame,
        } = event
        {
            if self.frame_slot.put(generation, pts, frame) {
                return self.tx.send(UiMsg::FrameReady).is_ok();
            }
            return true;
        }
        self.tx.send(UiMsg::Event(event)).is_ok()
    }
}

/// Asynchronous event emitted by a backend, always tagged with its generation.
#[derive(Clone, Debug)]
#[cfg_attr(
    all(not(test), not(any(target_os = "linux", windows))),
    allow(dead_code)
)]
pub(crate) enum BackendEvent {
    Ready {
        generation: u64,
        meta: BackendMeta,
    },
    VideoSize {
        generation: u64,
        size: (u32, u32),
    },
    /// What [`Ready`](Self::Ready) could not know yet, as with a live source.
    #[cfg_attr(windows, allow(dead_code))]
    Streams {
        generation: u64,
        duration: Option<Duration>,
        has_audio: bool,
    },
    Frame {
        generation: u64,
        pts: Duration,
        frame: VideoFrame,
    },
    Clock {
        generation: u64,
        position: Duration,
    },
    SeekComplete {
        generation: u64,
        position: Duration,
    },
    Buffering {
        generation: u64,
        active: bool,
    },
    AudioUnavailable {
        generation: u64,
        detail: String,
    },
    Warning {
        generation: u64,
        error: PlaybackError,
    },
    EndOfStream {
        generation: u64,
    },
    Error {
        generation: u64,
        error: PlaybackError,
    },
}

impl BackendEvent {
    pub(crate) fn generation(&self) -> u64 {
        match self {
            Self::Ready { generation, .. }
            | Self::VideoSize { generation, .. }
            | Self::Streams { generation, .. }
            | Self::Frame { generation, .. }
            | Self::Clock { generation, .. }
            | Self::SeekComplete { generation, .. }
            | Self::Buffering { generation, .. }
            | Self::AudioUnavailable { generation, .. }
            | Self::Warning { generation, .. }
            | Self::EndOfStream { generation }
            | Self::Error { generation, .. } => *generation,
        }
    }
}

/// Internal interface implemented by platform decoders and the test backend.
pub(crate) trait PlaybackBackend: fmt::Debug {
    fn open(
        &mut self,
        input: &MediaInput,
        generation: u64,
        source: VideoSource,
        events: EventSender,
    ) -> Result<(), PlaybackError>;
    fn play(&mut self) -> Result<(), PlaybackError>;
    fn pause(&mut self) -> Result<(), PlaybackError>;
    fn stop(&mut self, generation: u64);
    fn seek(&mut self, request: SeekRequest) -> Result<(), PlaybackError>;
    fn set_volume(&mut self, volume: f32);
    fn set_muted(&mut self, muted: bool);
    fn set_speed(&mut self, speed: f32);
    #[cfg(windows)]
    fn windows_stats(&self) -> Option<crate::WindowsVideoStats> {
        None
    }
    /// Signals teardown without blocking the UI thread.
    fn close(&mut self);
}

/// Creates the platform backend for the current target without loading any
/// system library or spawning a thread.
#[cfg(target_os = "linux")]
pub(crate) fn create_platform_backend(
    strict_licenses: bool,
) -> Result<Box<dyn PlaybackBackend>, PlaybackError> {
    Ok(Box::new(crate::gst::GstBackend::new(strict_licenses)))
}

#[cfg(windows)]
pub(crate) fn create_platform_backend(
    strict_licenses: bool,
) -> Result<Box<dyn PlaybackBackend>, PlaybackError> {
    if strict_licenses {
        return Err(PlaybackError::Unsupported {
            reason: "Media Foundation does not report installed decoder licenses".to_owned(),
        });
    }
    Ok(Box::new(crate::mf::MfBackend::new()))
}

#[cfg(not(any(target_os = "linux", windows)))]
pub(crate) fn create_platform_backend(
    _strict_licenses: bool,
) -> Result<Box<dyn PlaybackBackend>, PlaybackError> {
    Err(PlaybackError::unsupported(
        "no platform video backend is available for this target",
    ))
}
