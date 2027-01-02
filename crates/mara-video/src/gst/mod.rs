//! GStreamer 1.x backend, loaded at run time through `dlopen`.
//!
//! No library is opened until the first `open`, and loading and
//! `gst_init_check` happen on the worker thread. Closing the player signals
//! that thread and does not wait for it.
//!
//! - [`worker`]: commands, messages, seeks and state changes
//! - [`pipeline`]: `playbin`, its sinks and the input
//! - [`frames`]: pictures on their way from the sink to the player
//! - [`license`]: strict license mode
//! - [`ffi`]: the functions and structures of GStreamer that are used
//!
//! # Zero-copy DMA-BUF
//! Pictures are mapped in memory. Importing them on the GPU would need
//! `video/x-raw(memory:DMABuf)` caps in `appsink`, file descriptors, offsets,
//! strides and modifiers from `GstDmaBufMemory` and `GstVideoInfoDmaDrm` in a
//! `SharedHandle::DmaBuf`, and import of several planes with the producer's
//! synchronization in `mara-gpu`.

mod ffi;
mod frames;
mod license;
mod lost;
mod pipeline;
mod worker;

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use mara_scene::VideoSource;

use self::ffi::{GstApi, GstBus};
use crate::backend::{EventSender, PlaybackBackend, SeekRequest};
use crate::types::{MediaInput, PlaybackError};

/// Everything the worker needs to open an input.
struct Opening {
    input: MediaInput,
    generation: u64,
    source: VideoSource,
    events: EventSender,
    volume: f32,
    muted: bool,
    speed: f32,
    strict_licenses: bool,
}

enum Command {
    Open(Box<Opening>),
    Play,
    Pause,
    Stop(u64),
    Seek(SeekRequest),
    SetVolume(f32),
    SetMuted(bool),
    SetSpeed(f32),
    Close,
}

/// The queue of commands, and how to wake the worker for them.
#[derive(Default)]
struct Wake {
    queue: Mutex<Queue>,
    arrived: Condvar,
}

#[derive(Default)]
struct Queue {
    commands: VecDeque<Command>,
    /// Where the worker sleeps while it has a pipeline. It removes the bus
    /// before releasing it, so the bus is valid for whoever holds the lock.
    bus: Option<(&'static GstApi, BusPtr)>,
    closed: bool,
}

struct BusPtr(*mut GstBus);

// SAFETY: a bus may be used from every thread.
unsafe impl Send for BusPtr {}

impl Wake {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, command: Command) {
        let mut queue = self.queue();
        if queue.closed {
            return;
        }
        if matches!(command, Command::Close) {
            queue.closed = true;
            queue.commands.clear();
        }
        queue.commands.push_back(command);
        match &queue.bus {
            // SAFETY: the worker cannot release the bus while we hold the lock.
            // The message takes over the structure, and the bus the message.
            Some((api, bus)) => unsafe {
                let name = (api.gst_structure_new_empty)(c"mara".as_ptr());
                let message = (api.gst_message_new_application)(std::ptr::null_mut(), name);
                (api.gst_bus_post)(bus.0, message);
            },
            None => self.arrived.notify_one(),
        }
    }

    /// The next command. Waits for one only if `wait` is set.
    fn next(&self, wait: bool) -> Option<Command> {
        let mut queue = self.queue();
        while wait && queue.commands.is_empty() {
            queue = self
                .arrived
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
        queue.commands.pop_front()
    }

    fn set_bus(&self, bus: Option<(&'static GstApi, *mut GstBus)>) {
        self.queue().bus = bus.map(|(api, bus)| (api, BusPtr(bus)));
    }
}

pub(crate) struct GstBackend {
    strict_licenses: bool,
    wake: Arc<Wake>,
    started: bool,
    volume: f32,
    muted: bool,
    speed: f32,
}

impl fmt::Debug for GstBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GstBackend")
            .field("strict_licenses", &self.strict_licenses)
            .field("started", &self.started)
            .finish_non_exhaustive()
    }
}

impl GstBackend {
    /// Loads no library and starts no thread.
    pub(crate) fn new(strict_licenses: bool) -> Self {
        Self {
            strict_licenses,
            wake: Arc::default(),
            started: false,
            volume: 1.0,
            muted: false,
            speed: 1.0,
        }
    }
}

impl PlaybackBackend for GstBackend {
    fn open(
        &mut self,
        input: &MediaInput,
        generation: u64,
        source: VideoSource,
        events: EventSender,
    ) -> Result<(), PlaybackError> {
        if !self.started {
            let wake = self.wake.clone();
            thread::Builder::new()
                .name("mara-video-gst".to_owned())
                .spawn(move || worker::run(&wake))
                .map_err(|err| PlaybackError::OpenFailed {
                    detail: format!("cannot start the video thread: {err}"),
                })?;
            self.started = true;
        }
        self.wake.send(Command::Open(Box::new(Opening {
            input: input.clone(),
            generation,
            source,
            events,
            volume: self.volume,
            muted: self.muted,
            speed: self.speed,
            strict_licenses: self.strict_licenses,
        })));
        Ok(())
    }

    fn play(&mut self) -> Result<(), PlaybackError> {
        self.wake.send(Command::Play);
        Ok(())
    }

    fn pause(&mut self) -> Result<(), PlaybackError> {
        self.wake.send(Command::Pause);
        Ok(())
    }

    fn stop(&mut self, generation: u64) {
        self.wake.send(Command::Stop(generation));
    }

    fn seek(&mut self, request: SeekRequest) -> Result<(), PlaybackError> {
        self.wake.send(Command::Seek(request));
        Ok(())
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        self.wake.send(Command::SetVolume(volume));
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.wake.send(Command::SetMuted(muted));
    }

    fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        self.wake.send(Command::SetSpeed(speed));
    }

    fn close(&mut self) {
        self.wake.send(Command::Close);
    }
}

impl Drop for GstBackend {
    fn drop(&mut self) {
        self.close();
    }
}
