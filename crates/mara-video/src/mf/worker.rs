//! The worker owns Source Reader and its playback state. It waits for a
//! callback, a command or the deadline of a decoded picture.

use std::time::{Duration, Instant};

use windows::Win32::Media::MediaFoundation::*;

use super::api::{Apartment, Api};
use super::frames::Layout;
use super::reader::{Read, Reader, codec, decode_error, time};
use super::{Command, Opening, Work};
use crate::PlaybackError;
use crate::backend::{BackendEvent, BackendMeta, EventSender, SeekRequest};

const LATE: Duration = Duration::from_millis(40);
const STARVED: Duration = Duration::from_millis(250);

pub(super) fn run(work: &Work) {
    let apartment = Apartment::enter();
    let mut api = None;
    let mut session = None;
    let mut current: Option<(u64, EventSender, Option<PlaybackError>)> = None;
    loop {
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
            Ok(delay) => work.wake.wait(delay),
            Err(error) => {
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
}

struct Video {
    index: u32,
    layout: Layout,
    decoded: Option<Read>,
    reading: bool,
    end: bool,
    until: Duration,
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

struct Session {
    reader: Reader,
    opening: Opening,
    video: Video,
    clock: Clock,
    duration: Option<Duration>,
    playing: bool,
    preroll: bool,
    seek: Option<SeekRequest>,
    flushing: bool,
    stopped: bool,
    buffering: bool,
    last_frame: Option<Instant>,
    last_clock: Instant,
}

impl Session {
    fn open(api: &Api, opening: Opening, work: &Work) -> Result<Self, PlaybackError> {
        let reader = Reader::open(api, &opening.input, work.wake.clone())?;
        let mut video = None;
        let mut missing = Vec::new();
        for index in 0.. {
            let native = match reader.native(index) {
                Ok(native) => native,
                Err(error) if error.code() == MF_E_INVALIDSTREAMNUMBER => break,
                Err(error) => return Err(decode_error(error)),
            };
            // SAFETY: the live type owns this scalar attribute.
            let major = unsafe { native.GetGUID(&MF_MT_MAJOR_TYPE) }.map_err(decode_error)?;
            if major != MFMediaType_Video || video.is_some() {
                continue;
            }
            match reader
                .select(api, index, &major, &MFVideoFormat_NV12)
                .and_then(|ty| Layout::from_type(&ty))
            {
                Ok(layout) => {
                    video = Some(Video {
                        index,
                        layout,
                        decoded: None,
                        reading: false,
                        end: false,
                        until: Duration::ZERO,
                    })
                }
                Err(error) => missing.push(format!("{} ({error})", codec(&native))),
            }
        }
        let video = video.ok_or_else(|| PlaybackError::UnsupportedFormat {
            detail: if missing.is_empty() {
                "no video track found".to_owned()
            } else {
                missing.join(", ")
            },
        })?;
        let duration = reader.duration();
        opening.events.send(BackendEvent::Ready {
            generation: opening.generation,
            meta: BackendMeta {
                duration,
                video_size: Some(video.layout.display_size()),
                has_audio: false,
            },
        });
        let clock = Clock {
            anchor: Duration::ZERO,
            since: None,
            speed: opening.speed,
        };
        Ok(Self {
            reader,
            opening,
            video,
            clock,
            duration,
            playing: false,
            preroll: true,
            seek: None,
            flushing: false,
            stopped: false,
            buffering: false,
            last_frame: None,
            last_clock: Instant::now(),
        })
    }

    fn generation(&self) -> u64 {
        self.opening.generation
    }

    fn send(&self, event: BackendEvent) {
        self.opening.events.send(event);
    }

    fn send_clock(&mut self) {
        self.last_clock = Instant::now();
        self.send(BackendEvent::Clock {
            generation: self.generation(),
            position: self.clock.now(),
        });
    }

    fn command(&mut self, command: Command) -> Result<(), PlaybackError> {
        match command {
            Command::Play => {
                self.playing = true;
                if self.stopped {
                    self.stopped = false;
                    self.preroll = true;
                }
                if !self.preroll && !self.buffering {
                    self.clock.set(self.clock.now(), true);
                    self.send_clock();
                }
            }
            Command::Pause => {
                self.playing = false;
                self.clock.set(self.clock.now(), false);
                self.send_clock();
            }
            Command::Stop(generation) => {
                self.stopped = true;
                self.playing = false;
                self.begin_seek(SeekRequest {
                    generation,
                    target: Duration::ZERO,
                })?;
            }
            Command::Seek(request) => {
                self.stopped = false;
                self.begin_seek(request)?;
            }
            Command::Speed(speed) => {
                let position = self.clock.now();
                self.clock.speed = speed;
                self.clock.set(position, self.clock.since.is_some());
                self.send_clock();
            }
            Command::Open(_) | Command::Close => unreachable!(),
        }
        Ok(())
    }

    fn begin_seek(&mut self, request: SeekRequest) -> Result<(), PlaybackError> {
        self.opening.generation = request.generation;
        self.clock.set(self.clock.now(), false);
        self.seek = Some(request);
        self.video.decoded = None;
        if !self.flushing {
            self.reader.flush().map_err(decode_error)?;
            self.flushing = true;
        }
        Ok(())
    }

    fn finish_flush(&mut self) {
        self.flushing = false;
        self.video.reading = false;
        let Some(request) = self.seek else { return };
        if self.reader.seek(request.target).is_err() {
            self.seek = None;
            self.clock.set(self.clock.now(), self.playing);
            self.send(BackendEvent::Warning {
                generation: request.generation,
                error: PlaybackError::InvalidSeek {
                    target: request.target,
                },
            });
            self.send(BackendEvent::SeekComplete {
                generation: request.generation,
                position: self.clock.now(),
            });
            return;
        }
        self.clock.set(request.target, false);
        self.preroll = !self.stopped;
        self.video.end = false;
        self.video.until = request.target;
        self.last_frame = None;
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
        if let Some(buffering) = mail.buffering
            && buffering != self.buffering
        {
            self.buffering = buffering;
            self.clock.set(
                self.clock.now(),
                !buffering && self.playing && !self.preroll,
            );
            self.send(BackendEvent::Buffering {
                generation: self.generation(),
                active: buffering,
            });
            self.send_clock();
        }
        for read in mail.reads {
            self.receive(read)?;
        }
        let now = self.clock.now();
        if let Some(read) = &self.video.decoded {
            let due = read.pts <= now || self.preroll;
            if due && (self.playing || self.preroll) {
                if let Some(read) = self.video.decoded.take() {
                    self.present(read, now)?;
                }
            } else if self.playing && !self.buffering {
                return Ok(Some(read.pts.saturating_sub(now).div_f32(self.clock.speed)));
            } else {
                return Ok(None);
            }
        }
        if self.video.end {
            if self.preroll {
                self.complete_preroll();
            }
            if self.playing {
                let end = self
                    .duration
                    .unwrap_or(self.video.until)
                    .max(self.video.until);
                if now < end && !self.buffering {
                    return Ok(Some((end - now).div_f32(self.clock.speed)));
                }
                self.playing = false;
                self.clock.set(end, false);
                self.send(BackendEvent::EndOfStream {
                    generation: self.generation(),
                });
            }
        } else if (self.playing || self.preroll) && !self.video.reading {
            self.reader.read(self.video.index).map_err(decode_error)?;
            self.video.reading = true;
        }
        Ok(None)
    }

    fn receive(&mut self, read: Read) -> Result<(), PlaybackError> {
        read.status.ok().map_err(decode_error)?;
        if read.index != self.video.index {
            return Err(decode_error("source reader returned an unexpected stream"));
        }
        self.video.reading = false;
        if read.flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(decode_error("source reader could not continue decoding"));
        }
        if read.flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            let ty = self
                .reader
                .current(self.video.index)
                .map_err(decode_error)?;
            self.video.layout = Layout::from_type(&ty).map_err(decode_error)?;
            self.send(BackendEvent::VideoSize {
                generation: self.generation(),
                size: self.video.layout.display_size(),
            });
        }
        if read.flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            self.video.end = true;
        }
        if let Some(sample) = &read.sample {
            // SAFETY: the callback transferred our own reference within the MTA.
            let span = unsafe { sample.0.GetSampleDuration() }
                .ok()
                .map_or(Duration::ZERO, time);
            self.video.until = read.pts.saturating_add(span);
            if let Some(request) = self.seek
                && read.pts < request.target
                && self.video.until <= request.target
            {
                return Ok(());
            }
            self.video.decoded = Some(read);
        }
        Ok(())
    }

    fn present(&mut self, read: Read, now: Duration) -> Result<(), PlaybackError> {
        let visible = self.opening.source.is_visible();
        let starved = self.last_frame.is_none_or(|last| last.elapsed() >= STARVED);
        if (self.preroll || visible)
            && (self.preroll || starved || read.pts.saturating_add(LATE) >= now)
            && let Some(sample) = read.sample
        {
            let frame = self.video.layout.picture(&sample.0, read.pts)?;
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
        if let Some(request) = self.seek.take() {
            self.send(BackendEvent::SeekComplete {
                generation: request.generation,
                position,
            });
        }
        self.send_clock();
    }
}
