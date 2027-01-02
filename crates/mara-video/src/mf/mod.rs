//! Windows playback. Only the worker and Media Foundation callbacks touch the
//! decoder. The UI sends commands and owns no Media Foundation interfaces.

mod api;
mod audio;
mod frames;
mod gpu;
mod input;
mod memory;
mod reader;
mod stats;
mod stretch;
mod tracks;
mod wasapi;
mod worker;

pub use stats::WindowsVideoStats;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use mara_scene::VideoSource;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW, INFINITE,
    SetEvent, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::core::PCWSTR;

use crate::backend::{EventSender, PlaybackBackend, SeekRequest};
use crate::{MediaInput, PlaybackError};

#[derive(Clone)]
struct Opening {
    input: MediaInput,
    generation: u64,
    source: VideoSource,
    events: EventSender,
    speed: f32,
    volume: f32,
    muted: bool,
}

enum Command {
    Open(Box<Opening>),
    Play,
    Pause,
    Stop(u64),
    Seek(SeekRequest),
    Speed(f32),
    Volume(f32),
    Muted(bool),
    Close,
}

/// An auto-reset event. Updating the queue precedes setting the event, so a
/// command or callback that arrives between a queue check and a wait survives.
struct Wake(HANDLE);

// SAFETY: a Windows event may be set and waited on by any thread. Its owner
// closes it only after the last callback, handle holder and waiter leave.
unsafe impl Send for Wake {}
// SAFETY: the kernel synchronizes event operations.
unsafe impl Sync for Wake {}

impl Wake {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: unnamed, non-inheritable event with no security attributes.
        unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.map(Self)
    }

    fn signal(&self) {
        // SAFETY: the event stays open through this call.
        let _ = unsafe { SetEvent(self.0) };
    }

    fn wait(&self, timeout: Option<Duration>, timer: Option<&Timer>) {
        // SAFETY: the event and the timer stay open through this wait.
        unsafe {
            if let (Some(time), Some(timer)) = (timeout, timer)
                && timer.set(time)
            {
                WaitForMultipleObjects(&[self.0, timer.0], false, INFINITE);
                return;
            }
            let millis = timeout.map_or(INFINITE, |time| {
                let millis = time.as_nanos().div_ceil(1_000_000);
                millis.min(u128::from(INFINITE - 1)) as u32
            });
            WaitForSingleObject(self.0, millis);
        }
    }
}

/// Wakes the worker on time. The timeout of an ordinary wait ends with the
/// system tick, up to 15.6 ms late. Absent before Windows 10 1803.
struct Timer(HANDLE);

impl Timer {
    fn new() -> Option<Self> {
        // SAFETY: unnamed, non-inheritable timer that resets when a wait ends.
        unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
        }
        .ok()
        .map(Self)
    }

    fn set(&self, time: Duration) -> bool {
        // Negative means relative, in units of 100 ns.
        let due = -i64::try_from(time.as_nanos().div_ceil(100)).unwrap_or(i64::MAX);
        // SAFETY: the timer is open, and the call copies the due time.
        unsafe { SetWaitableTimer(self.0, &due, 0, None, None, false) }.is_ok()
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: unique owner, and its thread is not waiting.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Drop for Wake {
    fn drop(&mut self) {
        // SAFETY: unique owner of the handle, no outstanding borrowers.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[derive(Default)]
struct Queue {
    commands: VecDeque<Command>,
    closed: bool,
}

struct Work {
    queue: Mutex<Queue>,
    wake: Arc<Wake>,
    stats: Arc<stats::Stats>,
    retire: Arc<gpu::Retire>,
}

impl Work {
    fn new() -> windows::core::Result<Self> {
        let wake = Arc::new(Wake::new()?);
        Ok(Self {
            retire: Arc::new(gpu::Retire::new(wake.clone())),
            wake,
            queue: Mutex::default(),
            stats: Arc::default(),
        })
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) struct MfBackend {
    work: Option<Arc<Work>>,
    speed: f32,
    volume: f32,
    muted: bool,
}

impl std::fmt::Debug for MfBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MfBackend")
            .field("started", &self.work.is_some())
            .finish()
    }
}

impl MfBackend {
    pub(crate) fn new() -> Self {
        Self {
            work: None,
            speed: 1.0,
            volume: 1.0,
            muted: false,
        }
    }

    fn send(&self, command: Command) {
        if let Some(work) = &self.work {
            let mut queue = work.queue();
            if queue.closed {
                return;
            }
            if matches!(command, Command::Close) {
                queue.closed = true;
                queue.commands.clear();
            }
            if matches!(command, Command::Open(_)) {
                queue.commands.clear();
            }
            queue.commands.push_back(command);
            work.wake.signal();
        }
    }
}

impl PlaybackBackend for MfBackend {
    fn open(
        &mut self,
        input: &MediaInput,
        generation: u64,
        source: VideoSource,
        events: EventSender,
    ) -> Result<(), PlaybackError> {
        if self.work.is_none() {
            let failure = |detail| PlaybackError::OpenFailed { detail };
            let work = Work::new()
                .map_err(|error| failure(format!("cannot create the video event: {error}")))?;
            let work = Arc::new(work);
            let worker = work.clone();
            thread::Builder::new()
                .name("mara-video-mf".to_owned())
                .spawn(move || worker::run(&worker))
                .map_err(|error| failure(format!("cannot start the video thread: {error}")))?;
            self.work = Some(work);
        }
        self.send(Command::Open(Box::new(Opening {
            input: input.clone(),
            generation,
            source,
            events,
            speed: self.speed,
            volume: self.volume,
            muted: self.muted,
        })));
        Ok(())
    }

    fn play(&mut self) -> Result<(), PlaybackError> {
        self.send(Command::Play);
        Ok(())
    }

    fn pause(&mut self) -> Result<(), PlaybackError> {
        self.send(Command::Pause);
        Ok(())
    }

    fn stop(&mut self, generation: u64) {
        self.send(Command::Stop(generation));
    }

    fn seek(&mut self, request: SeekRequest) -> Result<(), PlaybackError> {
        self.send(Command::Seek(request));
        Ok(())
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        self.send(Command::Volume(volume));
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.send(Command::Muted(muted));
    }

    fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        self.send(Command::Speed(speed));
    }

    fn windows_stats(&self) -> Option<WindowsVideoStats> {
        self.work.as_ref().map(|work| work.stats.snapshot())
    }

    fn close(&mut self) {
        self.send(Command::Close);
    }
}

impl Drop for MfBackend {
    fn drop(&mut self) {
        self.close();
    }
}
