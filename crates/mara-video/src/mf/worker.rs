//! The worker owns Source Reader and its playback state. It waits for a
//! callback, a command or the deadline of a decoded picture.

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
use super::{Command, Opening, Work};
use crate::PlaybackError;
use crate::backend::{BackendEvent, BackendMeta, EventSender};

const LATE: Duration = Duration::from_millis(40);
const STARVED: Duration = Duration::from_millis(250);

pub(super) fn run(work: &Work) {
    let apartment = Apartment::enter();
    let mut api = None;
    let mut session = None;
    let mut current: Option<(u64, EventSender, Option<PlaybackError>)> = None;
    loop {
        work.retire.reclaim();
        let command = work.queue().commands.pop_front();
        let result = match command {
            Some(Command::Close) => break,
            Some(Command::Open(opening)) => {
                session = None;
                current = Some((opening.generation, opening.events.clone(), None));
                let result = (|| {
                    if let Err(error) = &apartment {
                        return Err(error.clone());
                    }
                    if api.is_none() {
                        api = Some(Api::load()?);
                    }
                    session = Some(Session::open(
                        api.as_ref().ok_or(PlaybackError::Closed)?,
                        *opening,
                        work,
                        std::env::var_os("MARA_VIDEO_WINDOWS_DECODE")
                            .is_none_or(|mode| mode != "software"),
                    )?);
                    Ok(())
                })();
                result.map(|()| Some(Duration::ZERO))
            }
            Some(command) => {
                let generation = match &command {
                    Command::Stop(generation) => Some(*generation),
                    Command::Seek(request) => Some(request.generation),
                    _ => None,
                };
                if let Some((now, _, _)) = &mut current
                    && let Some(generation) = generation
                {
                    *now = generation;
                }
                match &mut session {
                    Some(session) => session.command(command),
                    None if generation.is_some() => {
                        if let Some((_, _, Some(error))) = &current {
                            Err(error.clone())
                        } else {
                            Ok(())
                        }
                    }
                    None => Ok(()),
                }
                .map(|()| Some(Duration::ZERO))
            }
            None => match &mut session {
                Some(session) => session.run(),
                None => Ok(None),
            },
        };
        match result {
            Ok(Some(delay)) if delay.is_zero() => {}
            Ok(delay) => {
                work.wake.wait(
                    delay,
                    session
                        .as_ref()
                        .and_then(|open| open.audio.as_ref().and_then(Audio::wake)),
                );
                work.stats.wakeups.fetch_add(1, Relaxed);
            }
            Err(error) => {
                if let Some(api) = &api
                    && let Some(open) = &mut session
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
                if let Some((generation, events, last)) = &mut current {
                    events.send(BackendEvent::Error {
                        generation: *generation,
                        error: error.clone(),
                    });
                    *last = Some(error);
                }
            }
        }
    }
    drop(session);
    drop(api);
    work.retire.finish();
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
    notify: bool,
}

struct Resume {
    opening: Opening,
    seek: Seeking,
    playing: bool,
}

struct Session {
    video: Option<Video>,
    audio: Option<Audio>,
    reader: Reader,
    opening: Opening,
    clock: Clock,
    duration: Option<Duration>,
    playing: bool,
    ended: bool,
    preroll: bool,
    seek: Option<Seeking>,
    flushing: bool,
    stopped: bool,
    buffering: bool,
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
            playing: false,
            ended: false,
            preroll: true,
            seek: None,
            flushing: false,
            stopped: false,
            buffering: false,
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
                notify: false,
            }),
            playing: self.playing,
        }
    }

    fn recover(api: &Api, work: &Work, resume: Resume) -> Result<Self, PlaybackError> {
        let mut session = Self::open(api, resume.opening, work, false)?;
        session.playing = resume.playing;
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
        if let Some(audio) = &mut self.audio {
            let at = audio.recover_silently();
            self.clock
                .set(at, self.playing && !self.buffering && !self.preroll);
            self.send(BackendEvent::AudioUnavailable {
                generation: self.generation(),
                detail: format!("WASAPI output stopped: {error}"),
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
        self.seek = Some(Seeking { target, notify });
        if let Some(video) = &mut self.video {
            video.decoded = None;
        }
        if !self.flushing {
            self.reader.flush().map_err(decode_error)?;
            self.flushing = true;
        }
        Ok(())
    }

    fn finish_flush(&mut self) {
        self.flushing = false;
        if let Some(video) = &mut self.video {
            video.reading = false;
        }
        if let Some(audio) = &mut self.audio {
            audio.reading = false;
        }
        let Some(seek) = &self.seek else { return };
        let target = seek.target;
        if self.reader.seek(target).is_err() {
            let notify = seek.notify;
            self.seek = None;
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
                let error = MF_E_BYTESTREAM_NOT_SEEKABLE.into();
                self.audio_failure(error);
            }
            return;
        }
        self.clock.set(target, false);
        self.ended = false;
        self.preroll = !self.stopped;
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
    }

    fn run(&mut self) -> Result<Option<Duration>, PlaybackError> {
        let mail = self.reader.take_mail();
        if mail.flushed && self.flushing {
            self.finish_flush();
        }
        if self.flushing || self.stopped {
            return Ok(None);
        }
        if let Some(buffering) = mail.buffering {
            self.on_buffering(buffering);
        }
        for read in mail.reads {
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
        let now = self.position();
        let audio_delay = self.drive_audio(now)?;
        let video_delay = self.drive_video(now)?;
        let end_delay = self.finish_if_ended(now);
        Ok([audio_delay, video_delay, end_delay]
            .into_iter()
            .flatten()
            .min())
    }

    fn on_buffering(&mut self, active: bool) {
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
        self.send(BackendEvent::Buffering {
            generation: self.generation(),
            active,
        });
        self.send_clock();
    }

    fn drive_audio(&mut self, now: Duration) -> Result<Option<Duration>, PlaybackError> {
        let Some(audio) = &mut self.audio else {
            return Ok(None);
        };
        let had_clock = audio.output_clock() && !audio.finished;
        let playing = self.playing && !self.buffering && !self.preroll;
        let delay = match audio.drive(now, playing) {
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
            if !video.end && (self.playing || self.preroll) && !video.reading {
                self.reader
                    .read(video.index)
                    .map_err(|error| video.error(error))?;
                video.reading = true;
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
        let end = self.duration.unwrap_or_else(|| {
            self.video
                .as_ref()
                .map_or(Duration::ZERO, |video| video.until)
                .max(
                    self.audio
                        .as_ref()
                        .map_or(Duration::ZERO, |audio| audio.until),
                )
        });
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
                output.reset(at, self.clock.speed).map_err(decode_error)?;
                self.audio = Some(output);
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
        video.reading = false;
        if read.flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            let ty = self.reader.current(video.index).map_err(decode_error)?;
            video.layout = Layout::from_type(&ty).map_err(decode_error)?;
            let size = video.layout.display_size();
            self.opening.events.send(BackendEvent::VideoSize {
                generation: self.opening.generation,
                size,
            });
        }
        if read.flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            video.end = true;
        }
        if let Some(sample) = &read.sample {
            // SAFETY: the callback transferred our own reference within the MTA.
            let span = unsafe { sample.0.GetSampleDuration() }
                .ok()
                .map_or(Duration::ZERO, time);
            video.until = read.pts.saturating_add(span);
            if let Some(seek) = &self.seek
                && read.pts < seek.target
                && video.until <= seek.target
            {
                return Ok(());
            }
            video.decoded = Some(read);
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
