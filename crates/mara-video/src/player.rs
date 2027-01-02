//! Reactive video player handle, state machine, clock, and event loop bridge.
//!
//! # State transitions
//!
//! | State | `open` | `play` | `pause` | `toggle_play` | `stop` | `seek(t)` | `Ready` | `Buffering(true)` | `Buffering(false)` | `EndOfStream` | `Error` |
//! | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
//! | `Idle` | `Loading` | no-op | no-op | no-op | `Idle` | no-op | ignore | ignore | ignore | ignore | `Error` |
//! | `Loading` | `Loading` | want play | want pause | flip want | `Idle` | queue `t` | `Ready`/`Playing` | ignore | ignore | ignore | `Error` |
//! | `Ready` | `Loading` | `Playing` | no-op | `Playing` | `Ready` (0) | seek (`Ready`) | ignore | `Buffering` (pause) | ignore | ignore | `Error` |
//! | `Playing` | `Loading` | no-op | `Paused` | `Paused` | `Ready` (0) | seek (`Playing`) | ignore | `Buffering` (play) | ignore | loop / `Ended` | `Error` |
//! | `Paused` | `Loading` | `Playing` | no-op | `Playing` | `Ready` (0) | seek (`Paused`) | ignore | `Buffering` (pause) | ignore | ignore | `Error` |
//! | `Buffering` | `Loading` | want play | `Paused` | `Paused` | `Ready` (0) | seek (keep want) | ignore | ignore | `Playing` / `Paused` | loop / `Ended` | `Error` |
//! | `Ended` | `Loading` | seek 0 + `Playing` | no-op | seek 0 + `Playing` | `Ready` (0) | seek (`Paused`) | ignore | ignore | ignore | ignore | `Error` |
//! | `Error` | `Loading` | no-op | no-op | no-op | `Idle` | no-op | ignore | ignore | ignore | ignore | `Error` |
//!
//! # Re-entrancy
//! Every public method updates plain fields under a short `RefCell` borrow,
//! drops the borrow, and only then updates signals, touches [`VideoSource`],
//! disposes scopes, or calls/drops the backend. Effects triggered by signal
//! writes may safely call any player method, close the player, drop the last
//! handle, or dispose the owning scope.

use std::cell::RefCell;
use std::fmt;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use mara_reactive::{Memo, Receiver, Scope, Signal, batch, channel};
use mara_scene::VideoSource;

use crate::backend::{
    BackendEvent, ClockSource, EventSender, FrameSlot, PlaybackBackend, SeekRequest, SystemClock,
    UiMsg, create_platform_backend,
};
use crate::types::{MediaInput, PlaybackError, PlaybackState};

/// Fixed interval for periodic `position` updates while playing and visible.
pub(crate) const POSITION_INTERVAL: Duration = Duration::from_millis(100);
/// Frames older than the clock by more than this are dropped.
const DEFAULT_LATE_THRESHOLD: Duration = Duration::from_millis(40);
/// Force at least one frame through after this long without a shown frame so a
/// slow decoder never freezes the picture indefinitely.
const LATE_STARVE_LIMIT: Duration = Duration::from_millis(250);
const MIN_SPEED: f32 = 0.25;
const MAX_SPEED: f32 = 4.0;

#[derive(Clone, Copy)]
struct PlayerSignals {
    state: Signal<PlaybackState>,
    duration: Signal<Option<Duration>>,
    position: Signal<Duration>,
    volume: Signal<f32>,
    muted: Signal<bool>,
    looping: Signal<bool>,
    speed: Signal<f32>,
    ended: Memo<bool>,
    buffering: Memo<bool>,
    error: Signal<Option<PlaybackError>>,
    video_size: Signal<Option<(u32, u32)>>,
    has_audio: Signal<bool>,
}

impl PlayerSignals {
    fn new(cx: Scope) -> Self {
        let state = cx.signal(PlaybackState::Idle);
        let duration = cx.signal(None);
        let position = cx.signal(Duration::ZERO);
        let volume = cx.signal(1.0);
        let muted = cx.signal(false);
        let looping = cx.signal(false);
        let speed = cx.signal(1.0);
        let ended = cx.memo(move || state.get() == PlaybackState::Ended);
        let buffering = cx.memo(move || state.get() == PlaybackState::Buffering);
        let error = cx.signal(None);
        let video_size = cx.signal(None);
        let has_audio = cx.signal(false);
        Self {
            state,
            duration,
            position,
            volume,
            muted,
            looping,
            speed,
            ended,
            buffering,
            error,
            video_size,
            has_audio,
        }
    }
}

enum BackendCmd {
    Open {
        input: MediaInput,
        generation: u64,
        source: VideoSource,
        events: EventSender,
        volume: f32,
        muted: bool,
        speed: f32,
    },
    Play,
    Pause,
    Stop(u64),
    Seek(SeekRequest),
    SetVolume(f32),
    SetMuted(bool),
    SetSpeed(f32),
}

#[derive(Default)]
struct Actions {
    state: Option<PlaybackState>,
    duration: Option<Option<Duration>>,
    position: Option<Duration>,
    volume: Option<f32>,
    muted: Option<bool>,
    looping: Option<bool>,
    speed: Option<f32>,
    error: Option<Option<PlaybackError>>,
    video_size: Option<Option<(u32, u32)>>,
    has_audio: Option<bool>,

    source_clear: bool,
    source_rewind: bool,
    source_frame: Option<mara_scene::VideoFrame>,

    backend_cmds: Vec<BackendCmd>,
    cmd_gen: u64,
    drop_backend: Option<Box<dyn PlaybackBackend>>,

    dispose_scopes: Vec<Scope>,
    start_session: Option<(Scope, Receiver<UiMsg>, Arc<FrameSlot>)>,
    start_ticker: Option<Scope>,
}

impl Actions {
    fn has_signal_updates(&self) -> bool {
        self.state.is_some()
            || self.duration.is_some()
            || self.position.is_some()
            || self.volume.is_some()
            || self.muted.is_some()
            || self.looping.is_some()
            || self.speed.is_some()
            || self.error.is_some()
            || self.video_size.is_some()
            || self.has_audio.is_some()
    }
}

struct PlayerCore {
    owner: Scope,
    clock: Box<dyn ClockSource>,

    state: PlaybackState,
    duration: Option<Duration>,
    volume: f32,
    muted: bool,
    looping: bool,
    speed: f32,
    has_audio: bool,
    desired_playing: bool,

    generation: u64,
    seek_in_flight: Option<(u64, Duration)>,
    pending_seek: Option<Duration>,

    anchor_pos: Duration,
    anchor_time: Option<Duration>,
    last_emitted_pos: Duration,

    /// A picture of this media reached an element on screen. Until then an
    /// unwatched source is a music file or a player without an element, not a
    /// hidden video.
    seen: bool,
    visible: bool,
    has_opened: bool,
    strict_licenses: bool,
    closed: bool,
    late_threshold: Duration,
    last_shown_at: Option<Duration>,

    event_scope: Option<Scope>,
    tick_scope: Option<Scope>,

    #[cfg(test)]
    late_dropped: u64,
    #[cfg(test)]
    stale_dropped: u64,
}

impl PlayerCore {
    fn new(owner: Scope, clock: Box<dyn ClockSource>) -> Self {
        Self {
            owner,
            clock,
            state: PlaybackState::Idle,
            duration: None,
            volume: 1.0,
            muted: false,
            looping: false,
            speed: 1.0,
            has_audio: false,
            desired_playing: false,
            generation: 0,
            seek_in_flight: None,
            pending_seek: None,
            anchor_pos: Duration::ZERO,
            anchor_time: None,
            last_emitted_pos: Duration::ZERO,
            seen: false,
            visible: true,
            has_opened: false,
            strict_licenses: false,
            closed: false,
            late_threshold: DEFAULT_LATE_THRESHOLD,
            last_shown_at: None,
            event_scope: None,
            tick_scope: None,
            #[cfg(test)]
            late_dropped: 0,
            #[cfg(test)]
            stale_dropped: 0,
        }
    }

    fn set_state(&mut self, next: PlaybackState, out: &mut Actions) {
        if self.state != next {
            self.state = next;
            out.state = Some(next);
        }
    }

    fn emit_position(&mut self, pos: Duration, out: &mut Actions) {
        let clamped = self.clamp_position(pos);
        if self.last_emitted_pos != clamped {
            self.last_emitted_pos = clamped;
            out.position = Some(clamped);
        }
    }

    fn clamp_position(&self, pos: Duration) -> Duration {
        match self.duration {
            Some(dur) if pos > dur => dur,
            _ => pos,
        }
    }

    fn current_position(&self, now: Duration) -> Duration {
        let raw = match self.anchor_time {
            Some(start) if now >= start => {
                let elapsed = (now - start).mul_f64(f64::from(self.speed));
                self.anchor_pos.saturating_add(elapsed)
            }
            _ => self.anchor_pos,
        };
        self.clamp_position(raw)
    }

    fn reanchor(&mut self, pos: Duration, now: Duration, running: bool) {
        self.anchor_pos = self.clamp_position(pos);
        self.anchor_time = running.then_some(now);
    }

    fn sync_ticker(&mut self, out: &mut Actions) {
        let should_tick = !self.closed
            && self.state == PlaybackState::Playing
            && self.visible
            && self.seek_in_flight.is_none();
        if should_tick && self.tick_scope.is_none() {
            let scope = self.owner.child_scope();
            self.tick_scope = Some(scope);
            out.start_ticker = Some(scope);
        } else if !should_tick && let Some(scope) = self.tick_scope.take() {
            out.dispose_scopes.push(scope);
        }
    }

    fn reset_media(&mut self, out: &mut Actions) {
        self.duration = None;
        self.has_audio = false;
        self.desired_playing = false;
        self.seek_in_flight = None;
        self.pending_seek = None;
        self.anchor_pos = Duration::ZERO;
        self.anchor_time = None;
        self.last_shown_at = None;
        out.duration = Some(None);
        out.video_size = Some(None);
        out.has_audio = Some(false);
        out.source_clear = true;
        self.emit_position(Duration::ZERO, out);
    }

    fn begin_open(
        &mut self,
        input: MediaInput,
        source: VideoSource,
        events: EventSender,
        rx: Receiver<UiMsg>,
        frame_slot: Arc<FrameSlot>,
    ) -> Actions {
        let mut out = Actions::default();
        if let Some(old) = self.event_scope.take() {
            out.dispose_scopes.push(old);
        }
        if let Some(old) = self.tick_scope.take() {
            out.dispose_scopes.push(old);
        }
        self.has_opened = true;
        self.generation += 1;
        self.seen = false;
        self.visible = true;
        self.reset_media(&mut out);
        out.error = Some(None);
        self.set_state(PlaybackState::Loading, &mut out);

        let session_scope = self.owner.child_scope();
        self.event_scope = Some(session_scope);
        out.cmd_gen = self.generation;
        out.start_session = Some((session_scope, rx, frame_slot));
        out.backend_cmds.push(BackendCmd::Open {
            input,
            generation: self.generation,
            source,
            events,
            volume: self.volume,
            muted: self.muted,
            speed: self.speed,
        });
        out
    }

    fn fail(&mut self, err: PlaybackError, out: &mut Actions) {
        let now = self.clock.now();
        let pos = self.current_position(now);
        self.reanchor(pos, now, false);
        self.desired_playing = false;
        self.seek_in_flight = None;
        self.pending_seek = None;
        if self.state == PlaybackState::Playing || self.state == PlaybackState::Buffering {
            out.backend_cmds.push(BackendCmd::Pause);
        }
        out.error = Some(Some(err));
        self.set_state(PlaybackState::Error, out);
        self.sync_ticker(out);
    }

    fn dispatch_seek(&mut self, target: Duration, out: &mut Actions) {
        if self.seek_in_flight.is_some() {
            self.pending_seek = Some(target);
            return;
        }
        let req = SeekRequest {
            generation: self.generation,
            target,
        };
        self.seek_in_flight = Some((req.generation, target));
        self.pending_seek = None;
        // Pictures of the seek before this one may have arrived since.
        out.source_rewind = true;
        out.backend_cmds.push(BackendCmd::Seek(req));
        self.sync_ticker(out);
    }

    fn play(&mut self) -> Actions {
        let mut out = Actions::default();
        if self.closed {
            return out;
        }
        match self.state {
            PlaybackState::Loading => {
                self.desired_playing = true;
            }
            PlaybackState::Buffering => {
                self.desired_playing = true;
            }
            PlaybackState::Ready | PlaybackState::Paused => {
                let now = self.clock.now();
                let pos = self.anchor_pos;
                self.desired_playing = true;
                self.last_shown_at = None;
                self.reanchor(pos, now, self.seek_in_flight.is_none());
                out.cmd_gen = self.generation;
                out.backend_cmds.push(BackendCmd::Play);
                self.set_state(PlaybackState::Playing, &mut out);
                self.sync_ticker(&mut out);
            }
            PlaybackState::Ended => {
                let now = self.clock.now();
                self.generation += 1;
                self.desired_playing = true;
                self.last_shown_at = None;
                out.cmd_gen = self.generation;
                self.reanchor(Duration::ZERO, now, false);
                self.emit_position(Duration::ZERO, &mut out);
                self.dispatch_seek(Duration::ZERO, &mut out);
                out.backend_cmds.push(BackendCmd::Play);
                self.set_state(PlaybackState::Playing, &mut out);
                self.sync_ticker(&mut out);
            }
            PlaybackState::Idle | PlaybackState::Playing | PlaybackState::Error => {}
        }
        out
    }

    fn pause(&mut self) -> Actions {
        let mut out = Actions::default();
        if self.closed {
            return out;
        }
        match self.state {
            PlaybackState::Loading => {
                self.desired_playing = false;
            }
            PlaybackState::Playing | PlaybackState::Buffering => {
                let now = self.clock.now();
                let pos = self.current_position(now);
                self.desired_playing = false;
                self.reanchor(pos, now, false);
                out.backend_cmds.push(BackendCmd::Pause);
                self.emit_position(pos, &mut out);
                self.set_state(PlaybackState::Paused, &mut out);
                self.sync_ticker(&mut out);
            }
            PlaybackState::Idle
            | PlaybackState::Ready
            | PlaybackState::Paused
            | PlaybackState::Ended
            | PlaybackState::Error => {}
        }
        out
    }

    fn toggle_play(&mut self) -> Actions {
        match self.state {
            PlaybackState::Loading => {
                self.desired_playing = !self.desired_playing;
                Actions::default()
            }
            PlaybackState::Playing | PlaybackState::Buffering => self.pause(),
            PlaybackState::Ready | PlaybackState::Paused | PlaybackState::Ended => self.play(),
            PlaybackState::Idle | PlaybackState::Error => Actions::default(),
        }
    }

    fn stop(&mut self) -> Actions {
        let mut out = Actions::default();
        if self.closed {
            return out;
        }
        match self.state {
            PlaybackState::Idle | PlaybackState::Loading | PlaybackState::Error => {
                self.generation += 1;
                if let Some(old) = self.event_scope.take() {
                    out.dispose_scopes.push(old);
                }
                self.reset_media(&mut out);
                out.backend_cmds.push(BackendCmd::Stop(self.generation));
                self.set_state(PlaybackState::Idle, &mut out);
            }
            PlaybackState::Ready
            | PlaybackState::Playing
            | PlaybackState::Paused
            | PlaybackState::Buffering
            | PlaybackState::Ended => {
                self.generation += 1;
                self.desired_playing = false;
                self.seek_in_flight = None;
                self.pending_seek = None;
                self.anchor_pos = Duration::ZERO;
                self.anchor_time = None;
                self.last_shown_at = None;
                out.source_clear = true;
                out.backend_cmds.push(BackendCmd::Stop(self.generation));
                self.emit_position(Duration::ZERO, &mut out);
                self.set_state(PlaybackState::Ready, &mut out);
            }
        }
        self.sync_ticker(&mut out);
        out
    }

    fn seek(&mut self, target: Duration) -> Actions {
        let mut out = Actions::default();
        if self.closed {
            return out;
        }
        match self.state {
            PlaybackState::Idle | PlaybackState::Error => return out,
            PlaybackState::Loading => {
                self.pending_seek = Some(target);
                self.emit_position(target, &mut out);
                return out;
            }
            PlaybackState::Ready
            | PlaybackState::Playing
            | PlaybackState::Paused
            | PlaybackState::Buffering
            | PlaybackState::Ended => {}
        }
        let target = self.clamp_position(target);
        let now = self.clock.now();
        self.generation += 1;
        self.last_shown_at = None;
        out.source_rewind = true;
        self.reanchor(target, now, false);
        if self.state == PlaybackState::Ended {
            self.desired_playing = false;
            self.set_state(PlaybackState::Paused, &mut out);
        }
        self.emit_position(target, &mut out);
        out.cmd_gen = self.generation;
        self.dispatch_seek(target, &mut out);
        out
    }

    fn set_volume(&mut self, volume: f32) -> Actions {
        let mut out = Actions::default();
        if self.closed || !volume.is_finite() {
            return out;
        }
        let clamped = volume.clamp(0.0, 1.0);
        if self.volume != clamped {
            self.volume = clamped;
            out.volume = Some(clamped);
            out.backend_cmds.push(BackendCmd::SetVolume(clamped));
        }
        out
    }

    fn set_muted(&mut self, muted: bool) -> Actions {
        let mut out = Actions::default();
        if self.closed || self.muted == muted {
            return out;
        }
        self.muted = muted;
        out.muted = Some(muted);
        out.backend_cmds.push(BackendCmd::SetMuted(muted));
        out
    }

    fn set_looping(&mut self, looping: bool) -> Actions {
        let mut out = Actions::default();
        if self.closed || self.looping == looping {
            return out;
        }
        self.looping = looping;
        out.looping = Some(looping);
        out
    }

    fn set_speed(&mut self, speed: f32) -> Actions {
        let mut out = Actions::default();
        if self.closed || !speed.is_finite() || speed <= 0.0 {
            return out;
        }
        let clamped = speed.clamp(MIN_SPEED, MAX_SPEED);
        if self.speed == clamped {
            return out;
        }
        let now = self.clock.now();
        let pos = self.current_position(now);
        self.speed = clamped;
        if self.state == PlaybackState::Playing && self.seek_in_flight.is_none() {
            self.reanchor(pos, now, true);
        }
        out.speed = Some(clamped);
        out.backend_cmds.push(BackendCmd::SetSpeed(clamped));
        out
    }

    fn handle_frame(
        &mut self,
        pts: Duration,
        frame: mara_scene::VideoFrame,
        now: Duration,
        source_visible: bool,
        out: &mut Actions,
    ) {
        self.seen |= source_visible;
        if self.state == PlaybackState::Playing && self.seek_in_flight.is_none() {
            let clock = self.current_position(now);
            let is_late = pts.saturating_add(self.late_threshold) < clock;
            let starved = self
                .last_shown_at
                .is_none_or(|t| now.saturating_sub(t) >= LATE_STARVE_LIMIT);
            if is_late && !starved {
                #[cfg(test)]
                {
                    self.late_dropped += 1;
                }
                return;
            }
            self.last_shown_at = Some(now);
        }
        out.source_frame = Some(frame.with_timestamp(pts));
    }

    fn handle_event(
        &mut self,
        event: BackendEvent,
        now: Duration,
        source_visible: bool,
        out: &mut Actions,
    ) {
        if self.closed {
            return;
        }
        if source_visible && !self.visible {
            self.visible = true;
            if self.state == PlaybackState::Playing && self.seek_in_flight.is_none() {
                self.emit_position(self.current_position(now), out);
            }
            self.sync_ticker(out);
        }
        // SeekComplete matches the in-flight seek generation, which may lag
        // `self.generation` when newer seeks were coalesced while it ran.
        if let BackendEvent::SeekComplete {
            generation,
            position,
        } = event
        {
            let Some((in_flight_gen, _)) = self.seek_in_flight else {
                return;
            };
            if generation != in_flight_gen {
                return;
            }
            self.seek_in_flight = None;
            if let Some(next_target) = self.pending_seek.take() {
                self.dispatch_seek(next_target, out);
                return;
            }
            let running = self.state == PlaybackState::Playing;
            self.reanchor(position, now, running);
            self.emit_position(position, out);
            self.sync_ticker(out);
            return;
        }
        // News of a running seek count although a newer seek waits. Its picture is the only one
        // while paused, and after an error that seek is never done. Only the time is out of date.
        let of_running_seek = !matches!(
            event,
            BackendEvent::Clock { .. } | BackendEvent::EndOfStream { .. }
        ) && self
            .seek_in_flight
            .is_some_and(|(generation, _)| generation == event.generation());
        if event.generation() != self.generation && !of_running_seek {
            #[cfg(test)]
            if matches!(event, BackendEvent::Frame { .. }) {
                self.stale_dropped += 1;
            }
            return;
        }
        match event {
            BackendEvent::Ready { meta, .. } => {
                if self.state != PlaybackState::Loading {
                    return;
                }
                self.duration = meta.duration;
                self.has_audio = meta.has_audio;
                out.duration = Some(meta.duration);
                out.has_audio = Some(meta.has_audio);
                if meta.video_size.is_some() {
                    out.video_size = Some(meta.video_size);
                }

                let pending_seek = self.pending_seek.take().map(|t| self.clamp_position(t));
                let start_pos = pending_seek.unwrap_or(Duration::ZERO);
                self.reanchor(
                    start_pos,
                    now,
                    self.desired_playing && pending_seek.is_none(),
                );
                self.emit_position(start_pos, out);

                if let Some(target) = pending_seek {
                    self.generation += 1;
                    self.dispatch_seek(target, out);
                }
                if self.desired_playing {
                    out.backend_cmds.push(BackendCmd::Play);
                    self.set_state(PlaybackState::Playing, out);
                } else {
                    self.set_state(PlaybackState::Ready, out);
                }
                self.sync_ticker(out);
            }
            BackendEvent::VideoSize { size, .. } => {
                out.video_size = Some(Some(size));
            }
            BackendEvent::Streams {
                duration,
                has_audio,
                ..
            } => {
                self.duration = duration;
                self.has_audio = has_audio;
                out.duration = Some(duration);
                out.has_audio = Some(has_audio);
            }
            BackendEvent::Frame { pts, frame, .. } => {
                self.handle_frame(pts, frame, now, source_visible, out);
            }
            BackendEvent::Clock { position, .. } => {
                let running = self.state == PlaybackState::Playing && self.seek_in_flight.is_none();
                self.reanchor(position, now, running);
            }
            BackendEvent::SeekComplete { .. } => unreachable!(),
            BackendEvent::Buffering { active, .. } => match (self.state, active) {
                (PlaybackState::Playing, true) => {
                    let pos = self.current_position(now);
                    self.desired_playing = true;
                    self.reanchor(pos, now, false);
                    self.emit_position(pos, out);
                    self.set_state(PlaybackState::Buffering, out);
                    self.sync_ticker(out);
                }
                (PlaybackState::Ready | PlaybackState::Paused, true) => {
                    let pos = self.anchor_pos;
                    self.desired_playing = false;
                    self.reanchor(pos, now, false);
                    self.set_state(PlaybackState::Buffering, out);
                    self.sync_ticker(out);
                }
                (PlaybackState::Buffering, false) => {
                    let pos = self.anchor_pos;
                    if self.desired_playing {
                        self.reanchor(pos, now, self.seek_in_flight.is_none());
                        out.backend_cmds.push(BackendCmd::Play);
                        self.set_state(PlaybackState::Playing, out);
                    } else {
                        self.reanchor(pos, now, false);
                        self.set_state(PlaybackState::Paused, out);
                    }
                    self.sync_ticker(out);
                }
                _ => {}
            },
            BackendEvent::AudioUnavailable { detail, .. } => {
                out.error = Some(Some(PlaybackError::AudioUnavailable { detail }));
            }
            BackendEvent::Warning { error, .. } => {
                out.error = Some(Some(error));
            }
            BackendEvent::EndOfStream { .. } => {
                if !matches!(
                    self.state,
                    PlaybackState::Playing | PlaybackState::Buffering
                ) || self.seek_in_flight.is_some()
                {
                    return;
                }
                if self.looping {
                    self.generation += 1;
                    self.desired_playing = true;
                    self.last_shown_at = None;
                    self.reanchor(Duration::ZERO, now, false);
                    self.emit_position(Duration::ZERO, out);
                    self.dispatch_seek(Duration::ZERO, out);
                    self.set_state(PlaybackState::Playing, out);
                    self.sync_ticker(out);
                    return;
                }
                let final_pos = self.duration.unwrap_or_else(|| self.current_position(now));
                self.desired_playing = false;
                self.reanchor(final_pos, now, false);
                out.backend_cmds.push(BackendCmd::Pause);
                self.emit_position(final_pos, out);
                self.set_state(PlaybackState::Ended, out);
                self.sync_ticker(out);
            }
            BackendEvent::Error { error, .. } => self.fail(error, out),
        }
    }

    fn on_tick(&mut self, source_visible: bool) -> Actions {
        let mut out = Actions::default();
        if self.closed || self.state != PlaybackState::Playing || self.seek_in_flight.is_some() {
            return out;
        }
        if !source_visible && self.seen {
            self.visible = false;
            self.sync_ticker(&mut out);
            return out;
        }
        let now = self.clock.now();
        self.emit_position(self.current_position(now), &mut out);
        out
    }

    fn close(&mut self) -> Actions {
        let mut out = Actions::default();
        if self.closed {
            return out;
        }
        self.closed = true;
        self.desired_playing = false;
        self.seek_in_flight = None;
        self.pending_seek = None;
        self.anchor_time = None;
        if let Some(old) = self.event_scope.take() {
            out.dispose_scopes.push(old);
        }
        if let Some(old) = self.tick_scope.take() {
            out.dispose_scopes.push(old);
        }
        out.source_clear = true;
        out
    }
}

struct PlayerInner {
    core: RefCell<PlayerCore>,
    backend: RefCell<Option<Box<dyn PlaybackBackend>>>,
    source: VideoSource,
    signals: PlayerSignals,
}

impl PlayerInner {
    fn apply(self: &Rc<Self>, mut actions: Actions) {
        for scope in actions.dispose_scopes.drain(..) {
            scope.dispose();
        }
        if let Some((session_scope, mut rx, frame_slot)) = actions.start_session.take() {
            let weak = Rc::downgrade(self);
            session_scope.spawn(async move {
                let mut msgs = Vec::new();
                while let Some(first) = rx.recv().await {
                    msgs.clear();
                    msgs.push(first);
                    while let Some(next) = rx.try_recv() {
                        msgs.push(next);
                    }
                    let Some(inner) = weak.upgrade() else {
                        break;
                    };
                    // Apply each message in order so frames, rewinds, and EOS
                    // keep their exact sequence.
                    inner.handle_msgs(&mut msgs, &frame_slot);
                }
                frame_slot.clear();
            });
        }
        if let Some(tick_scope) = actions.start_ticker.take() {
            let weak = Rc::downgrade(self);
            tick_scope.interval(POSITION_INTERVAL, move || {
                if let Some(inner) = weak.upgrade() {
                    let vis = inner.source.is_visible();
                    let actions = inner.core.borrow_mut().on_tick(vis);
                    inner.apply(actions);
                }
            });
        }
        if actions.source_clear {
            self.source.clear();
        }
        if actions.source_rewind {
            self.source.rewind();
        }
        if let Some(frame) = actions.source_frame.take() {
            self.source.push(frame);
        }
        let cmd_gen = actions.cmd_gen;
        let cmd_err = self.run_backend_cmds(actions.backend_cmds.drain(..));
        if let Some(mut backend) = actions.drop_backend.take() {
            backend.close();
            drop(backend);
        }
        if actions.has_signal_updates() {
            let s = self.signals;
            batch(|| {
                if let Some(v) = actions.duration {
                    s.duration.set(v);
                }
                if let Some(v) = actions.video_size {
                    s.video_size.set(v);
                }
                if let Some(v) = actions.has_audio {
                    s.has_audio.set(v);
                }
                if let Some(v) = actions.volume {
                    s.volume.set(v);
                }
                if let Some(v) = actions.muted {
                    s.muted.set(v);
                }
                if let Some(v) = actions.looping {
                    s.looping.set(v);
                }
                if let Some(v) = actions.speed {
                    s.speed.set(v);
                }
                if let Some(v) = actions.position {
                    s.position.set(v);
                }
                if let Some(v) = actions.error {
                    s.error.set(v);
                }
                if let Some(v) = actions.state {
                    s.state.set(v);
                }
            });
        }
        if let Some(err) = cmd_err {
            let fail_actions = {
                let mut core = self.core.borrow_mut();
                if core.generation == cmd_gen && !core.closed {
                    let mut out = Actions::default();
                    core.fail(err, &mut out);
                    Some(out)
                } else {
                    None
                }
            };
            if let Some(fail_actions) = fail_actions {
                self.apply(fail_actions);
            }
        }
    }

    fn run_backend_cmds(&self, cmds: impl Iterator<Item = BackendCmd>) -> Option<PlaybackError> {
        let mut guard = self.backend.borrow_mut();
        let backend = guard.as_mut()?;
        for cmd in cmds {
            let result = match cmd {
                BackendCmd::Open {
                    input,
                    generation,
                    source,
                    events,
                    volume,
                    muted,
                    speed,
                } => {
                    backend.set_volume(volume);
                    backend.set_muted(muted);
                    backend.set_speed(speed);
                    backend.open(&input, generation, source, events)
                }
                BackendCmd::Play => backend.play(),
                BackendCmd::Pause => backend.pause(),
                BackendCmd::Stop(generation) => {
                    backend.stop(generation);
                    Ok(())
                }
                BackendCmd::Seek(req) => backend.seek(req),
                BackendCmd::SetVolume(v) => {
                    backend.set_volume(v);
                    Ok(())
                }
                BackendCmd::SetMuted(m) => {
                    backend.set_muted(m);
                    Ok(())
                }
                BackendCmd::SetSpeed(s) => {
                    backend.set_speed(s);
                    Ok(())
                }
            };
            if let Err(err) = result {
                return Some(err);
            }
        }
        None
    }

    fn handle_msgs(self: &Rc<Self>, msgs: &mut Vec<UiMsg>, frame_slot: &FrameSlot) {
        for msg in msgs.drain(..) {
            let source_visible = self.source.is_visible();
            let actions = {
                let mut core = self.core.borrow_mut();
                let now = core.clock.now();
                let mut out = Actions {
                    cmd_gen: core.generation,
                    ..Actions::default()
                };
                match msg {
                    UiMsg::Event(event) => {
                        core.handle_event(event, now, source_visible, &mut out);
                    }
                    UiMsg::FrameReady => {
                        if let Some((generation, pts, frame)) = frame_slot.take() {
                            core.handle_event(
                                BackendEvent::Frame {
                                    generation,
                                    pts,
                                    frame,
                                },
                                now,
                                source_visible,
                                &mut out,
                            );
                        }
                    }
                }
                out
            };
            self.apply(actions);
        }
    }

    fn close(self: &Rc<Self>) {
        let mut actions = self.core.borrow_mut().close();
        actions.drop_backend = self.backend.borrow_mut().take();
        self.apply(actions);
    }
}

impl Drop for PlayerInner {
    fn drop(&mut self) {
        let actions = self.core.borrow_mut().close();
        for scope in actions.dispose_scopes {
            scope.dispose();
        }
        if let Some(mut backend) = self.backend.borrow_mut().take() {
            backend.close();
            drop(backend);
        }
        if actions.source_clear {
            self.source.clear();
        }
    }
}

/// Handle to a video player owned by a reactive [`Scope`].
///
/// Cloning is cheap and points to the same player. Disposing the owning scope
/// or dropping the last handle closes the player without blocking the UI
/// thread, stops periodic updates, and clears the [`VideoSource`].
///
/// Creating a player loads no library, spawns no task, and starts no thread
/// until [`open`](Self::open) is called.
#[derive(Clone)]
pub struct VideoPlayer {
    inner: Rc<PlayerInner>,
}

impl fmt::Debug for VideoPlayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.inner.core.try_borrow() {
            Ok(core) => f
                .debug_struct("VideoPlayer")
                .field("state", &core.state)
                .field("closed", &core.closed)
                .field("visible", &core.visible)
                .field("source", &self.inner.source)
                .finish(),
            Err(_) => f
                .debug_struct("VideoPlayer")
                .field("source", &self.inner.source)
                .finish_non_exhaustive(),
        }
    }
}

impl VideoPlayer {
    /// Creates an idle player bound to `cx`.
    pub fn new(cx: Scope) -> Self {
        Self::build(cx, None, Box::new(SystemClock::default()))
    }

    #[cfg(test)]
    pub(crate) fn new_with_backend(
        cx: Scope,
        backend: Box<dyn PlaybackBackend>,
        clock: Box<dyn ClockSource>,
    ) -> Self {
        Self::build(cx, Some(backend), clock)
    }

    fn build(
        cx: Scope,
        backend: Option<Box<dyn PlaybackBackend>>,
        clock: Box<dyn ClockSource>,
    ) -> Self {
        let source = VideoSource::new();
        let inner = Rc::new(PlayerInner {
            core: RefCell::new(PlayerCore::new(cx, clock)),
            backend: RefCell::new(backend),
            source,
            signals: PlayerSignals::new(cx),
        });
        let weak: Weak<PlayerInner> = Rc::downgrade(&inner);
        cx.on_cleanup(move || {
            if let Some(inner) = weak.upgrade() {
                inner.close();
            }
        });
        Self { inner }
    }

    /// The frame stream to pass to `mara_ui::video(&player.source())`.
    pub fn source(&self) -> VideoSource {
        self.inner.source.clone()
    }

    /// Opens a media input without blocking the UI thread.
    ///
    /// Returns [`PlaybackError::Unsupported`] on targets without a backend.
    pub fn open(&self, input: MediaInput) -> Result<(), PlaybackError> {
        if self.inner.core.borrow().closed {
            return Err(PlaybackError::Closed);
        }
        if self.inner.backend.borrow().is_none() {
            let strict = self.inner.core.borrow().strict_licenses;
            match create_platform_backend(strict) {
                Ok(backend) => *self.inner.backend.borrow_mut() = Some(backend),
                Err(err) => {
                    let mut out = Actions::default();
                    self.inner.core.borrow_mut().fail(err.clone(), &mut out);
                    self.inner.apply(out);
                    return Err(err);
                }
            }
        }
        let (tx, rx) = channel::<UiMsg>();
        let frame_slot = Arc::new(FrameSlot::default());
        let events = EventSender::new(tx, frame_slot.clone());
        let mut actions = self.inner.core.borrow_mut().begin_open(
            input,
            self.inner.source.clone(),
            events,
            rx,
            frame_slot.clone(),
        );
        let cmds = std::mem::take(&mut actions.backend_cmds);
        if let Some(err) = self.inner.run_backend_cmds(cmds.into_iter()) {
            frame_slot.clear();
            if let Some((scope, _, _)) = actions.start_session.take() {
                actions.dispose_scopes.push(scope);
            }
            actions.error = Some(Some(err.clone()));
            self.inner
                .core
                .borrow_mut()
                .set_state(PlaybackState::Error, &mut actions);
            self.inner.apply(actions);
            return Err(err);
        }
        self.inner.apply(actions);
        Ok(())
    }

    /// Starts or resumes playback. Remembered while loading or buffering, and
    /// restarts from zero when ended.
    pub fn play(&self) {
        let actions = self.inner.core.borrow_mut().play();
        self.inner.apply(actions);
    }

    /// Pauses playback at the current position. Remembered while loading.
    pub fn pause(&self) {
        let actions = self.inner.core.borrow_mut().pause();
        self.inner.apply(actions);
    }

    /// Toggles playback. Pauses while playing or buffering, flips pending
    /// intent while loading, and plays while ready, paused, or ended.
    pub fn toggle_play(&self) {
        let actions = self.inner.core.borrow_mut().toggle_play();
        self.inner.apply(actions);
    }

    /// Stops playback. Returns to `Idle` from `Loading` or `Error`, or resets
    /// to `Ready` at zero otherwise.
    pub fn stop(&self) {
        let actions = self.inner.core.borrow_mut().stop();
        self.inner.apply(actions);
    }

    /// Seeks to `position`, coalescing overlapping seeks and queueing while
    /// loading.
    pub fn seek(&self, position: Duration) {
        let actions = self.inner.core.borrow_mut().seek(position);
        self.inner.apply(actions);
    }

    /// Sets output volume in `0.0..=1.0`. Non-finite values are ignored.
    pub fn set_volume(&self, volume: f32) {
        let actions = self.inner.core.borrow_mut().set_volume(volume);
        self.inner.apply(actions);
    }

    /// Mutes or unmutes audio without changing [`volume`](Self::volume).
    pub fn set_muted(&self, muted: bool) {
        let actions = self.inner.core.borrow_mut().set_muted(muted);
        self.inner.apply(actions);
    }

    /// Enables or disables automatic restart at end of stream.
    pub fn set_looping(&self, looping: bool) {
        let actions = self.inner.core.borrow_mut().set_looping(looping);
        self.inner.apply(actions);
    }

    /// Sets playback rate, clamped to `0.25..=4.0`. Non-positive or non-finite
    /// values are ignored.
    pub fn set_speed(&self, speed: f32) {
        let actions = self.inner.core.borrow_mut().set_speed(speed);
        self.inner.apply(actions);
    }

    /// Enables or disables strict non-GPL license filtering. Must be called
    /// before the first [`open`](Self::open).
    pub fn set_strict_licenses(&self, strict: bool) -> Result<(), PlaybackError> {
        let mut core = self.inner.core.borrow_mut();
        if core.has_opened {
            return Err(PlaybackError::Unsupported {
                reason: "strict license mode cannot be changed after open".to_owned(),
            });
        }
        core.strict_licenses = strict;
        Ok(())
    }

    /// Whether strict non-GPL license filtering is enabled.
    pub fn strict_licenses(&self) -> bool {
        self.inner.core.borrow().strict_licenses
    }

    /// Closes the player without blocking the UI thread, stops periodic
    /// updates, and clears the video source.
    pub fn close(&self) {
        self.inner.close();
    }

    /// Reactive playback lifecycle state.
    pub fn state(&self) -> Signal<PlaybackState> {
        self.inner.signals.state
    }

    /// Reactive media duration, once known.
    pub fn duration(&self) -> Signal<Option<Duration>> {
        self.inner.signals.duration
    }

    /// Reactive playback position, updated at a fixed interval while playing
    /// and visible.
    pub fn position(&self) -> Signal<Duration> {
        self.inner.signals.position
    }

    /// Reactive volume in `0.0..=1.0`.
    pub fn volume(&self) -> Signal<f32> {
        self.inner.signals.volume
    }

    /// Reactive mute flag.
    pub fn muted(&self) -> Signal<bool> {
        self.inner.signals.muted
    }

    /// Reactive loop flag.
    pub fn looping(&self) -> Signal<bool> {
        self.inner.signals.looping
    }

    /// Reactive playback speed.
    pub fn speed(&self) -> Signal<f32> {
        self.inner.signals.speed
    }

    /// Derived signal that is true when [`state`](Self::state) is [`PlaybackState::Ended`].
    pub fn ended(&self) -> Memo<bool> {
        self.inner.signals.ended
    }

    /// Derived signal that is true when [`state`](Self::state) is [`PlaybackState::Buffering`].
    pub fn buffering(&self) -> Memo<bool> {
        self.inner.signals.buffering
    }

    /// Reactive last error or audio warning.
    pub fn error(&self) -> Signal<Option<PlaybackError>> {
        self.inner.signals.error
    }

    /// Reactive display dimensions of the video stream, once known.
    pub fn video_size(&self) -> Signal<Option<(u32, u32)>> {
        self.inner.signals.video_size
    }

    /// Reactive flag indicating whether the stream contains audio.
    pub fn has_audio(&self) -> Signal<bool> {
        self.inner.signals.has_audio
    }

    #[cfg(test)]
    pub(crate) fn late_dropped(&self) -> u64 {
        self.inner.core.borrow().late_dropped
    }

    #[cfg(test)]
    pub(crate) fn stale_dropped(&self) -> u64 {
        self.inner.core.borrow().stale_dropped
    }

    #[cfg(test)]
    pub(crate) fn is_closed(&self) -> bool {
        self.inner.core.borrow().closed
    }
}

#[cfg(test)]
#[path = "player_tests.rs"]
mod tests;

#[cfg(windows)]
impl VideoPlayer {
    /// Worker, picture delivery and audio-clock counters for the active Windows backend.
    pub fn windows_stats(&self) -> Option<crate::WindowsVideoStats> {
        self.inner.backend.borrow().as_ref()?.windows_stats()
    }
}
