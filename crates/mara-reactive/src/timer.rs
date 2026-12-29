//! Timers on the UI thread.
//!
//! The runtime keeps no thread and no clock of its own. A host (a window, or a
//! test) owns a [`Clock`], asks it for the next deadline, sleeps until then and
//! runs what is due. That is how a fake clock controls every timer of a test.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::panic::Location;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::{Duration, Instant};

use rustc_hash::FxHashMap;
use slotmap::SlotMap;

use crate::runtime::{Context, Owner, ScopeId, TimerId, rt, try_rt};
use crate::scope::{Scope, batch, untrack};

/// The id of the clock that code outside any window uses.
const REAL: u64 = 0;

thread_local! {
    static NEXT_CLOCK: Cell<u64> = const { Cell::new(REAL + 1) };
}

/// The time source of a host and the timers that run on it.
///
/// A host provides it as context at the root of its view, so that
/// [`Scope::timeout`] and friends below it use this time. `Clone` gives another
/// handle to the same clock. [`Clock::default`] is the real time, used by scopes
/// that no host owns.
///
/// ```
/// use mara_reactive::{Clock, Scope};
/// use std::cell::Cell;
/// use std::rc::Rc;
/// use std::time::{Duration, Instant};
///
/// let now = Rc::new(Cell::new(Instant::now()));
/// let clock = Clock::new({
///     let now = now.clone();
///     move || now.get()
/// });
/// let cx = Scope::new_root();
/// cx.provide_context(clock.clone());
/// let fired = cx.signal(false);
/// cx.timeout(Duration::from_secs(5), move || fired.set(true));
///
/// now.set(now.get() + Duration::from_secs(5));
/// clock.run_due(now.get());
/// assert!(fired.get_untracked());
/// ```
#[derive(Clone)]
pub struct Clock {
    id: u64,
    now: Rc<dyn Fn() -> Instant>,
}

impl fmt::Debug for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Clock({})", self.id)
    }
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            id: REAL,
            now: Rc::new(Instant::now),
        }
    }
}

impl Clock {
    /// A clock of its own, reading time from `now`.
    pub fn new(now: impl Fn() -> Instant + 'static) -> Clock {
        let id = NEXT_CLOCK.with(|next| {
            let id = next.get();
            next.set(id + 1);
            id
        });
        Clock {
            id,
            now: Rc::new(now),
        }
    }

    /// The current time.
    pub fn now(&self) -> Instant {
        (self.now)()
    }

    /// When the earliest timer is due, for the host's sleep.
    pub fn next_deadline(&self) -> Option<Instant> {
        try_rt(|i| i.timers.next_deadline(self.id)).flatten()
    }

    /// Runs the timers that are due at `now`, oldest deadline first. Returns
    /// whether any ran. A timer started by one of them waits for the next call,
    /// so this returns even with a zero delay.
    pub fn run_due(&self, now: Instant) -> bool {
        let newest = rt(|i| i.timers.seq());
        let mut ran = false;
        while let Some(due) = rt(|i| i.pop_due(self.id, now, newest)) {
            ran = true;
            due.run();
        }
        ran
    }
}

/// What a timer does when it is due.
#[derive(Clone)]
pub(crate) enum Action {
    /// The closure of a timeout or interval.
    Call(Rc<RefCell<dyn FnMut()>>),
    /// A [`Sleep`] future.
    Wake(Rc<SleepState>),
}

pub(crate) struct Timer {
    pub clock: u64,
    pub deadline: Instant,
    pub seq: u64,
    /// `None` for a timer that runs once.
    pub period: Option<Duration>,
    pub scope: ScopeId,
    pub action: Action,
}

/// A timer that is being run, taken out of the runtime.
pub(crate) struct Due {
    scope: ScopeId,
    action: Action,
    /// Set when this was the last run: the scope can forget the timer.
    pub done: Option<(TimerId, ScopeId)>,
}

impl Due {
    fn run(self) {
        match self.action {
            Action::Call(run) => {
                let _context = Context::enter(Owner::Scope(self.scope), None);
                // A timer cannot run itself again from inside: it was taken out
                // before this call.
                if let Ok(mut run) = run.try_borrow_mut() {
                    batch(|| untrack(&mut *run));
                }
            }
            Action::Wake(state) => {
                state.fired.set(true);
                if let Some(waker) = state.waker.take() {
                    waker.wake();
                }
            }
        }
    }
}

/// A running timeout or interval. `Copy`.
///
/// It stops by itself when the scope that started it is disposed; this handle is
/// only needed to stop it earlier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerHandle {
    id: TimerId,
}

impl TimerHandle {
    /// Stops the timer. Nothing happens if it has already run or was stopped.
    pub fn cancel(self) {
        let dropped = try_rt(|i| i.remove_timer(self.id)).flatten();
        // Its closure is dropped outside the runtime borrow.
        drop(dropped);
    }

    /// Whether it still waits to run.
    pub fn is_pending(self) -> bool {
        try_rt(|i| i.timers.all.contains_key(self.id)).unwrap_or(false)
    }
}

/// The clock of the host owning `scope`, or the real time.
fn clock_of(scope: Scope) -> Clock {
    scope.use_context::<Clock>().unwrap_or_default()
}

/// Adds a timer. The handle is already stopped if the scope is gone or the time
/// is too far away to represent.
fn start(scope: Scope, delay: Duration, period: Option<Duration>, action: Action) -> TimerHandle {
    let clock = clock_of(scope);
    let Some(deadline) = clock.now().checked_add(delay) else {
        return TimerHandle {
            id: TimerId::default(),
        };
    };
    let id = rt(|i| {
        i.add_timer(Timer {
            clock: clock.id,
            deadline,
            seq: 0,
            period,
            scope: scope.id(),
            action,
        })
    });
    match id {
        Ok((id, earliest)) => {
            // A host asleep until a later deadline has to hear about this one:
            // the timer may belong to another window than the running code.
            if earliest {
                rt(|i| i.shared.clone()).wake();
            }
            TimerHandle { id }
        }
        Err(dead) => {
            drop(dead);
            TimerHandle {
                id: TimerId::default(),
            }
        }
    }
}

impl Scope {
    /// The current time of the host that owns this scope. Tests replace it.
    pub fn now(self) -> Instant {
        clock_of(self).now()
    }

    /// Runs `callback` once, `delay` from now. It runs on the UI thread with this
    /// scope as owner, and not at all if the scope is disposed first.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use std::time::Duration;
    ///
    /// let cx = Scope::new_root();
    /// let toast = cx.signal(Some("Saved"));
    /// let timer = cx.timeout(Duration::from_secs(2), move || toast.set(None));
    /// timer.cancel();
    /// ```
    pub fn timeout<R>(
        self,
        delay: Duration,
        callback: impl FnOnce() -> R + 'static,
    ) -> TimerHandle {
        let mut callback = Some(callback);
        let action = Action::Call(Rc::new(RefCell::new(move || {
            if let Some(callback) = callback.take() {
                callback();
            }
        })));
        start(self, delay, None, action)
    }

    /// Runs `callback` every `period`, the first time one period from now. Runs
    /// missed while the host could not wake are skipped, not caught up.
    pub fn interval<R>(
        self,
        period: Duration,
        mut callback: impl FnMut() -> R + 'static,
    ) -> TimerHandle {
        let period = period.max(Duration::from_millis(1));
        let action = Action::Call(Rc::new(RefCell::new(move || {
            callback();
        })));
        start(self, period, Some(period), action)
    }
}

#[derive(Default)]
pub(crate) struct SleepState {
    fired: Cell<bool>,
    waker: Cell<Option<Waker>>,
}

/// The future of [`sleep`].
#[must_use = "futures do nothing unless awaited"]
pub struct Sleep {
    duration: Duration,
    state: Rc<SleepState>,
    timer: Option<TimerHandle>,
    site: &'static Location<'static>,
}

impl fmt::Debug for Sleep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sleep({:?}, created at {})", self.duration, self.site)
    }
}

/// Waits for `duration` inside a task started with [`Scope::spawn`], on the
/// host's clock. The time counts from the first poll.
///
/// ```
/// use mara_reactive::{Scope, sleep};
/// use std::time::Duration;
///
/// let cx = Scope::new_root();
/// let typing = cx.signal(true);
/// cx.spawn(async move {
///     sleep(Duration::from_secs(3)).await;
///     typing.set(false);
/// });
/// ```
///
/// # Panics
/// When polled outside a Mara task: nothing would ever wake it.
#[track_caller]
pub fn sleep(duration: Duration) -> Sleep {
    Sleep {
        duration,
        state: Rc::default(),
        timer: None,
        site: Location::caller(),
    }
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        if self.state.fired.get() {
            return Poll::Ready(());
        }
        self.state.waker.set(Some(cx.waker().clone()));
        if self.timer.is_none() {
            let Some(scope) = Scope::current() else {
                panic!(
                    "sleep() created at {} was awaited outside a Mara task",
                    self.site
                );
            };
            let action = Action::Wake(self.state.clone());
            self.timer = Some(start(scope, self.duration, None, action));
        }
        Poll::Pending
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        if let Some(timer) = self.timer {
            timer.cancel();
        }
    }
}

/// The timers of every clock, soonest first.
#[derive(Default)]
pub(crate) struct Timers {
    pub all: SlotMap<TimerId, Timer>,
    queues: FxHashMap<u64, BTreeSet<(Instant, u64, TimerId)>>,
    /// Orders timers with the same deadline, and tells new ones from old.
    seq: u64,
}

impl Timers {
    /// Returns the id and whether it is now the next one of its clock.
    pub fn add(&mut self, mut timer: Timer) -> (TimerId, bool) {
        self.seq += 1;
        timer.seq = self.seq;
        let (clock, deadline, seq) = (timer.clock, timer.deadline, timer.seq);
        let id = self.all.insert(timer);
        let queue = self.queues.entry(clock).or_default();
        queue.insert((deadline, seq, id));
        let first = queue.first().is_some_and(|&(_, _, first)| first == id);
        (id, first)
    }

    pub fn remove(&mut self, id: TimerId) -> Option<Timer> {
        let timer = self.all.remove(id)?;
        if let Some(queue) = self.queues.get_mut(&timer.clock) {
            queue.remove(&(timer.deadline, timer.seq, id));
            if queue.is_empty() {
                self.queues.remove(&timer.clock);
            }
        }
        Some(timer)
    }

    pub fn next_deadline(&self, clock: u64) -> Option<Instant> {
        Some(self.queues.get(&clock)?.first()?.0)
    }

    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Takes the next timer of `clock` due at `now` and added no later than
    /// `newest`. A repeating one is queued again first, under the same id so
    /// that its handle keeps working, and a panic in its closure does not stop
    /// it.
    pub fn pop_due(&mut self, clock: u64, now: Instant, newest: u64) -> Option<Due> {
        let &(_, _, id) = self
            .queues
            .get(&clock)?
            .iter()
            .take_while(|(deadline, _, _)| *deadline <= now)
            .find(|(_, seq, _)| *seq <= newest)?;
        let timer = self.all.get(id)?;
        let due = Due {
            scope: timer.scope,
            action: timer.action.clone(),
            done: None,
        };
        let next = timer.period.and_then(|period| {
            let on_time = timer.deadline.checked_add(period)?;
            // Missed runs are skipped.
            if on_time > now {
                Some(on_time)
            } else {
                now.checked_add(period)
            }
        });
        let Some(next) = next else {
            // The caller releases the scope's record of it.
            let done = self.remove(id)?;
            return Some(Due {
                done: Some((id, done.scope)),
                ..due
            });
        };
        let (old, seq) = (timer.deadline, timer.seq);
        self.seq += 1;
        let timer = self.all.get_mut(id)?;
        timer.deadline = next;
        timer.seq = self.seq;
        let queue = self.queues.entry(clock).or_default();
        queue.remove(&(old, seq, id));
        queue.insert((next, self.seq, id));
        Some(due)
    }
}
