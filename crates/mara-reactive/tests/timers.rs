//! Timers on a fake clock, and values from other threads into tasks.

mod common;

use common::Log;
use mara_reactive::{Clock, Runtime, Scope, channel, oneshot, sleep};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const SEC: Duration = Duration::from_secs(1);

/// A scope on its own clock, and a way to move that clock.
struct Host {
    cx: Scope,
    clock: Clock,
    now: Rc<Cell<Instant>>,
}

impl Host {
    fn new() -> Self {
        let now = Rc::new(Cell::new(Instant::now()));
        let clock = Clock::new({
            let now = now.clone();
            move || now.get()
        });
        let cx = Scope::new_root();
        cx.provide_context(clock.clone());
        Host { cx, clock, now }
    }

    /// What a window does when it wakes up.
    fn advance(&self, by: Duration) {
        self.now.set(self.now.get() + by);
        self.clock.run_due(self.now.get());
        Runtime::poll_tasks();
        Runtime::flush();
    }

    fn until_next(&self) -> Option<Duration> {
        self.clock
            .next_deadline()
            .map(|at| at.saturating_duration_since(self.now.get()))
    }
}

#[test]
fn timeouts_run_once_in_deadline_order() {
    let host = Host::new();
    let log = Log::new();
    for (name, secs) in [("late", 5), ("early", 1), ("same as early", 1)] {
        let log = log.clone();
        host.cx.timeout(secs * SEC, move || log.push(name));
    }
    assert_eq!(host.until_next(), Some(SEC));
    host.advance(SEC / 2);
    assert!(log.take().is_empty());
    host.advance(SEC);
    assert_eq!(log.take(), ["early", "same as early"]);
    host.advance(10 * SEC);
    assert_eq!(log.take(), ["late"]);
    host.advance(100 * SEC);
    assert!(log.take().is_empty());
    assert_eq!(host.until_next(), None);
    assert_eq!(Runtime::stats().timers, 0);
}

#[test]
fn intervals_repeat_and_skip_missed_runs() {
    let host = Host::new();
    let count = host.cx.signal(0);
    let timer = host.cx.interval(2 * SEC, move || count.update(|n| *n += 1));
    for _ in 0..3 {
        host.advance(2 * SEC);
    }
    assert_eq!(count.get_untracked(), 3);
    // Asleep for a long time: one run, not fifty.
    host.advance(100 * SEC);
    assert_eq!(count.get_untracked(), 4);
    assert_eq!(host.until_next(), Some(2 * SEC));
    assert!(timer.is_pending());
    timer.cancel();
    assert!(!timer.is_pending());
    host.advance(10 * SEC);
    assert_eq!(count.get_untracked(), 4);
}

#[test]
fn disposing_the_scope_stops_its_timers() {
    let host = Host::new();
    let row = host.cx.child_scope();
    let log = Log::new();
    let out = log.clone();
    row.timeout(SEC, move || out.push("timeout"));
    let out = log.clone();
    row.interval(SEC, move || out.push("interval"));
    row.dispose();
    assert_eq!(host.until_next(), None);
    host.advance(5 * SEC);
    assert!(log.take().is_empty());
    assert_eq!(Runtime::stats().timers, 0);
    // Starting one in a gone scope does nothing.
    assert!(!row.timeout(SEC, || {}).is_pending());
}

#[test]
fn a_callback_may_cancel_itself_or_start_a_timer() {
    let host = Host::new();
    let runs = host.cx.signal(0);
    let handle = host.cx.signal(None);
    let timer = host.cx.interval(SEC, move || {
        runs.update(|n| *n += 1);
        if runs.get_untracked() == 2
            && let Some(timer) = handle.get_untracked()
        {
            mara_reactive::TimerHandle::cancel(timer);
        }
    });
    handle.set(Some(timer));
    for _ in 0..5 {
        host.advance(SEC);
    }
    assert_eq!(runs.get_untracked(), 2);

    // A zero delay started from a timer waits for the next wake up, so a
    // chain of them cannot hang one.
    let chain = host.cx.signal(0);
    fn link(cx: Scope, chain: mara_reactive::Signal<u32>) {
        cx.timeout(Duration::ZERO, move || {
            chain.update(|n| *n += 1);
            link(cx, chain);
        });
    }
    link(host.cx, chain);
    host.advance(SEC);
    assert_eq!(chain.get_untracked(), 1);
    host.advance(SEC);
    assert_eq!(chain.get_untracked(), 2);
}

#[test]
fn timer_callbacks_batch_their_writes_and_own_what_they_make() {
    let host = Host::new();
    let (a, b) = (host.cx.signal(0), host.cx.signal(0));
    let log = Log::new();
    let out = log.clone();
    host.cx.effect(move || out.push((a.get(), b.get())));
    let scope = host.cx.child_scope();
    scope.timeout(SEC, move || {
        a.set(1);
        b.set(1);
        assert!(Scope::current() == Some(scope));
    });
    host.advance(SEC);
    assert_eq!(log.take(), [(0, 0), (1, 1)]);
    assert_eq!(scope.now(), host.now.get());
}

#[test]
fn sleep_waits_on_the_scope_clock_and_dies_with_it() {
    let host = Host::new();
    let log = Log::new();
    let out = log.clone();
    host.cx.spawn(async move {
        out.push("start");
        sleep(2 * SEC).await;
        out.push("two");
        sleep(3 * SEC).await;
        out.push("five");
    });
    Runtime::poll_tasks();
    assert_eq!(log.take(), ["start"]);
    assert_eq!(host.until_next(), Some(2 * SEC));
    host.advance(SEC);
    assert!(log.take().is_empty());
    host.advance(SEC);
    assert_eq!(log.take(), ["two"]);
    host.advance(3 * SEC);
    assert_eq!(log.take(), ["five"]);

    let row = host.cx.child_scope();
    row.spawn(async move { sleep(SEC).await });
    Runtime::poll_tasks();
    assert_eq!(Runtime::stats().timers, 1);
    row.dispose();
    assert_eq!(Runtime::stats().timers, 0);
}

#[test]
fn a_channel_wakes_the_task_from_another_thread() {
    let cx = Scope::new_root();
    let seen = cx.signal(Vec::new());
    let done = cx.signal(false);
    let (tx, mut rx) = channel::<u32>();
    cx.spawn(async move {
        while let Some(n) = rx.recv().await {
            seen.update(|list| list.push(n));
        }
        done.set(true);
    });
    Runtime::poll_tasks();
    let second = tx.clone();
    std::thread::spawn(move || {
        assert!(tx.send(1).is_ok());
    })
    .join()
    .unwrap();
    assert!(Runtime::has_pending_work());
    Runtime::poll_tasks();
    assert_eq!(seen.get_untracked(), [1]);
    assert!(!done.get_untracked());
    assert!(second.send(2).is_ok());
    drop(second);
    Runtime::poll_tasks();
    assert_eq!(seen.get_untracked(), [1, 2]);
    assert!(done.get_untracked());
}

#[test]
fn a_disposed_receiver_hands_values_back() {
    let cx = Scope::new_root();
    let row = cx.child_scope();
    let (tx, mut rx) = channel::<u32>();
    row.spawn(async move { while rx.recv().await.is_some() {} });
    Runtime::poll_tasks();
    row.dispose();
    assert!(tx.is_closed());
    assert_eq!(tx.send(7), Err(7));

    let (answer, waiting) = oneshot::<u32>();
    drop(waiting);
    assert_eq!(answer.send(1), Err(1));
}

#[test]
fn a_dropped_oneshot_sender_answers_none() {
    let cx = Scope::new_root();
    let got = cx.signal(None);
    let (tx, rx) = oneshot::<u32>();
    cx.spawn(async move {
        let answer = rx.await;
        got.set(Some(answer));
    });
    Runtime::poll_tasks();
    drop(tx);
    Runtime::poll_tasks();
    assert_eq!(got.get_untracked(), Some(None));
}
