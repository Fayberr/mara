//! The worker owns Source Reader and its playback state. It waits for a
//! callback, a command, the deadline of a decoded picture or the next refill of
//! the sound device.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use mara_scene::VideoPixels;
use windows::Win32::Media::MediaFoundation::*;

use super::api::{Apartment, Api};
use super::audio::Audio;
use super::frames::Layout;
use super::reader::{Read, Reader, decode_error, time};
use super::stats::Stats;
use super::tracks::{Tracks, Video};
use super::{Command, Opening, Timer, Work};
use crate::backend::{BackendEvent, BackendMeta, EventSender, SeekRequest};
use crate::{MediaInput, PlaybackError};

const LATE: Duration = Duration::from_millis(40);
const STARVED: Duration = Duration::from_millis(250);
/// How long an overdue sample may take before the network counts as too slow.
const STALL: Duration = Duration::from_millis(250);
/// A picture this far after the target of a seek still counts as its picture.
const HIT: Duration = Duration::from_millis(100);
/// Shortest pause for buffering, so that a slow network gets ahead again.
const REBUFFER: Duration = Duration::from_secs(1);

/// The input opened last, which outlives its session.
struct Opened {
    generation: u64,
    events: EventSender,
    /// Why there is no session any longer. A command sent before the player knew gets it again.
    error: Option<PlaybackError>,
}

impl Opened {
    fn fail(&mut self, error: PlaybackError) {
        self.error = Some(error.clone());
        self.events.send(BackendEvent::Error {
            generation: self.generation,
            error,
        });
    }
}

pub(super) fn run(work: &Work) {
    let mut opened = None;
    let result = catch_unwind(AssertUnwindSafe(|| serve(work, &mut opened)));
    if result.is_err()
        && let Some(mut opened) = opened
    {
        let detail = "the video worker stopped because of an internal error".to_owned();
        opened.fail(PlaybackError::DecodeFailed { detail });
    }
    work.retire.finish();
}

fn serve(work: &Work, opened: &mut Option<Opened>) {
    // Dropped in reverse: the session's interfaces, Media Foundation, COM.
    let apartment = Apartment::enter();
    let mut api = None;
    let mut session = None;
    let timer = Timer::new();
    loop {
        work.retire.reclaim();
        let command = work.queue().commands.pop_front();
        if let Some(opened) = opened
            && let Some(Command::Seek(SeekRequest { generation, .. }) | Command::Stop(generation)) =
                &command
        {
            opened.generation = *generation;
        }
        let result = match command {
            Some(Command::Close) => return,
            Some(Command::Open(opening)) => {
                session = None;
                *opened = Some(Opened {
                    generation: opening.generation,
                    events: opening.events.clone(),
                    error: None,
                });
                open(&apartment, &mut api, *opening, work).map(|new| {
                    session = Some(new);
                    Some(Duration::ZERO)
                })
            }
            Some(command) => match &mut session {
                Some(session) => session.command(command).map(|()| Some(Duration::ZERO)),
                None => {
                    if matches!(command, Command::Play | Command::Seek(_))
                        && let Some(opened) = opened
                        && let Some(error) = opened.error.take()
                    {
                        opened.fail(error);
                    }
                    continue;
                }
            },
            None => match &mut session {
                Some(session) => session.run(),
                None => Ok(None),
            },
        };
        match result {
            Ok(Some(delay)) if delay.is_zero() => {}
            Ok(delay) => {
                work.wake.wait(delay, timer.as_ref());
                work.stats.wakeups.fetch_add(1, Relaxed);
            }
            Err(error) => {
                if let (Some(api), Some(open)) = (&api, &mut session)
                    && open.reader.gpu.as_ref().is_some_and(|gpu| !gpu.alive())
                {
                    let resume = open.resume();
                    drop(session.take());
                    if let Ok(recovered) = Session::recover(api, work, resume) {
                        session = Some(recovered);
                        continue;
                    }
                }
                session = None;
                if let Some(opened) = opened {
                    opened.fail(error);
                }
            }
        }
    }
}

fn open(
    apartment: &Result<Apartment, PlaybackError>,
    api: &mut Option<Api>,
    opening: Opening,
    work: &Work,
) -> Result<Session, PlaybackError> {
    if let Err(error) = apartment {
        return Err(error.clone());
    }
    let api = match api {
        Some(api) => api,
        none => none.insert(Api::load()?),
    };
    let hardware =
        std::env::var_os("MARA_VIDEO_WINDOWS_DECODE").is_none_or(|mode| mode != "software");
    Session::open(api, opening, work, hardware)
}

struct Clock {
    anchor: Duration,
    since: Option<Instant>,
    speed: f32,
}

impl Clock {
    fn now(&self) -> Duration {
        self.anchor.saturating_add(
            self.since
                .map_or(Duration::ZERO, |start| start.elapsed().mul_f32(self.speed)),
        )
    }

    fn set(&mut self, position: Duration, running: bool) {
        self.anchor = position;
        self.since = running.then(Instant::now);
    }
}

struct Seeking {
    target: Duration,
    /// What the source is asked for, so that it lands before the target.
    aim: Duration,
    notify: bool,
}

struct Resume {
    opening: Opening,
    seek: Seeking,
    playing: bool,
    stopped: bool,
}

struct Session {
    video: Option<Video>,
    audio: Option<Audio>,
    reader: Reader,
    opening: Opening,
    clock: Clock,
    duration: Option<Duration>,
    /// The timestamp at which the file begins, often above zero in transport
    /// streams. Known once each track has delivered its first sample.
    origin: Option<Duration>,
    first: Vec<Read>,
    playing: bool,
    ended: bool,
    preroll: bool,
    seek: Option<Seeking>,
    flushing: bool,
    stopped: bool,
    buffering: bool,
    source_buffering: bool,
    /// Since when playback waits for the network.
    starved: Option<Instant>,
    last_frame: Option<Instant>,
    last_clock: Instant,
    stats: Arc<Stats>,
}

impl Session {
    fn open(
        api: &Api,
        opening: Opening,
        work: &Work,
        hardware: bool,
    ) -> Result<Self, PlaybackError> {
        let reader = Reader::open(api, &opening.input, work, hardware)?;
        let tracks = Tracks::select(api, &reader, &opening)?;
        let Tracks {
            video,
            audio,
            audio_warning,
            missing,
        } = tracks;
        let duration = reader.duration();
        let clock = Clock {
            anchor: Duration::ZERO,
            since: None,
            speed: opening.speed,
        };
        let session = Self {
            reader,
            opening,
            video,
            audio,
            clock,
            duration,
            origin: None,
            first: Vec::new(),
            playing: false,
            ended: false,
            preroll: true,
            seek: None,
            flushing: false,
            stopped: false,
            buffering: false,
            source_buffering: false,
            starved: None,
            last_frame: None,
            last_clock: Instant::now(),
            stats: work.stats.clone(),
        };
        let generation = session.generation();
        session.send(BackendEvent::Ready {
            generation,
            meta: BackendMeta {
                duration,
                video_size: session
                    .video
                    .as_ref()
                    .map(|video| video.layout.display_size()),
                has_audio: session.audio.is_some(),
            },
        });
        if !missing.is_empty() {
            session.send(BackendEvent::Warning {
                generation,
                error: PlaybackError::UnsupportedFormat {
                    detail: missing.join(", "),
                },
            });
        }
        if let Some(detail) = audio_warning {
            session.send(BackendEvent::AudioUnavailable { generation, detail });
        }
        Ok(session)
    }

    fn resume(&mut self) -> Resume {
        let at = self.position();
        Resume {
            opening: self.opening.clone(),
            seek: self.seek.take().unwrap_or(Seeking {
                target: at,
                aim: at,
                notify: false,
            }),
            playing: self.playing,
            stopped: self.stopped,
        }
    }

    fn recover(api: &Api, work: &Work, resume: Resume) -> Result<Self, PlaybackError> {
        let mut session = Self::open(api, resume.opening, work, false)?;
        session.playing = resume.playing;
        session.stopped = resume.stopped;
        session.begin_seek(session.generation(), resume.seek.target, resume.seek.notify)?;
        session.send(BackendEvent::Warning {
            generation: session.generation(),
            error: decode_error(
                "the D3D11 device was lost, playback resumed with software decoding",
            ),
        });
        Ok(session)
    }

    fn generation(&self) -> u64 {
        self.opening.generation
    }

    fn send(&self, event: BackendEvent) {
        self.opening.events.send(event);
    }

    fn audio_failure(&mut self, error: windows::core::Error) {
        let (volume, muted) = (self.opening.volume, self.opening.muted);
        if let Some(audio) = &mut self.audio
            && audio.reopen(volume, muted)
        {
            self.clock.set(audio.moment, false);
        } else {
            self.silence(format!("WASAPI output stopped: {error}"));
        }
    }

    /// Goes on without a sound device, at the pace of the system clock.
    fn silence(&mut self, detail: String) {
        if let Some(audio) = &mut self.audio {
            let at = audio.recover_silently();
            self.clock
                .set(at, self.playing && !self.buffering && !self.preroll);
            self.send(BackendEvent::AudioUnavailable {
                generation: self.generation(),
                detail,
            });
        }
    }

    fn position(&mut self) -> Duration {
        if let Some(audio) = &mut self.audio
            && audio.output_clock()
            && !audio.finished
        {
            match audio.position() {
                Ok(at) => return at,
                Err(error) => self.audio_failure(error),
            }
        }
        self.clock.now()
    }

    fn send_clock(&mut self) {
        self.last_clock = Instant::now();
        let position = self.position();
        self.send(BackendEvent::Clock {
            generation: self.generation(),
            position,
        });
    }

    fn pause_output(&mut self, at: Duration) {
        if let Some(audio) = &mut self.audio
            && let Err(error) = audio.pause()
        {
            self.audio_failure(error);
        }
        self.clock.set(at, false);
    }

    fn command(&mut self, command: Command) -> Result<(), PlaybackError> {
        match command {
            Command::Play => {
                self.playing = true;
                if self.stopped {
                    self.stopped = false;
                    self.preroll = true;
                    if let Some(audio) = &mut self.audio
                        && let Err(error) = audio.reset(Duration::ZERO, self.clock.speed)
                    {
                        self.audio_failure(error);
                    }
                }
                if !self.ended && !self.preroll && !self.buffering {
                    self.clock.set(self.clock.now(), true);
                    self.send_clock();
                } else if self.buffering {
                    // The player paused and forgot about it.
                    self.send_buffering();
                }
            }
            Command::Pause => {
                self.playing = false;
                let at = self.position();
                self.pause_output(at);
                self.send_clock();
            }
            Command::Stop(generation) => {
                self.stopped = true;
                self.playing = false;
                self.begin_seek(generation, Duration::ZERO, false)?;
            }
            Command::Seek(request) => {
                self.stopped = false;
                self.begin_seek(request.generation, request.target, true)?;
            }
            Command::Speed(speed) if self.clock.speed != speed => {
                let position = self.position();
                self.opening.speed = speed;
                self.clock.speed = speed;
                if !self.stopped && self.audio.as_ref().is_some_and(Audio::output_clock) {
                    let (target, notify) = self
                        .seek
                        .as_ref()
                        .map_or((position, false), |seek| (seek.target, seek.notify));
                    self.begin_seek(self.generation(), target, notify)?;
                } else {
                    self.clock.set(position, self.clock.since.is_some());
                    self.send_clock();
                }
            }
            Command::Speed(_) => {}
            Command::Volume(volume) => {
                self.opening.volume = volume;
                self.apply_gain();
            }
            Command::Muted(muted) => {
                self.opening.muted = muted;
                self.apply_gain();
            }
            Command::Open(_) | Command::Close => unreachable!(),
        }
        Ok(())
    }

    fn apply_gain(&mut self) {
        if let Some(audio) = &self.audio
            && let Err(error) = audio.gain(self.opening.volume, self.opening.muted)
        {
            self.audio_failure(error);
        }
    }

    fn begin_seek(
        &mut self,
        generation: u64,
        target: Duration,
        notify: bool,
    ) -> Result<(), PlaybackError> {
        let at = self.position();
        self.opening.generation = generation;
        self.pause_output(at);
        self.seek = Some(Seeking {
            target,
            aim: target.saturating_add(self.origin.unwrap_or_default()),
            notify,
        });
        if let Some(video) = &mut self.video {
            video.decoded = None;
            video.skipped = None;
        }
        self.flush()
    }

    /// Ends the pending reads. Before the origin is known there is no position to seek to.
    fn flush(&mut self) -> Result<(), PlaybackError> {
        if !self.flushing && self.origin.is_some() {
            self.reader.flush().map_err(decode_error)?;
            self.flushing = true;
        }
        Ok(())
    }

    /// Holds the first samples back until their earliest timestamp is known.
    fn find_origin(&mut self, reads: Vec<Read>) -> Result<Vec<Read>, PlaybackError> {
        if self.origin.is_some() {
            return Ok(reads);
        }
        self.first.extend(reads);
        let tracks = usize::from(self.video.is_some()) + usize::from(self.audio.is_some());
        if self.first.len() < tracks {
            return Ok(Vec::new());
        }
        let first = std::mem::take(&mut self.first);
        let samples = first.iter().filter(|read| read.sample.is_some());
        self.origin = Some(samples.map(|read| read.pts).min().unwrap_or_default());
        if let Some(seek) = &mut self.seek {
            seek.aim = seek.aim.saturating_add(self.origin.unwrap_or_default());
            self.flush()?;
        }
        Ok(first)
    }

    fn finish_flush(&mut self) -> Result<(), PlaybackError> {
        self.flushing = false;
        if let Some(video) = &mut self.video {
            video.reading = None;
        }
        if let Some(audio) = &mut self.audio {
            audio.reading = None;
        }
        let Some(seek) = &mut self.seek else {
            return Ok(());
        };
        let target = seek.target;
        // Near the end of a file without an index, sources refuse even times
        // within its length, but accept one a little earlier.
        let found = [1, 2, 4, 0].into_iter().any(|back| {
            let found = self.reader.seek(seek.aim).is_ok();
            if !found {
                seek.aim = seek.aim.saturating_sub(Duration::from_secs(back));
            }
            found
        });
        if !found {
            let notify = seek.notify;
            self.seek = None;
            if self.ended {
                // There is nothing to go on with, as when such an input should loop.
                return Err(PlaybackError::InvalidSeek { target });
            }
            self.clock.set(self.clock.now(), self.playing);
            if notify {
                self.send(BackendEvent::Warning {
                    generation: self.generation(),
                    error: PlaybackError::InvalidSeek { target },
                });
                self.send(BackendEvent::SeekComplete {
                    generation: self.generation(),
                    position: self.clock.now(),
                });
            } else {
                // The old PCM queued at the previous stretched rate cannot
                // be relabelled. Continue at the requested speed in silence.
                self.silence("this input cannot change its speed with sound".to_owned());
            }
            return Ok(());
        }
        self.clock.set(target, false);
        self.ended = false;
        self.preroll = !self.stopped;
        self.starved = None;
        self.last_frame = None;
        if let Some(video) = &mut self.video {
            video.end = false;
            video.until = target;
        }
        if let Some(audio) = &mut self.audio
            && let Err(error) = audio.reset(target, self.clock.speed)
        {
            self.audio_failure(error);
        }
        if self.stopped {
            self.seek = None;
        }
        Ok(())
    }

    fn run(&mut self) -> Result<Option<Duration>, PlaybackError> {
        let mail = self.reader.take_mail();
        if let Some(buffering) = mail.buffering {
            self.source_buffering = buffering;
        }
        if mail.flushed && self.flushing {
            self.finish_flush()?;
        }
        let reads = self.find_origin(mail.reads)?;
        if self.flushing || self.stopped {
            return Ok(None);
        }
        self.update_buffering();
        for mut read in reads {
            read.pts = read.pts.saturating_sub(self.origin.unwrap_or_default());
            if self
                .audio
                .as_ref()
                .is_some_and(|audio| audio.index == read.index)
            {
                self.receive_audio(read)?;
            } else {
                self.receive_video(read)?;
            }
        }
        if self.flushing {
            return Ok(None);
        }
        let now = self.position();
        let audio_delay = self.drive_audio(now)?;
        let video_delay = self.drive_video(now)?;
        let end_delay = self.finish_if_ended(now);
        let network_delay = self.check_network(now);
        Ok([audio_delay, video_delay, end_delay, network_delay]
            .into_iter()
            .flatten()
            .min())
    }

    fn update_buffering(&mut self) {
        let active = self.source_buffering || self.starved.is_some();
        if active == self.buffering {
            return;
        }
        let at = self.position();
        self.buffering = active;
        if active {
            self.pause_output(at);
        } else {
            self.clock.set(at, self.playing && !self.preroll);
        }
        // The player freezes its published position when it sees Buffering.
        // Refresh its anchor from the last presented media time first.
        self.send_clock();
        self.send_buffering();
    }

    fn send_buffering(&self) {
        self.send(BackendEvent::Buffering {
            generation: self.generation(),
            active: self.buffering,
        });
    }

    /// Media Foundation reports buffering while it fills its first cache, and
    /// stays silent when the data runs out later. Then a sample is overdue.
    /// Returns when to look again. Nothing is due while the network is silent.
    fn check_network(&mut self, now: Duration) -> Option<Duration> {
        if !matches!(self.opening.input, MediaInput::Url(_)) || self.preroll || self.ended {
            return None;
        }
        // Sound decodes at once, so only a slow network holds it up. A picture
        // can also be late because of its decoder: it counts only without sound.
        let audio = self.audio.as_ref().filter(|audio| !audio.finished);
        if let Some(since) = self.starved {
            let waiting = match audio {
                Some(audio) => audio.reading,
                None => self.video.as_ref().and_then(|video| video.reading),
            };
            if waiting.is_some() {
                return None;
            }
            let wait = REBUFFER.saturating_sub(since.elapsed());
            if wait.is_zero() {
                self.starved = None;
                self.update_buffering();
            }
            return Some(wait);
        }
        if !self.playing || self.buffering {
            return None;
        }
        let (requested, reached) = match (audio, &self.video) {
            (Some(audio), _) => (audio.starved_since(now)?, audio.until),
            (None, Some(video)) => (video.reading?, video.until),
            (None, None) => return None,
        };
        let due = reached.saturating_sub(now).div_f32(self.clock.speed);
        let wait = STALL.saturating_sub(requested.elapsed()).max(due);
        if wait.is_zero() {
            // Nothing was shown or heard after this moment.
            if self.clock.since.is_some() {
                self.clock.set(now.min(reached), false);
            }
            self.starved = Some(Instant::now());
            self.update_buffering();
            return None;
        }
        Some(wait)
    }

    fn drive_audio(&mut self, now: Duration) -> Result<Option<Duration>, PlaybackError> {
        let Some(audio) = &mut self.audio else {
            return Ok(None);
        };
        let had_clock = audio.output_clock() && !audio.finished;
        let playing = self.playing && !self.buffering && !self.preroll;
        let delay = match audio.drive(now, playing, &self.stats) {
            // The device counts its own time, a silent track that of the media.
            Ok(delay) if had_clock => delay,
            Ok(delay) => delay.map(|delay| delay.div_f32(self.clock.speed)),
            Err(error) => {
                self.audio_failure(error);
                return Ok(Some(Duration::ZERO));
            }
        };
        if audio.finished && had_clock {
            let pos = audio.position().unwrap_or(audio.moment);
            let _ = audio.pause();
            self.clock.set(pos, playing);
        }
        if self.playing || self.preroll {
            audio.request(&self.reader, now).map_err(decode_error)?;
        }
        if self.video.is_none() && playing && self.last_clock.elapsed() >= Duration::from_secs(1) {
            self.send_clock();
        }
        Ok(delay)
    }

    fn drive_video(&mut self, now: Duration) -> Result<Option<Duration>, PlaybackError> {
        let Some(video) = &mut self.video else {
            return Ok(None);
        };
        if let Some(read) = &video.decoded {
            let due = read.pts <= now || self.preroll;
            if due && (self.playing && !self.buffering || self.preroll) {
                if let Some(read) = video.decoded.take() {
                    self.present(read, now)?;
                }
            } else if self.playing && !self.buffering {
                return Ok(Some(read.pts.saturating_sub(now).div_f32(self.clock.speed)));
            } else {
                return Ok(None);
            }
        }
        if let Some(video) = &mut self.video {
            if video.end && self.preroll {
                self.complete_preroll();
                return Ok(Some(Duration::ZERO));
            }
            if !video.end && (self.playing || self.preroll) && video.reading.is_none() {
                self.reader
                    .read(video.index)
                    .map_err(|error| video.error(error))?;
                video.reading = Some(Instant::now());
            }
        }
        Ok(None)
    }

    fn finish_if_ended(&mut self, now: Duration) -> Option<Duration> {
        let ended = self
            .video
            .as_ref()
            .is_none_or(|video| video.end && video.decoded.is_none())
            && self.audio.as_ref().is_none_or(|audio| audio.finished);
        if !ended || self.ended || !self.playing || self.buffering {
            return None;
        }
        let video = self.video.as_ref().map(|video| video.until);
        let audio = self.audio.as_ref().map(|audio| audio.until);
        let last = video.max(audio).unwrap_or_default();
        // A file that was cut off still declares its full length.
        let end = self
            .duration
            .filter(|end| *end < last + STARVED)
            .unwrap_or(last);
        if now < end {
            return Some((end - now).div_f32(self.clock.speed));
        }
        self.ended = true;
        self.clock.set(end, false);
        self.send(BackendEvent::EndOfStream {
            generation: self.generation(),
        });
        None
    }

    fn receive_audio(&mut self, read: Read) -> Result<(), PlaybackError> {
        if read.flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            let ty = self.reader.current(read.index).map_err(decode_error)?;
            let format = Audio::format(&ty).map_err(decode_error)?;
            if self
                .audio
                .as_ref()
                .is_some_and(|audio| !audio.matches_format(format))
            {
                let at = self.position();
                self.audio = None;
                let (mut output, warning) = Audio::new(
                    read.index,
                    format,
                    self.clock.speed,
                    self.opening.volume,
                    self.opening.muted,
                );
                let reset = output.reset(at, self.clock.speed);
                self.audio = Some(output);
                if let Err(error) = reset {
                    self.audio_failure(error);
                }
                self.clock
                    .set(at, self.playing && !self.buffering && !self.preroll);
                if let Some(detail) = warning {
                    self.send(BackendEvent::AudioUnavailable {
                        generation: self.generation(),
                        detail,
                    });
                }
            }
        }
        let Some(audio) = &mut self.audio else {
            return Ok(());
        };
        audio.receive(read).map_err(decode_error)?;
        if self.video.is_none() && self.preroll {
            self.complete_preroll();
        }
        Ok(())
    }

    fn receive_video(&mut self, read: Read) -> Result<(), PlaybackError> {
        let Some(video) = &mut self.video else {
            return Err(decode_error("source reader returned an unexpected stream"));
        };
        read.status.ok().map_err(|error| video.error(error))?;
        if read.index != video.index || read.flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(video.error("source reader could not continue decoding video"));
        }
        video.reading = None;
        let ended = read.flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
        if read.flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            let ty = self.reader.current(video.index).map_err(decode_error)?;
            video.layout = Layout::from_type(&ty).map_err(decode_error)?;
            let size = video.layout.display_size();
            self.opening.events.send(BackendEvent::VideoSize {
                generation: self.opening.generation,
                size,
            });
        }
        if let Some(sample) = &read.sample {
            // SAFETY: the callback transferred our own reference within the MTA.
            let span = unsafe { sample.0.GetSampleDuration() }
                .ok()
                .map_or(Duration::ZERO, time);
            video.until = read.pts.saturating_add(span);
            // Without an index, as in transport streams, sources guess the
            // place of a time and may land after it.
            if let Some(seek) = &mut self.seek
                && video.skipped.is_none()
                && seek.aim > Duration::ZERO
                && read.pts > seek.target + HIT
            {
                let back = ((read.pts - seek.target) * 2).max(Duration::from_secs(1));
                seek.aim = seek.aim.saturating_sub(back);
                return self.flush();
            }
            if let Some(seek) = &self.seek
                && read.pts < seek.target
                && video.until <= seek.target
            {
                video.skipped = Some(read);
            } else {
                video.decoded = Some(read);
            }
        }
        if ended {
            video.end = true;
            video.decoded = video.decoded.take().or(video.skipped.take());
        }
        Ok(())
    }

    fn present(&mut self, read: Read, now: Duration) -> Result<(), PlaybackError> {
        let visible = self.opening.source.is_visible();
        let starved = self.last_frame.is_none_or(|last| last.elapsed() >= STARVED);
        if (self.preroll || visible)
            && (self.preroll || starved || read.pts.saturating_add(LATE) >= now)
            && let (Some(video), Some(sample)) = (&self.video, read.sample)
        {
            let layout = video.layout;
            let frame = match self
                .reader
                .gpu
                .as_mut()
                .and_then(|gpu| gpu.picture(layout, &sample.0, read.pts))
            {
                Some(shared) => shared,
                None => layout.picture(&sample.0, read.pts)?,
            };
            let clocked = !self.preroll
                && self
                    .audio
                    .as_ref()
                    .is_some_and(|audio| audio.output_clock() && !audio.finished);
            let audio_position = clocked.then(|| self.position());
            self.stats.picture(
                matches!(frame.pixels(), VideoPixels::Shared(_)),
                read.pts,
                audio_position,
            );
            self.send(BackendEvent::Frame {
                generation: self.generation(),
                pts: read.pts,
                frame,
            });
            self.last_frame = Some(Instant::now());
        }
        if self.preroll {
            self.complete_preroll();
        } else if visible && self.last_clock.elapsed() >= Duration::from_secs(1) {
            self.send_clock();
        }
        Ok(())
    }

    fn complete_preroll(&mut self) {
        self.preroll = false;
        if let Some(video) = &mut self.video {
            video.skipped = None;
        }
        let position = self.clock.now();
        self.clock.set(position, self.playing && !self.buffering);
        if self.seek.take().is_some_and(|seek| seek.notify) {
            self.send(BackendEvent::SeekComplete {
                generation: self.generation(),
                position,
            });
        }
        self.send_clock();
    }
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
