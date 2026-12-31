//! Animated values for custom use: [`animated`] follows a source smoothly,
//! [`Keyframes`] play a script.

use super::node::{Motion, Running};
use super::value::{color_from, premultiplied};
use super::{Ease, Timing};
use mara_reactive::{Reactive, Signal, batch, effect, on_cleanup, signal, untrack, use_context};
use mara_types::{Color, Point, Size};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// A value that can be blended.
pub trait Animatable: Clone + PartialEq + 'static {
    #[doc(hidden)]
    fn to_numbers(&self) -> Vec<f32>;
    #[doc(hidden)]
    fn from_numbers(n: &[f32]) -> Self;
}

impl Animatable for f32 {
    fn to_numbers(&self) -> Vec<f32> {
        vec![*self]
    }

    fn from_numbers(n: &[f32]) -> Self {
        n[0]
    }
}

impl Animatable for (f32, f32) {
    fn to_numbers(&self) -> Vec<f32> {
        vec![self.0, self.1]
    }

    fn from_numbers(n: &[f32]) -> Self {
        (n[0], n[1])
    }
}

impl Animatable for Point {
    fn to_numbers(&self) -> Vec<f32> {
        vec![self.x, self.y]
    }

    fn from_numbers(n: &[f32]) -> Self {
        Point::new(n[0], n[1])
    }
}

impl Animatable for Size {
    fn to_numbers(&self) -> Vec<f32> {
        vec![self.width, self.height]
    }

    fn from_numbers(n: &[f32]) -> Self {
        Size::new(n[0], n[1])
    }
}

impl Animatable for Color {
    fn to_numbers(&self) -> Vec<f32> {
        premultiplied(*self).to_vec()
    }

    fn from_numbers(n: &[f32]) -> Self {
        color_from(n)
    }
}

/// A read-only value that changes smoothly. `Copy`, like a signal, and accepted
/// by every `_rx` setter.
pub struct Animated<T> {
    value: Signal<T>,
}

impl<T> Clone for Animated<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Animated<T> {}

impl<T: Clone + 'static> std::fmt::Debug for Animated<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Animated").field(&self.value).finish()
    }
}

impl<T: Clone + 'static> Animated<T> {
    pub(super) fn from_signal(value: Signal<T>) -> Self {
        Self { value }
    }

    /// The value right now. Subscribes the running effect or memo.
    #[track_caller]
    pub fn get(&self) -> T {
        self.value.get()
    }
}

impl<T: Clone + 'static> Reactive<T> for Animated<T> {
    fn get(&self) -> T {
        self.value.get()
    }
}

/// Something the UI advances every frame.
pub(super) trait Driver {
    /// `false` once it has finished. With `still`, it shows a value at rest.
    fn tick(&self, now: Instant, still: bool) -> bool;
    fn motion(&self, now: Instant) -> Motion;
    /// Whether it needs a frame even while motion is reduced.
    fn waits_still(&self) -> bool {
        false
    }
    /// Whether it is in the hub's list.
    fn listed(&self) -> &Cell<bool>;
}

struct HubState {
    active: RefCell<Vec<Weak<dyn Driver>>>,
    /// The time of the frame being made, for runs that begin during it.
    frame: Cell<Option<Instant>>,
    reduced: Cell<bool>,
}

/// The running values of one UI, found by views through the reactive context.
#[derive(Clone)]
pub(crate) struct Hub(Rc<HubState>);

impl Hub {
    pub fn new(reduced: bool) -> Self {
        Self(Rc::new(HubState {
            active: RefCell::default(),
            frame: Cell::new(None),
            reduced: Cell::new(reduced),
        }))
    }

    pub fn set_reduced(&self, reduced: bool) {
        self.0.reduced.set(reduced);
    }

    /// Set while a frame is made and cleared after it.
    pub fn set_frame(&self, now: Option<Instant>) {
        self.0.frame.set(now);
    }

    pub fn is_reduced(&self) -> bool {
        self.0.reduced.get()
    }

    /// The time of the frame being made, if one is.
    pub fn frame(&self) -> Option<Instant> {
        self.0.frame.get()
    }

    pub(super) fn start(&self, driver: &Rc<impl Driver + 'static>) {
        if !driver.listed().replace(true) {
            let driver: Rc<dyn Driver> = driver.clone();
            self.0.active.borrow_mut().push(Rc::downgrade(&driver));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.active.borrow().is_empty()
    }

    pub fn tick(&self, now: Instant) {
        let running = std::mem::take(&mut *self.0.active.borrow_mut());
        if running.is_empty() {
            return;
        }
        let mut keep = Vec::with_capacity(running.len());
        // One batch, so effects see all values of this frame at once.
        batch(|| {
            for weak in running {
                // Gone when its scope was disposed.
                if let Some(driver) = weak.upgrade() {
                    if driver.tick(now, self.0.reduced.get()) {
                        keep.push(weak);
                    } else {
                        driver.listed().set(false);
                    }
                }
            }
        });
        self.0.active.borrow_mut().extend(keep);
    }

    pub fn motion(&self, now: Instant) -> Motion {
        // Repeating scripts wait, without frames, for motion to be allowed.
        if self.0.reduced.get() {
            let active = self.0.active.borrow();
            let mut running = active.iter().filter_map(Weak::upgrade);
            return match running.any(|driver| driver.waits_still()) {
                true => Motion::Moving,
                false => Motion::Still,
            };
        }
        self.0
            .active
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .fold(Motion::Still, |m, d| m.and(d.motion(now)))
    }
}

struct Follow<T> {
    out: Signal<T>,
    state: RefCell<(T, Option<Running>)>,
    rest: f32,
    listed: Cell<bool>,
}

impl<T: Animatable> Driver for Follow<T> {
    fn tick(&self, now: Instant, still: bool) -> bool {
        let (value, running) = {
            let mut state = self.state.borrow_mut();
            let Some(run) = &mut state.1 else {
                return false;
            };
            if !still && run.tick(now, self.rest) {
                (T::from_numbers(run.value()), true)
            } else {
                state.1 = None;
                (state.0.clone(), false)
            }
        };
        self.out.set(value) && running
    }

    fn motion(&self, now: Instant) -> Motion {
        self.state
            .borrow()
            .1
            .as_ref()
            .map_or(Motion::Still, |run| run.motion(now))
    }

    fn listed(&self) -> &Cell<bool> {
        &self.listed
    }
}

/// How close counts as arrived, relative to the size of the values.
fn rest_for(numbers: &[f32]) -> f32 {
    let largest = numbers.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
    (largest * 0.001).clamp(0.001, 0.05)
}

/// Follows `source`, moving to each new value along `timing`.
///
/// Call it while building a view. Outside a [`Ui`](crate::Ui) the value simply
/// follows the source.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn meter(cx: Scope) -> Element {
///     let level = cx.signal(0.2_f32);
///     let smooth = animated(level, Spring::new(200.0, 30.0));
///     column()
///         .child(row().height(8.0).width_rx(move || pct(smooth.get() * 100.0)))
///         .on_click(move || level.set(0.9))
/// }
/// # let ui = Ui::new(meter, UiConfig::default());
/// ```
#[track_caller]
pub fn animated<T: Animatable>(source: impl Reactive<T>, timing: impl Into<Timing>) -> Animated<T> {
    let timing = timing.into();
    let hub = use_context::<Hub>();
    let first = untrack(|| source.get());
    let out = signal(first.clone());
    let follow = Rc::new(Follow {
        out,
        rest: rest_for(&first.to_numbers()),
        state: RefCell::new((first, None)),
        listed: Cell::new(false),
    });
    effect(move || {
        let next = source.get();
        untrack(|| {
            let mut state = follow.state.borrow_mut();
            if state.0 == next {
                return;
            }
            let Some(hub) = hub.as_ref().filter(|h| !h.0.reduced.get()) else {
                *state = (next.clone(), None);
                drop(state);
                follow.out.set(next);
                return;
            };
            let (from, speed) = match &state.1 {
                Some(run) => (run.value().to_vec(), Some(run.speed().to_vec())),
                None => (state.0.to_numbers(), None),
            };
            let run = Running::new(from, next.to_numbers(), speed, hub.0.frame.get(), timing);
            *state = (next, Some(run));
            drop(state);
            hub.start(&follow);
        });
    });
    Animated { value: out }
}

/// A script of values over time.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn spinner(_cx: Scope) -> Element {
///     let turn = Keyframes::new(ms(900), [(0.0, 0.0), (1.0, 360.0)]).forever().play();
///     column().size(20.0).radius(6.0).bg(Color::hex(0x6366f1)).rotate_rx(turn)
/// }
/// # let ui = Ui::new(spinner, UiConfig::default());
/// ```
#[derive(Clone, Debug)]
pub struct Keyframes<T> {
    pub(super) stops: Vec<(f32, T)>,
    duration: Duration,
    pub(super) delay: Duration,
    ease: Ease,
    /// Curves of single parts, by the index of the stop before them.
    parts: Vec<(usize, Ease)>,
    /// `None` repeats forever.
    repeat: Option<u32>,
    alternate: bool,
}

impl<T: Animatable> Keyframes<T> {
    /// One round takes `duration`. Offsets run from 0 to 1. Without any stop
    /// there is nothing to show, so at least one is required.
    pub fn new(duration: Duration, stops: impl IntoIterator<Item = (f32, T)>) -> Self {
        Self {
            stops: stops.into_iter().collect(),
            duration,
            delay: Duration::ZERO,
            ease: Ease::LINEAR,
            parts: Vec::new(),
            repeat: Some(1),
            alternate: false,
        }
    }

    /// The curve between each pair of stops.
    pub fn ease(mut self, ease: Ease) -> Self {
        self.ease = ease;
        self
    }

    /// An own curve for one part: the one between the two stops around
    /// `offset`. An offset exactly on a stop means the part after it. The other
    /// parts keep the curve of [`ease`](Self::ease).
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// // Falls faster and faster, then springs back up and slows down.
    /// let bounce = Keyframes::new(ms(800), [(0.0, 0.0), (0.5, 90.0), (1.0, 0.0)])
    ///     .ease_at(0.0, Ease::IN)
    ///     .ease_at(0.5, Ease::OUT);
    /// ```
    pub fn ease_at(mut self, offset: f32, ease: Ease) -> Self {
        let last = self.stops.len().saturating_sub(2);
        let part = self.after(offset).unwrap_or(usize::MAX);
        let part = part.saturating_sub(1).min(last);
        self.parts.retain(|(index, _)| *index != part);
        self.parts.push((part, ease));
        self
    }

    /// The first stop past `p`.
    fn after(&self, p: f32) -> Option<usize> {
        self.stops.iter().position(|(at, _)| *at > p)
    }

    /// Play this many rounds.
    pub fn repeat(mut self, rounds: u32) -> Self {
        self.repeat = Some(rounds.max(1));
        self
    }

    pub fn forever(mut self) -> Self {
        self.repeat = None;
        self
    }

    /// Every second round runs backwards.
    pub fn alternate(mut self) -> Self {
        self.alternate = true;
        self
    }

    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// The value a fraction `p` through one round.
    fn at(&self, p: f32) -> Option<T> {
        let after = self.after(p);
        let (a, b) = match after {
            Some(0) => (self.stops.first()?, self.stops.first()?),
            Some(i) => (self.stops.get(i - 1)?, self.stops.get(i)?),
            None => (self.stops.last()?, self.stops.last()?),
        };
        let span = b.0 - a.0;
        let local = if span > 0.0 { (p - a.0) / span } else { 0.0 };
        let part = after.map(|i| i.saturating_sub(1));
        let own = self.parts.iter().find(|(index, _)| Some(*index) == part);
        let y = own.map_or(self.ease, |(_, ease)| *ease).at(local).0;
        let (from, to) = (a.1.to_numbers(), b.1.to_numbers());
        let mixed: Vec<f32> = from.iter().zip(&to).map(|(x, z)| x + (z - x) * y).collect();
        Some(T::from_numbers(&mixed))
    }

    /// The value after this many rounds, or `None` if it is over by then.
    fn in_round(&self, rounds: f64) -> Option<T> {
        if self.repeat.is_some_and(|n| rounds >= f64::from(n)) {
            return None;
        }
        let mut p = rounds.fract() as f32;
        if self.alternate && (rounds as u64) % 2 == 1 {
            p = 1.0 - p;
        }
        self.at(p)
    }

    /// Seconds until it is over, the delay included.
    pub(super) fn length(&self) -> f64 {
        let round = self.duration.as_secs_f64();
        let rounds = match self.repeat {
            Some(n) => f64::from(n),
            None if round > 0.0 => f64::INFINITY,
            None => 0.0,
        };
        self.delay.as_secs_f64() + round * rounds
    }

    /// The value this many seconds after the start, the delay included.
    pub(super) fn value_at(&self, time: f64) -> Option<T> {
        let run = (time - self.delay.as_secs_f64()).max(0.0);
        let round = self.duration.as_secs_f64();
        let running = (round > 0.0).then(|| self.in_round(run / round));
        running.flatten().or_else(|| self.last())
    }

    /// The value where a finite script ends.
    pub(super) fn last(&self) -> Option<T> {
        let backwards = self.alternate && self.repeat.is_some_and(|n| n % 2 == 0);
        let stop = if backwards {
            self.stops.first()
        } else {
            self.stops.last()
        };
        stop.map(|(_, value)| value.clone())
    }

    /// Starts playing now. Call it while building a view; it stops when the
    /// view goes away. With reduced motion, a repeating script holds its first
    /// value and a finite one jumps to its end.
    ///
    /// # Panics
    /// If there are no stops.
    #[track_caller]
    pub fn play(self) -> Animated<T> {
        let Some((_, first)) = self.stops.first().cloned() else {
            panic!("keyframes need at least one stop");
        };
        let hub = use_context::<Hub>().filter(|_| !self.duration.is_zero());
        let still = hub.as_ref().is_none_or(|h| h.0.reduced.get());
        let shown = match self.repeat {
            Some(_) if still => self.last().unwrap_or(first),
            _ => first,
        };
        let out = signal(shown);
        // A repeating script is kept while motion is reduced: it may be allowed
        // again while the view still stands.
        if let Some(hub) = hub.filter(|_| !still || self.repeat.is_none()) {
            let script = Rc::new(Script {
                frames: self,
                out,
                start: Cell::new(hub.0.frame.get()),
                listed: Cell::new(false),
            });
            hub.start(&script);
            // The scope keeps the script alive; the hub only looks at it.
            on_cleanup(move || drop(script));
        }
        Animated { value: out }
    }
}

struct Script<T> {
    frames: Keyframes<T>,
    out: Signal<T>,
    /// The first frame it saw.
    start: Cell<Option<Instant>>,
    listed: Cell<bool>,
}

impl<T: Animatable> Driver for Script<T> {
    fn tick(&self, now: Instant, still: bool) -> bool {
        let frames = &self.frames;
        if still {
            let (rest, keep) = match frames.repeat {
                Some(_) => (frames.last(), false),
                None => (frames.stops.first().map(|(_, value)| value.clone()), true),
            };
            if let Some(value) = rest {
                self.out.set(value);
            }
            return keep;
        }
        let start = self.start.get().unwrap_or(now);
        self.start.set(Some(start));
        let elapsed = now.saturating_duration_since(start);
        let Some(run) = elapsed.checked_sub(frames.delay) else {
            return true;
        };
        let rounds = run.as_secs_f64() / frames.duration.as_secs_f64();
        if let Some(value) = frames.in_round(rounds) {
            return self.out.set(value);
        }
        if let Some(value) = frames.last() {
            self.out.set(value);
        }
        false
    }

    fn motion(&self, now: Instant) -> Motion {
        match self.start.get() {
            Some(start) => Motion::after(start, self.frames.delay, now),
            None => Motion::Moving,
        }
    }

    fn listed(&self) -> &Cell<bool> {
        &self.listed
    }
}
