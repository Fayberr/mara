//! Counters for headless diagnostics. Offsets compare frame presentation in
//! the worker with the WASAPI stream clock, upstream of the display and DAC.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

/// Measurements for one Windows video player. Counters accumulate across
/// inputs opened by that player and disappear when it closes.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsVideoStats {
    /// Number of returns from the worker's command, sample and audio wait.
    pub wakeups: u64,
    /// Pictures submitted as D3D11 textures.
    pub shared_pictures: u64,
    /// Pictures submitted in CPU memory.
    pub memory_pictures: u64,
    /// Pictures paced against the WASAPI stream clock.
    pub audio_clocked_pictures: u64,
    /// Sum of absolute offsets of those pictures from the audio stream clock.
    pub total_offset: Duration,
    /// Largest amount a picture was late according to the audio stream clock.
    pub max_late: Duration,
    /// Largest amount a picture was early according to the audio stream clock.
    pub max_early: Duration,
    /// Times the device ran out of sound in the middle of a track.
    pub audio_gaps: u64,
}

#[derive(Default)]
pub(super) struct Stats {
    pub(super) wakeups: AtomicU64,
    shared: AtomicU64,
    memory: AtomicU64,
    audio: AtomicU64,
    offset: AtomicU64,
    late: AtomicU64,
    early: AtomicU64,
    pub(super) gaps: AtomicU64,
}

impl Stats {
    pub(super) fn picture(&self, shared: bool, pts: Duration, audio: Option<Duration>) {
        let count = if shared { &self.shared } else { &self.memory };
        count.fetch_add(1, Relaxed);
        if let Some(position) = audio {
            let late = micros(position.saturating_sub(pts));
            let early = micros(pts.saturating_sub(position));
            self.late.fetch_max(late, Relaxed);
            self.early.fetch_max(early, Relaxed);
            self.offset.fetch_add(late.max(early), Relaxed);
            self.audio.fetch_add(1, Relaxed);
        }
    }

    pub(super) fn snapshot(&self) -> WindowsVideoStats {
        WindowsVideoStats {
            wakeups: self.wakeups.load(Relaxed),
            shared_pictures: self.shared.load(Relaxed),
            memory_pictures: self.memory.load(Relaxed),
            audio_clocked_pictures: self.audio.load(Relaxed),
            total_offset: Duration::from_micros(self.offset.load(Relaxed)),
            max_late: Duration::from_micros(self.late.load(Relaxed)),
            max_early: Duration::from_micros(self.early.load(Relaxed)),
            audio_gaps: self.gaps.load(Relaxed),
        }
    }
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}
