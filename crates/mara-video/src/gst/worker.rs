//! The worker thread: it owns the pipeline, takes the player's commands and
//! reacts to GStreamer's messages. It sleeps until one of the two arrives.

use std::ffi::{c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Arc;
use std::time::Duration;

use super::ffi::*;
use super::frames::{Stream, query_position};
use super::license::Allowed;
use super::lost::{Lost, arrived};
use super::pipeline::Pipeline;
use super::{Command, Opening, Wake};
use crate::backend::{BackendEvent, BackendMeta, EventSender, SeekRequest};
use crate::types::PlaybackError;

/// The input opened last, which outlives its session.
struct Opened {
    events: EventSender,
    /// Of the newest command read. An error that ends the session has to carry it, because the
    /// player takes an older one for news from before its last seek.
    generation: u64,
    /// Why there is no session any longer. Commands sent before the player knew get it again.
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

pub(super) fn run(wake: &Wake) {
    let mut session = None;
    let mut opened = None;
    let result = catch_unwind(AssertUnwindSafe(|| serve(wake, &mut session, &mut opened)));
    if result.is_err()
        && let Some(mut opened) = opened
    {
        let detail = "the video worker stopped because of an internal error".to_owned();
        opened.fail(PlaybackError::DecodeFailed { detail });
    }
}

fn serve(wake: &Wake, session: &mut Option<Session>, opened: &mut Option<Opened>) {
    loop {
        // A pipeline wakes us through its bus, which every command posts to.
        while let Some(command) = wake.next(session.is_none()) {
            if let Some(opened) = opened
                && let Command::Seek(SeekRequest { generation, .. }) | Command::Stop(generation) =
                    command
            {
                opened.generation = generation;
            }
            match command {
                Command::Close => {
                    close(wake, session);
                    return;
                }
                Command::Open(opening) => {
                    close(wake, session);
                    let opened = opened.insert(Opened {
                        events: opening.events.clone(),
                        generation: opening.generation,
                        error: None,
                    });
                    match Session::open(*opening) {
                        Ok(new) => {
                            wake.set_bus(Some((new.pipeline.api, new.pipeline.bus.ptr())));
                            *session = Some(new);
                        }
                        Err(error) => opened.fail(error),
                    }
                }
                command => {
                    if let Some(open) = session {
                        if !open.command(command) {
                            close(wake, session);
                        }
                    } else if matches!(command, Command::Play | Command::Seek(_))
                        && let Some(opened) = opened
                        && let Some(error) = opened.error.take()
                    {
                        opened.fail(error);
                    }
                }
            }
        }
        if let Some(open) = session
            && let Err(error) = open.wait()
        {
            close(wake, session);
            if let Some(opened) = opened {
                opened.fail(error);
            }
        }
    }
}

fn close(wake: &Wake, session: &mut Option<Session>) {
    // First, so that no command reaches for the bus while it goes away.
    wake.set_bus(None);
    *session = None;
}

/// Runs on whichever thread posts. Drops what the worker would ignore, which
/// would otherwise wake it many times a second. `data` is the pipeline.
pub(super) unsafe extern "C" fn keep_relevant(
    _bus: *mut GstBus,
    message: *mut GstMessage,
    data: *mut c_void,
) -> c_int {
    arrived(message);
    const ALWAYS: GstMessageType = GST_MESSAGE_EOS
        | GST_MESSAGE_ERROR
        | GST_MESSAGE_WARNING
        | GST_MESSAGE_BUFFERING
        | GST_MESSAGE_CLOCK_LOST
        | GST_MESSAGE_APPLICATION
        | GST_MESSAGE_DURATION_CHANGED
        | GST_MESSAGE_LATENCY
        | GST_MESSAGE_ASYNC_DONE
        | GST_MESSAGE_STREAM_START;
    let Some(api) = GstApi::loaded() else {
        return GST_BUS_PASS;
    };
    // SAFETY: the bus lends the message, and a handler that drops one has to
    // release it.
    unsafe {
        let kind = (*message).kind;
        let relevant = kind & ALWAYS != 0
            || kind == GST_MESSAGE_STATE_CHANGED && (*message).src.cast() == data
            || kind == GST_MESSAGE_ELEMENT
                && (api.gst_is_missing_plugin_message)(message) != G_FALSE;
        if relevant {
            return GST_BUS_PASS;
        }
        (api.gst_mini_object_unref)(message.cast());
    }
    GST_BUS_DROP
}

/// A seek that GStreamer has not finished.
struct Running {
    /// `None` for one the player does not know of: a new speed, or the way back
    /// after the sink for the sound was replaced.
    request: Option<SeekRequest>,
    target: Duration,
    seqnum: u32,
    /// The stream already ended after this seek, as at the very end of a file.
    ended: bool,
}

struct Session {
    pipeline: Pipeline,
    stream: Arc<Stream>,
    allowed: Option<Arc<Allowed>>,
    /// The player knows what this input is.
    ready: bool,
    /// Reset to the start without a picture, until the next command.
    stopped: bool,
    playing: bool,
    buffering: bool,
    live: bool,
    /// A state change failed, and the message that says why has to follow.
    failed: bool,
    volume: f32,
    muted: bool,
    speed: f32,
    /// The speed GStreamer plays at. Only a seek changes it.
    applied_speed: f32,
    running: Option<Running>,
    next: Option<SeekRequest>,
    return_to: Option<Duration>,
    /// Descriptions of formats nothing installed can decode.
    missing: Vec<String>,
    reported: (Option<Duration>, bool),
}

impl Session {
    fn open(opening: Opening) -> Result<Self, PlaybackError> {
        let api = GstApi::load()?;
        let allowed = opening
            .strict_licenses
            .then(|| Arc::new(Allowed::collect(api)));
        let stream = Arc::new(Stream::new(
            api,
            opening.source,
            opening.events,
            opening.generation,
        ));
        let pipeline = Pipeline::build(api, &opening.input, &stream, allowed.as_ref())?;
        let mut session = Self {
            pipeline,
            stream,
            allowed,
            ready: false,
            stopped: false,
            playing: false,
            buffering: false,
            live: false,
            failed: false,
            volume: opening.volume,
            muted: opening.muted,
            speed: opening.speed,
            applied_speed: 1.0,
            running: None,
            next: None,
            return_to: None,
            missing: Vec::new(),
            reported: (None, false),
        };
        session.pipeline.set_volume(session.volume, session.muted);
        session.start();
        Ok(session)
    }

    /// Returns `false` when the input is not needed any longer.
    fn command(&mut self, command: Command) -> bool {
        match command {
            Command::Play => {
                self.playing = true;
                if self.stopped {
                    self.start();
                } else {
                    self.settle();
                }
                if self.buffering {
                    self.send_buffering();
                }
            }
            Command::Pause => {
                self.playing = false;
                if self.pipeline.state().1 == GST_STATE_PLAYING {
                    self.change_state(GST_STATE_PAUSED);
                    self.stream.send_clock(self.pipeline.playbin.ptr());
                }
            }
            Command::Stop(_) if !self.ready => return false,
            Command::Stop(generation) => {
                self.pipeline.set_state(GST_STATE_READY);
                // Nothing that happened before may end or move the next start.
                self.pipeline.forget_messages();
                self.stream.restart(generation);
                self.stopped = true;
                self.playing = false;
                self.buffering = false;
                self.applied_speed = 1.0;
                self.running = None;
                self.next = None;
                self.return_to = None;
            }
            Command::Seek(request) => {
                self.next = Some(request);
                self.return_to = None;
                if self.stopped {
                    self.start();
                } else if self.ready {
                    // Without waiting for data that a stalled server owes.
                    self.start_next_seek();
                }
            }
            Command::SetVolume(volume) => {
                self.volume = volume;
                self.pipeline.set_volume(volume, self.muted);
            }
            Command::SetMuted(muted) => {
                self.muted = muted;
                self.pipeline.set_volume(self.volume, muted);
            }
            Command::SetSpeed(speed) => {
                self.speed = speed;
                if !self.stopped {
                    self.settle();
                }
            }
            Command::Open(_) | Command::Close => {}
        }
        true
    }

    fn start(&mut self) {
        self.stopped = false;
        self.change_state(GST_STATE_PAUSED);
        self.settle();
    }

    fn change_state(&mut self, state: GstState) {
        self.failed |= self.pipeline.set_state(state) == GST_STATE_CHANGE_FAILURE;
    }

    /// Sleeps until the next message and handles it. An error ends the session.
    fn wait(&mut self) -> Result<(), PlaybackError> {
        let api = self.pipeline.api;
        let timeout = match self.pipeline.lost.next() {
            Lost::Error(message) => return self.handle(&message),
            // It takes `decodebin` a moment, and nothing tells us when it is done.
            Lost::Undecided => 1_000_000,
            Lost::None if self.failed => 0,
            Lost::None => GST_CLOCK_TIME_NONE,
        };
        // SAFETY: we hold the bus, and get our own reference to the message.
        let message = unsafe { (api.gst_bus_timed_pop)(self.pipeline.bus.ptr(), timeout) };
        if !message.is_null() {
            return self.handle(&Message(api, message));
        }
        if !self.failed || timeout != 0 {
            return Ok(());
        }
        Err(PlaybackError::OpenFailed {
            detail: "the pipeline could not change its state".to_owned(),
        })
    }

    /// Goes on with whatever had to wait for the last seek or state change, if
    /// that is done by now. Safe to call at any time.
    fn settle(&mut self) {
        let (result, state) = self.pipeline.state();
        if matches!(result, GST_STATE_CHANGE_ASYNC | GST_STATE_CHANGE_FAILURE)
            || state < GST_STATE_PAUSED
        {
            return;
        }
        // Such a source has no data while paused, and never says it is prepared.
        self.live = result == GST_STATE_CHANGE_NO_PREROLL;
        if let Some(done) = self.running.take() {
            self.stream.arrived();
            self.finish(done);
        }
        if self.start_next_seek() {
            return;
        }
        if !self.ready {
            self.report_ready();
        }
        if self.playing && !self.buffering && state != GST_STATE_PLAYING {
            self.change_state(GST_STATE_PLAYING);
        }
    }

    fn position(&self) -> Option<Duration> {
        query_position(self.pipeline.api, self.pipeline.playbin.ptr())
    }

    fn finish(&self, done: Running) {
        match done.request {
            Some(request) => self.stream.send(BackendEvent::SeekComplete {
                generation: request.generation,
                position: self.position().unwrap_or(done.target),
            }),
            None => self.stream.send_clock(self.pipeline.playbin.ptr()),
        }
        if done.ended {
            let generation = self.stream.generation();
            self.stream.send(BackendEvent::EndOfStream { generation });
        }
    }

    /// Starts the seek that is due, one at a time. Returns whether one runs.
    fn start_next_seek(&mut self) -> bool {
        if self.running.is_some() {
            return true;
        }
        if let Some(request) = self.next.take() {
            if self.seek(request.target, Some(request)) {
                return true;
            }
            // The player waits for an answer, and playback goes on where it is.
            let target = request.target;
            self.stream.restart(request.generation);
            self.warn(PlaybackError::InvalidSeek { target });
            self.finish(Running {
                request: Some(request),
                target,
                seqnum: 0,
                ended: false,
            });
        }
        if let Some(target) = self.return_to.take()
            && self.seek(target, None)
        {
            return true;
        }
        if self.applied_speed != self.speed {
            if self.seek(self.position().unwrap_or_default(), None) {
                return true;
            }
            self.applied_speed = self.speed;
            self.warn(PlaybackError::Unsupported {
                reason: "this input cannot be played at another speed".to_owned(),
            });
        }
        false
    }

    fn seek(&mut self, target: Duration, request: Option<SeekRequest>) -> bool {
        let api = self.pipeline.api;
        let generation = request.map_or_else(|| self.stream.generation(), |r| r.generation);
        self.stream.expect(generation);
        // SAFETY: the pipeline takes over the event.
        let (sent, seqnum) = unsafe {
            let event = (api.gst_event_new_seek)(
                f64::from(self.speed),
                GST_FORMAT_TIME,
                GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE,
                GST_SEEK_TYPE_SET,
                i64::try_from(target.as_nanos()).unwrap_or(i64::MAX),
                GST_SEEK_TYPE_NONE,
                -1,
            );
            if event.is_null() {
                return false;
            }
            let seqnum = (api.gst_event_get_seqnum)(event);
            let playbin = self.pipeline.playbin.ptr();
            ((api.gst_element_send_event)(playbin, event), seqnum)
        };
        if sent == G_FALSE {
            return false;
        }
        self.applied_speed = self.speed;
        self.running = Some(Running {
            request,
            target,
            seqnum,
            ended: false,
        });
        true
    }

    /// The generation of the newest seek, which news about the whole input belongs to.
    fn newest(&self) -> u64 {
        let running = self.running.as_ref().and_then(|running| running.request);
        self.next
            .or(running)
            .map_or_else(|| self.stream.generation(), |request| request.generation)
    }

    fn warn(&self, error: PlaybackError) {
        let generation = self.newest();
        self.stream
            .send(BackendEvent::Warning { generation, error });
    }

    fn send_buffering(&self) {
        self.stream.send(BackendEvent::Buffering {
            generation: self.newest(),
            active: self.buffering,
        });
    }

    /// Duration, and whether there is sound.
    fn streams(&self) -> (Option<Duration>, bool) {
        (
            self.pipeline.duration(),
            self.pipeline.stream_counts().0 > 0,
        )
    }

    fn report_ready(&mut self) {
        self.ready = true;
        self.reported = self.streams();
        let (duration, has_audio) = self.reported;
        self.stream.send(BackendEvent::Ready {
            generation: self.stream.generation(),
            meta: BackendMeta {
                duration,
                video_size: self.stream.size(),
                has_audio,
            },
        });
        if let Err(reason) = &self.pipeline.audio_sink
            && has_audio
        {
            self.report_silence(reason.clone());
        }
        if self.buffering {
            self.send_buffering();
        }
    }

    fn report_silence(&self, detail: String) {
        let generation = self.newest();
        self.stream
            .send(BackendEvent::AudioUnavailable { generation, detail });
    }

    fn missing_formats(&self) -> PlaybackError {
        let mut detail = self.missing.join(", ");
        if self.allowed.as_ref().is_some_and(|a| a.refused_any()) {
            detail.push_str(" (strict license mode left out a decoder)");
        }
        PlaybackError::UnsupportedFormat { detail }
    }

    fn handle(&mut self, message: &Message) -> Result<(), PlaybackError> {
        let Message(api, message) = *message;
        // SAFETY: `message` is valid for as long as its owner is borrowed.
        let (kind, src, seqnum) = unsafe { ((*message).kind, (*message).src, (*message).seqnum) };
        match kind {
            GST_MESSAGE_ASYNC_DONE => self.settle(),
            GST_MESSAGE_STATE_CHANGED => {
                let (mut old, mut new, mut pending) = (0, 0, 0);
                // SAFETY: the message is of this kind.
                unsafe {
                    (api.gst_message_parse_state_changed)(
                        message,
                        &mut old,
                        &mut new,
                        &mut pending,
                    );
                }
                self.settle();
                if new == GST_STATE_PLAYING {
                    self.stream.send_clock(self.pipeline.playbin.ptr());
                }
            }
            GST_MESSAGE_EOS => self.on_end(seqnum),
            GST_MESSAGE_BUFFERING => {
                let mut percent = 100;
                // SAFETY: the message is of this kind.
                unsafe { (api.gst_message_parse_buffering)(message, &mut percent) };
                self.on_buffering(percent < 100);
            }
            GST_MESSAGE_DURATION_CHANGED | GST_MESSAGE_STREAM_START if self.ready => {
                let streams = self.streams();
                if streams != self.reported {
                    self.reported = streams;
                    self.stream.send(BackendEvent::Streams {
                        generation: self.newest(),
                        duration: streams.0,
                        has_audio: streams.1,
                    });
                }
            }
            GST_MESSAGE_LATENCY => {
                // SAFETY: a pipeline is a bin, and we hold it.
                unsafe { (api.gst_bin_recalculate_latency)(self.pipeline.playbin.ptr()) };
            }
            GST_MESSAGE_CLOCK_LOST if self.playing => {
                // Starting again selects another clock.
                self.change_state(GST_STATE_PAUSED);
                self.settle();
            }
            GST_MESSAGE_ELEMENT => {
                // SAFETY: the message is about a missing plugin, and the text ours.
                let name = unsafe {
                    owned_str(
                        api,
                        (api.gst_missing_plugin_message_get_description)(message),
                    )
                };
                let name = name.unwrap_or_else(|| "unknown format".to_owned());
                if !self.missing.contains(&name) {
                    self.missing.push(name);
                    self.warn(self.missing_formats());
                }
            }
            GST_MESSAGE_ERROR => return self.on_error(error_text(api, message, false), src),
            // An automatic sink that finds no device plays to nobody and warns.
            GST_MESSAGE_WARNING if self.pipeline.is_audio_sink(src) => {
                self.report_silence(error_text(api, message, true));
            }
            _ => {}
        }
        Ok(())
    }

    fn on_end(&mut self, seqnum: u32) {
        match &mut self.running {
            None => {
                let generation = self.stream.generation();
                self.stream.send(BackendEvent::EndOfStream { generation });
            }
            Some(running) if running.seqnum == seqnum => {
                running.ended = true;
                self.settle();
            }
            // The end that playback reached before the seek.
            Some(_) => {}
        }
    }

    fn on_buffering(&mut self, active: bool) {
        // Waiting would not help a live source, which sends at its own speed.
        if self.live || self.stopped || active == self.buffering {
            return;
        }
        self.buffering = active;
        if self.ready {
            self.send_buffering();
        }
        if !active {
            self.settle();
        } else if self.pipeline.state().1 == GST_STATE_PLAYING {
            self.change_state(GST_STATE_PAUSED);
        }
    }

    fn on_error(&mut self, detail: String, src: *mut GstObject) -> Result<(), PlaybackError> {
        if self.pipeline.is_audio_sink(src) {
            let position = self.position();
            self.pipeline.silence(&detail)?;
            if self.ready {
                self.report_silence(detail);
            }
            // The player still waits for a seek that was running.
            if let Some(running) = self.running.take() {
                self.next = self.next.or(running.request);
            }
            self.return_to = position.filter(|at| self.next.is_none() && !at.is_zero());
            self.applied_speed = 1.0;
            self.failed = false;
            self.buffering = false;
            self.start();
            return Ok(());
        }
        Err(if !self.ready && !self.missing.is_empty() {
            self.missing_formats()
        } else if self.ready {
            PlaybackError::DecodeFailed { detail }
        } else {
            PlaybackError::OpenFailed { detail }
        })
    }
}

fn error_text(api: &GstApi, message: *mut GstMessage, warning: bool) -> String {
    let (mut err, mut debug) = (ptr::null_mut(), ptr::null_mut());
    let parse = if warning {
        api.gst_message_parse_warning
    } else {
        api.gst_message_parse_error
    };
    // SAFETY: the message is of the kind the caller says. Both results are ours
    // to free.
    unsafe {
        parse(message, &mut err, &mut debug);
        (api.g_free)(debug.cast());
    }
    take_gerror(api, err)
}
