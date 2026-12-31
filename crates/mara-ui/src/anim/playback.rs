//! Control over running scripts.

use super::drive::{Animatable, Animated, Driver, Hub, Keyframes};
use super::node::Motion;
use mara_reactive::{Scope, Signal, on_cleanup, signal, use_context};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Controls the scripts started with [`Keyframes::play_on`]: pause, resume,
/// jump, reverse, speed, restart, and whether they have ended. `Copy`.
///
/// Think of it as the clock of those scripts. They all read the same time from
/// it, so several scripts on one handle stay in step and end together, when the
/// longest is over. Create it with [`PlaybackExt::playback`].
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn player(cx: Scope) -> Element {
///     let play = cx.playback();
///     let x = Keyframes::new(ms(2000), [(0.0, 0.0), (1.0, 200.0)]).play_on(play);
///     column()
///         .child(row().size(20.0).translate_rx(move || (x.get(), 0.0)))
///         .child(row().child("Pause").on_click(move || play.pause()))
///         .child(row().child("Back").on_click(move || play.reverse()))
///         .child(show(move || play.ended(), |_| text("Done")))
/// }
/// # let ui = Ui::new(player, UiConfig::default());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Playback {
    clock: Signal<Rc<Clock>>,
    paused: Signal<bool>,
    ended: Signal<bool>,
}

/// Seconds, as `f64`: a script may run for days.
#[derive(Debug)]
struct Clock {
    /// Where the scripts are, delays included.
    time: Cell<f64>,
    /// The frame `time` belongs to. `None` lets the next frame show `time`
    /// itself, however long it takes to come.
    at: Cell<Option<Instant>>,
    speed: Cell<f64>,
    /// When the longest script ends. Infinite if one repeats forever, negative
    /// while there is none.
    length: Cell<f64>,
    /// Something was changed by hand and no frame has shown it yet.
    moved: Cell<bool>,
}

impl Playback {
    fn new() -> Self {
        Self {
            clock: signal(Rc::new(Clock {
                time: Cell::new(0.0),
                at: Cell::new(None),
                speed: Cell::new(1.0),
                length: Cell::new(-1.0),
                moved: Cell::new(false),
            })),
            paused: signal(false),
            ended: signal(false),
        }
    }

    /// `None` once its scope is gone.
    fn clock(self) -> Option<Rc<Clock>> {
        mara_reactive::untrack(|| self.clock.try_get())
    }

    fn put(flag: Signal<bool>, value: bool) {
        if mara_reactive::untrack(|| flag.try_get()) == Some(!value) {
            flag.set(value);
        }
    }

    fn holds(self) -> bool {
        mara_reactive::untrack(|| self.paused.try_get()).unwrap_or(true)
    }

    /// Stop where it is. One more frame puts what it moved on whole pixels;
    /// after that nothing wakes the window for a paused script.
    pub fn pause(self) {
        if let Some(clock) = self.clock()
            && !self.holds()
        {
            clock.moved.set(true);
            Self::put(self.paused, true);
        }
    }

    /// Go on from where it is.
    pub fn resume(self) {
        if let Some(clock) = self.clock()
            && self.holds()
        {
            clock.at.set(None);
            Self::put(self.paused, false);
        }
    }

    /// Jump to this long after the start, delays included, at normal speed.
    /// Shown even while paused, so a slider can drive a script by hand.
    pub fn seek(self, time: Duration) {
        if let Some(clock) = self.clock() {
            self.jump(&clock, time.as_secs_f64());
        }
    }

    fn jump(self, clock: &Clock, time: f64) {
        // Before anything plays there is no end to stop at yet.
        let length = clock.length.get();
        clock.time.set(if length >= 0.0 {
            time.min(length)
        } else {
            time
        });
        clock.at.set(None);
        clock.moved.set(true);
        self.judge(clock);
    }

    /// Run the other way from where it is.
    pub fn reverse(self) {
        self.set_speed(-self.speed());
    }

    /// How fast to run: 2 is twice as fast, a negative speed runs backwards and
    /// 0 stands still. Keeps the place. Ignored if it is not finite.
    pub fn set_speed(self, speed: f32) {
        if let Some(clock) = self.clock()
            && speed.is_finite()
        {
            clock.speed.set(f64::from(speed));
            clock.moved.set(true);
            self.judge(&clock);
        }
    }

    pub fn speed(self) -> f32 {
        self.clock().map_or(1.0, |clock| clock.speed.get() as f32)
    }

    /// Play from the start, or from the end if it runs backwards. A script that
    /// repeats forever has no end and starts at its first value either way.
    pub fn restart(self) {
        if let Some(clock) = self.clock() {
            let length = clock.length.get();
            let from_end = clock.speed.get() < 0.0 && length.is_finite();
            self.jump(&clock, if from_end { length.max(0.0) } else { 0.0 });
            Self::put(self.paused, false);
        }
    }

    /// Where it is, as of the last frame. Not reactive: to show the progress,
    /// play a script from 0 to 1 on the same handle.
    pub fn time(self) -> Duration {
        self.clock()
            .and_then(|clock| Duration::try_from_secs_f64(clock.time.get()).ok())
            .unwrap_or_default()
    }

    /// Reactive.
    pub fn is_paused(self) -> bool {
        self.paused.try_get().unwrap_or(true)
    }

    /// Whether it has arrived at its end, or at its start when running
    /// backwards. Reactive, so an `effect` can do what comes next.
    pub fn ended(self) -> bool {
        self.ended.try_get().unwrap_or(true)
    }

    /// Whether there is nothing left in the direction it runs.
    fn judge(self, clock: &Clock) -> bool {
        let (time, length, speed) = (clock.time.get(), clock.length.get(), clock.speed.get());
        let over =
            length >= 0.0 && ((speed > 0.0 && time >= length) || (speed < 0.0 && time <= 0.0));
        Self::put(self.ended, over);
        over
    }

    /// Moves on to the frame at `now`. Called by each script; only the first
    /// one in a frame finds something to do.
    fn advance(self, clock: &Clock, now: Instant) {
        clock.moved.set(false);
        let last = clock.at.replace(Some(now));
        if self.holds() {
            return;
        }
        let Some(passed) = last.map(|last| now.saturating_duration_since(last)) else {
            return;
        };
        if !passed.is_zero() {
            let time = clock.time.get() + passed.as_secs_f64() * clock.speed.get();
            clock.time.set(time.clamp(0.0, clock.length.get()));
            self.judge(clock);
        }
    }

    /// Whether time passes.
    fn runs(self, clock: &Clock) -> bool {
        let (time, speed) = (clock.time.get(), clock.speed.get());
        let left = (speed > 0.0 && time < clock.length.get()) || (speed < 0.0 && time > 0.0);
        left && !self.holds()
    }
}

/// Creates playback handles; see [`Playback`].
pub trait PlaybackExt {
    /// A handle for [`Keyframes::play_on`].
    fn playback(self) -> Playback;
}

impl PlaybackExt for Scope {
    fn playback(self) -> Playback {
        mara_reactive::with_owner(self, Playback::new)
    }
}

/// A script that reads the time from a [`Playback`].
struct Directed<T> {
    frames: Keyframes<T>,
    out: Signal<T>,
    play: Playback,
    clock: Rc<Clock>,
    /// The time last shown, so that standing still costs nothing.
    shown: Cell<Option<f64>>,
    listed: Cell<bool>,
}

impl<T: Animatable> Directed<T> {
    fn show(&self, time: f64) {
        // During its delay and past its own end it has nothing new to say.
        let (start, end) = (self.frames.delay.as_secs_f64(), self.frames.length());
        let place = time.min(end).max(start);
        // In between it speaks up in every frame, also in a second one at the
        // same time: that is how its element is known to be moving.
        let moving = time > start && time < end && self.play.runs(&self.clock);
        if (self.shown.replace(Some(place)) != Some(place) || moving)
            && let Some(value) = self.frames.value_at(place)
        {
            self.out.set(value);
        }
    }
}

impl<T: Animatable> Driver for Directed<T> {
    fn tick(&self, now: Instant, still: bool) -> bool {
        if still && self.play.runs(&self.clock) {
            // What would move arrives: at the end, at the start when running
            // backwards, and at the first value if it never ends.
            let length = self.clock.length.get();
            let forward = self.clock.speed.get() > 0.0;
            if length.is_finite() {
                self.clock.time.set(if forward { length } else { 0.0 });
                self.play.judge(&self.clock);
            } else {
                self.clock.at.set(None);
                self.clock.moved.set(false);
                let rest = match self.frames.length().is_finite() {
                    true if forward => self.frames.length(),
                    _ => 0.0,
                };
                self.show(rest);
                return true;
            }
        }
        self.play.advance(&self.clock, now);
        self.show(self.clock.time.get());
        // It may be played again, so it stays listed while its view stands.
        true
    }

    fn motion(&self, now: Instant) -> Motion {
        let clock = &self.clock;
        if clock.moved.get() {
            return Motion::Moving;
        }
        if !self.play.runs(clock) {
            return Motion::Still;
        }
        let Some(at) = clock.at.get() else {
            return Motion::Moving;
        };
        let (time, speed) = (clock.time.get(), clock.speed.get());
        let own = self.frames.length();
        let delay = self.frames.delay.as_secs_f64();
        // Seconds until this script changes, or the clock has to end.
        let wait = if speed > 0.0 {
            if time < delay {
                (delay - time) / speed
            } else if time < own {
                0.0
            } else {
                (clock.length.get() - time) / speed
            }
        } else if time > own {
            (time - own) / -speed
        } else if time > delay {
            0.0
        } else {
            time / -speed
        };
        match Duration::try_from_secs_f64(wait) {
            Ok(wait) => Motion::after(at, wait, now),
            // Further away than a wakeup can be.
            Err(_) => Motion::Still,
        }
    }

    fn waits_still(&self) -> bool {
        let clock = &self.clock;
        clock.moved.get() || (clock.length.get().is_finite() && self.play.runs(clock))
    }

    fn listed(&self) -> &Cell<bool> {
        &self.listed
    }
}

impl<T: Animatable> Keyframes<T> {
    /// Like [`play`](Self::play), under the control of `playback`. Several
    /// scripts may share one handle: they run on one clock and stay in step.
    ///
    /// With reduced motion a running script arrives at once, while a paused one
    /// still shows the place [`seek`](Playback::seek) puts it.
    ///
    /// # Panics
    /// If there are no stops.
    #[track_caller]
    pub fn play_on(self, playback: Playback) -> Animated<T> {
        let Some((_, first)) = self.stops.first().cloned() else {
            panic!("keyframes need at least one stop");
        };
        let (Some(hub), Some(clock)) = (use_context::<Hub>(), playback.clock()) else {
            // No frames will come to play it.
            return Animated::from_signal(signal(self.last().unwrap_or(first)));
        };
        clock.length.set(clock.length.get().max(self.length()));
        playback.judge(&clock);
        if clock.at.get().is_none() && !playback.holds() {
            clock.at.set(hub.frame());
        }
        let arrives = hub.is_reduced() && playback.runs(&clock) && self.length().is_finite();
        let now = if arrives && clock.speed.get() > 0.0 {
            self.last()
        } else {
            self.value_at(clock.time.get())
        };
        let out = signal(now.unwrap_or(first));
        let script = Rc::new(Directed {
            frames: self,
            out,
            play: playback,
            clock,
            shown: Cell::new(None),
            listed: Cell::new(false),
        });
        hub.start(&script);
        // The scope keeps the script alive; the hub only looks at it.
        on_cleanup(move || drop(script));
        Animated::from_signal(out)
    }
}
