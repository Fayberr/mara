//! PCM from a selected Source Reader stream through WASAPI. At most one read
//! is outstanding. Timestamp gaps are supplied incrementally as silence.

use std::mem::size_of;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Media::MediaFoundation::*;

use super::frames::LockedBuffer;
use super::reader::{Read, Reader, time};
use super::stats::Stats;
use super::stretch::Stretch;
use super::wasapi::{Format, Output};

struct Packet {
    values: Vec<f32>,
    start: u64,
}

pub(super) struct Audio {
    output: Option<Output>,
    format: Format,
    stretch: Stretch,
    ready: Vec<f32>,
    packet: Option<Packet>,
    pub(super) index: u32,
    pub(super) reading: Option<Instant>,
    end: bool,
    pub(super) until: Duration,
    pub(super) moment: Duration,
    pub(super) finished: bool,
    base: Duration,
    /// Number of media frames (before stretching) accepted on this timeline.
    accepted: u64,
    /// Device frames consumed before the last reset after an underrun.
    played: u64,
    speed: f32,
    opened: Instant,
}

impl Audio {
    pub(super) fn format(ty: &IMFMediaType) -> windows::core::Result<Format> {
        // SAFETY: the live audio type owns these scalar format attributes.
        unsafe {
            if ty.GetGUID(&MF_MT_SUBTYPE)? != MFAudioFormat_Float {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
            let rate = ty.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
            let channels = ty.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize;
            let mask = ty.GetUINT32(&MF_MT_AUDIO_CHANNEL_MASK).unwrap_or_default();
            if !(8_000..=384_000).contains(&rate) || !(1..=8).contains(&channels) {
                return Err(E_INVALIDARG.into());
            }
            Ok(Format {
                rate,
                channels,
                mask,
            })
        }
    }

    pub(super) fn new(
        index: u32,
        format: Format,
        speed: f32,
        volume: f32,
        muted: bool,
    ) -> (Self, Option<String>) {
        let (output, warning) = match Output::open(format, volume, muted) {
            Ok(None)
                if std::env::var_os("MARA_VIDEO_AUDIO_SINK").is_some_and(|sink| sink == "none") =>
            {
                (None, Some("WASAPI has no rendering endpoint".to_owned()))
            }
            Ok(output) => (output, None),
            Err(error) => (
                None,
                Some(format!("WASAPI could not open the default output: {error}")),
            ),
        };
        let audio = Self {
            output,
            format,
            index,
            speed,
            stretch: Stretch::new(format.rate, format.channels, speed),
            ready: Vec::new(),
            packet: None,
            reading: None,
            end: false,
            until: Duration::ZERO,
            moment: Duration::ZERO,
            finished: false,
            base: Duration::ZERO,
            accepted: 0,
            played: 0,
            opened: Instant::now(),
        };
        (audio, warning)
    }

    pub(super) fn matches_format(&self, format: Format) -> bool {
        self.format == format
    }

    pub(super) fn output_clock(&self) -> bool {
        self.output.is_some()
    }

    /// When the sample that playback waits for was requested.
    pub(super) fn starved_since(&self, now: Duration) -> Option<Instant> {
        let starved = match &self.output {
            Some(output) => !output.started,
            None => self.until <= now,
        };
        self.reading.filter(|_| starved)
    }

    pub(super) fn position(&mut self) -> windows::core::Result<Duration> {
        if let Some(output) = &self.output {
            let elapsed = output.position()? + output.time(self.played);
            self.moment = self
                .base
                .saturating_add(elapsed.mul_f32(self.speed))
                .max(self.moment);
        }
        Ok(self.moment)
    }

    pub(super) fn pause(&mut self) -> windows::core::Result<()> {
        if let Some(output) = &mut self.output {
            output.stop()?;
        }
        self.position()?;
        Ok(())
    }

    pub(super) fn gain(&self, volume: f32, muted: bool) -> windows::core::Result<()> {
        if let Some(output) = &self.output {
            output.gain(volume, muted)?;
        }
        Ok(())
    }

    /// Goes on with the default device of this moment after the old one went
    /// away, without what the old one had buffered.
    pub(super) fn reopen(&mut self, volume: f32, muted: bool) -> bool {
        let Some(old) = self.output.take() else {
            return false;
        };
        // A device that fails again at once is not worth a loop.
        if self.opened.elapsed() < Duration::from_secs(1) {
            return false;
        }
        self.played += old.submitted();
        drop(old);
        self.opened = Instant::now();
        self.output = Output::open(self.format, volume, muted).ok().flatten();
        self.output.is_some()
    }

    pub(super) fn recover_silently(&mut self) -> Duration {
        self.output = None;
        self.packet = None;
        self.moment
    }

    pub(super) fn reset(&mut self, time: Duration, speed: f32) -> windows::core::Result<()> {
        self.speed = speed;
        self.base = time;
        self.moment = time;
        self.until = time;
        self.accepted = 0;
        self.played = 0;
        self.packet = None;
        self.reading = None;
        self.end = false;
        self.finished = false;
        self.ready.clear();
        self.stretch = Stretch::new(self.format.rate, self.format.channels, speed);
        if let Some(output) = &mut self.output {
            output.reset()?;
        }
        Ok(())
    }

    pub(super) fn receive(&mut self, read: Read) -> windows::core::Result<()> {
        self.reading = None;
        read.status.ok()?;
        if read.flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        self.end |= read.flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
        if let Some(sample) = read.sample {
            // SAFETY: the callback transferred our own reference within the MTA.
            let duration = unsafe { sample.0.GetSampleDuration() }
                .ok()
                .map_or(Duration::ZERO, time);
            self.until = self.until.max(read.pts.saturating_add(duration));
            if self.output.is_some() && self.until >= self.base {
                // SAFETY: the sample is alive on its MTA. Only the guard reads its buffer.
                let buffer = unsafe { sample.0.ConvertToContiguousBuffer() }?;
                let pcm = LockedBuffer::read(buffer)?;
                let bytes = pcm.bytes();
                let align = self.format.channels * size_of::<f32>();
                let frames = bytes.len() / align;
                if bytes.len() % align != 0 || frames > self.format.rate as usize * 2 {
                    return Err(E_INVALIDARG.into());
                }
                let ticks = |duration: Duration| {
                    (duration.as_nanos() * u128::from(self.format.rate)).div_ceil(1_000_000_000)
                        as u64
                };
                let skip = ticks(self.base.saturating_sub(read.pts)).min(frames as u64) as usize;
                let start = ticks(read.pts.saturating_sub(self.base));
                // Timestamps rounded to 100 ns can straddle a sample boundary.
                let start = if start.abs_diff(self.accepted) <= 2 {
                    self.accepted
                } else {
                    start
                };
                self.packet = Some(Packet {
                    start,
                    values: bytes[skip * align..]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| {
                            let value = f32::from_le_bytes(*p);
                            if value.is_finite() { value } else { 0.0 }
                        })
                        .collect(),
                });
            }
        }
        Ok(())
    }

    pub(super) fn request(&mut self, reader: &Reader, now: Duration) -> windows::core::Result<()> {
        let needs = if self.output.is_some() {
            self.packet.is_none() && self.stretch.buffered() < (self.format.rate / 10) as usize
        } else {
            self.until <= now.saturating_add(Duration::from_millis(25))
        };
        if self.reading.is_none() && !self.end && needs {
            reader.read(self.index)?;
            self.reading = Some(Instant::now());
        }
        Ok(())
    }

    /// Refills the device or paces a silent track. Returns when it has to be
    /// called again, in time of the device or of the silent track.
    pub(super) fn drive(
        &mut self,
        now: Duration,
        playing: bool,
        stats: &Stats,
    ) -> windows::core::Result<Option<Duration>> {
        if self.output.is_none() {
            self.finished = self.end && self.until <= now;
            return Ok(playing
                .then(|| self.until.saturating_sub(now))
                .filter(|delay| !delay.is_zero()));
        }
        if self.finished {
            return Ok(None);
        }
        self.feed();
        let Some(output) = &mut self.output else {
            return Ok(None);
        };
        if !playing {
            return Ok(None);
        }
        let (padded, free) = output.frames()?;
        let end = self.end && self.packet.is_none();
        if output.started && padded == 0 && !self.stretch.drained(end) {
            // Device may have played silence during an underrun. Rebase at
            // the last media frame before refilling, so it cannot lead video.
            self.played += output.submitted();
            output.reset()?;
            stats.gaps.fetch_add(1, Relaxed);
        }
        self.stretch.take(free as usize, end, &mut self.ready);
        output.write(&self.ready)?;
        let queued = padded + (self.ready.len() / self.format.channels) as u32;
        let half = output.capacity().div_ceil(2);
        if queued >= half || queued > 0 && end {
            output.start()?;
        }
        if queued > 0 {
            let refill = if queued > half { queued - half } else { queued };
            return Ok(output.started.then(|| output.time(u64::from(refill))));
        }
        if !self.stretch.drained(end) {
            return Ok(None);
        }
        let rest = output.unplayed()?;
        self.finished = rest.is_zero();
        Ok(Some(rest))
    }

    fn feed(&mut self) {
        let Some(packet) = self.packet.as_ref() else {
            return;
        };
        let limit = (self.format.rate / 10) as usize;
        let additional = limit.saturating_sub(self.stretch.buffered());
        let gap = packet.start.saturating_sub(self.accepted);
        let fill = gap.min(additional as u64) as usize;
        if fill > 0 {
            self.stretch
                .push(std::iter::repeat_n(0.0, fill * self.format.channels));
            self.accepted += fill as u64;
        }
        if self.accepted >= packet.start
            && let Some(packet) = self.packet.take()
        {
            let frames = packet.values.len() / self.format.channels;
            let skip = (self.accepted - packet.start).min(frames as u64) as usize;
            if skip < frames {
                self.stretch
                    .push(packet.values[skip * self.format.channels..].iter().copied());
                self.accepted = packet.start + frames as u64;
            }
        }
    }
}
