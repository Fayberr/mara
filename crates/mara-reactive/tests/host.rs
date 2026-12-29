//! What a host drives: the waker, writes from other threads and tasks.

mod common;

use common::{Log, panic_message};
use mara_reactive::{Runtime, Scope, batch, signal, spawn, with_owner};
use std::cell::RefCell;
use std::future::{Future, poll_fn};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Poll, Waker};

fn counting_waker() -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let c = count.clone();
    Runtime::set_waker(Arc::new(move || {
        c.fetch_add(1, Ordering::SeqCst);
    }));
    count
}

/// A future that the test completes by hand.
#[derive(Clone, Default)]
struct Gate(Rc<RefCell<(bool, Option<Waker>)>>);

impl Gate {
    fn wait(&self) -> impl Future<Output = ()> + 'static {
        let state = self.0.clone();
        poll_fn(move |cx| {
            let mut state = state.borrow_mut();
            if state.0 {
                Poll::Ready(())
            } else {
                state.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
    }

    fn open(&self) {
        let waker = {
            let mut state = self.0.borrow_mut();
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

#[test]
fn the_waker_is_called_once_until_the_work_is_done() {
    let wakes = counting_waker();
    let cx = Scope::new_root();
    let n = cx.signal(0);
    n.set(1);
    assert_eq!(wakes.load(Ordering::SeqCst), 0, "nothing depends on it");
    cx.effect(move || {
        n.get();
    });
    n.set(2);
    n.set(3);
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    Runtime::flush();
    assert!(!Runtime::has_pending_work());
    n.set(4);
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
    Runtime::flush();
    batch(|| n.set(5));
    assert_eq!(wakes.load(Ordering::SeqCst), 2, "a batch flushes itself");
}

#[test]
fn a_waker_installed_late_is_told_about_waiting_work() {
    let cx = Scope::new_root();
    cx.spawn(async {});
    let wakes = counting_waker();
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
}

#[test]
fn sender_writes_arrive_at_the_next_flush() {
    let wakes = counting_waker();
    let cx = Scope::new_root();
    let n = cx.signal(0);
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || seen.push(n.get()));
    let sender = n.sender();
    std::thread::spawn(move || {
        assert!(sender.set(1));
        assert!(sender.set(2));
    })
    .join()
    .unwrap();
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    assert!(Runtime::has_pending_work());
    assert_eq!(n.get(), 0);
    Runtime::flush();
    assert_eq!(log.take(), [0, 2], "both writes, one run");
}

#[test]
fn a_panicking_remote_write_does_not_discard_later_writes() {
    let root = Scope::new_root();
    let value = root.signal(0);
    let sender = value.sender();
    sender.update(|_| panic!("remote write failed"));
    sender.set(7);

    assert!(panic_message(Runtime::flush).contains("remote write failed"));
    assert!(Runtime::has_pending_work());
    Runtime::flush();
    assert_eq!(value.get(), 7);
}

#[test]
fn late_sender_writes_to_a_disposed_signal_are_dropped() {
    struct Tracked(Arc<AtomicUsize>);
    impl Drop for Tracked {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let root = Scope::new_root();
    let child = root.child_scope();
    let value = child.signal(None::<Tracked>);
    let sender = value.sender();
    sender.set(Some(Tracked(drops.clone())));
    child.dispose();
    // Takes over the freed slot.
    let reused = root.child_scope().signal(None::<Tracked>);
    Runtime::flush();
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert!(reused.with(Option::is_none));
}

#[test]
fn senders_learn_that_the_ui_thread_is_gone() {
    let sender = std::thread::spawn(|| Scope::new_root().signal(0).sender())
        .join()
        .unwrap();
    assert!(!sender.set(1));
}

#[test]
fn tasks_run_on_poll_and_resume_when_woken() {
    let wakes = counting_waker();
    let cx = Scope::new_root();
    let gate = Gate::default();
    let status = cx.signal("new");
    let wait = gate.wait();
    cx.spawn(async move {
        status.set("waiting");
        // Owner inside a task is the spawning scope.
        let local = signal(1);
        wait.await;
        status.set(if local.get() == 1 { "done" } else { "bad" });
    });
    assert_eq!(status.get(), "new", "spawn does not poll inline");
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    Runtime::poll_tasks();
    assert_eq!(status.get(), "waiting");
    assert!(!Runtime::has_pending_work());
    gate.open();
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
    assert!(Runtime::has_pending_work());
    Runtime::poll_tasks();
    assert_eq!(status.get(), "done");
    assert_eq!(Runtime::stats().tasks, 0);
}

#[test]
fn a_task_that_wakes_itself_yields_to_the_host() {
    let cx = Scope::new_root();
    let polls = Log::new();
    let seen = polls.clone();
    with_owner(cx, || {
        spawn(poll_fn(move |task| {
            seen.push(());
            task.waker().wake_by_ref();
            Poll::<()>::Pending
        }));
    });
    Runtime::poll_tasks();
    assert_eq!(polls.take().len(), 1);
    assert!(Runtime::has_pending_work());
    Runtime::poll_tasks();
    assert_eq!(polls.take().len(), 1);
}

#[test]
fn disposing_the_scope_cancels_its_tasks() {
    struct OnDrop(Log<&'static str>);
    impl Drop for OnDrop {
        fn drop(&mut self) {
            self.0.push("dropped");
        }
    }
    let root = Scope::new_root();
    let child = root.child_scope();
    let gate = Gate::default();
    let log = Log::new();
    let guard = OnDrop(log.clone());
    let seen = log.clone();
    let wait = gate.wait();
    child.spawn(async move {
        let _guard = guard;
        wait.await;
        seen.push("resumed");
    });
    Runtime::poll_tasks();
    child.dispose();
    assert_eq!(log.take(), ["dropped"]);
    assert!(!Runtime::has_pending_work());
    let wakes = counting_waker();
    gate.open();
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
    assert!(!Runtime::has_pending_work());
    Runtime::poll_tasks();
    assert!(log.take().is_empty());
    assert_eq!(Runtime::stats().tasks, 0);

    let guard = OnDrop(log.clone());
    child.spawn(async move { drop(guard) });
    assert_eq!(log.take(), ["dropped"], "a dead scope drops the future");
}

#[test]
fn cancelling_tasks_before_their_first_poll_removes_ready_work() {
    let root = Scope::new_root();
    for _ in 0..10_000 {
        let child = root.child_scope();
        child.spawn(async { panic!("cancelled task ran") });
        child.dispose();
        assert!(!Runtime::has_pending_work());
    }
}

#[test]
fn a_task_may_dispose_its_own_scope() {
    let root = Scope::new_root();
    let child = root.child_scope();
    let log = Log::new();
    let seen = log.clone();
    let gate = Gate::default();
    let wait = gate.wait();
    child.spawn(async move {
        child.dispose();
        seen.push("after");
        wait.await;
        seen.push("never");
    });
    Runtime::poll_tasks();
    gate.open();
    Runtime::poll_tasks();
    assert_eq!(log.take(), ["after"]);
    assert_eq!(Runtime::stats().tasks, 0);
}

#[test]
fn a_panicking_task_is_removed_and_the_rest_still_run() {
    let cx = Scope::new_root();
    let log = Log::new();
    cx.spawn(async { panic!("task failed") });
    let seen = log.clone();
    cx.spawn(async move { seen.push("second") });
    assert!(panic_message(Runtime::poll_tasks).contains("task failed"));
    assert!(Runtime::has_pending_work());
    Runtime::poll_tasks();
    assert_eq!(log.take(), ["second"]);
    assert_eq!(Runtime::stats().tasks, 0);
}

#[test]
fn a_task_woken_from_another_thread_wakes_the_host() {
    let wakes = counting_waker();
    let cx = Scope::new_root();
    let (tx, rx) = std::sync::mpsc::channel::<Waker>();
    let mut polled = false;
    cx.spawn(poll_fn(move |task| {
        if std::mem::replace(&mut polled, true) {
            return Poll::Ready(());
        }
        tx.send(task.waker().clone()).unwrap();
        Poll::Pending
    }));
    Runtime::poll_tasks();
    let before = wakes.load(Ordering::SeqCst);
    let waker = rx.recv().unwrap();
    std::thread::spawn(move || waker.wake()).join().unwrap();
    assert_eq!(wakes.load(Ordering::SeqCst), before + 1);
    Runtime::poll_tasks();
    assert_eq!(Runtime::stats().tasks, 0);
}

#[test]
fn a_panicking_batch_still_wakes_the_host_for_committed_writes() {
    let wakes = counting_waker();
    let root = Scope::new_root();
    let value = root.signal(0);
    let seen = Log::new();
    let observer = seen.clone();
    root.effect(move || observer.push(value.get()));

    let panic = std::panic::catch_unwind(|| {
        batch(|| {
            value.set(1);
            panic!("app stopped updating");
        });
    });
    assert!(panic.is_err());
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    Runtime::flush();
    assert_eq!(seen.take(), [0, 1]);
}

#[test]
fn a_surviving_sender_does_not_hold_the_closed_hosts_waker_alive() {
    let resource = Arc::new(());
    let captured = resource.clone();
    let sender = std::thread::spawn(move || {
        Runtime::set_waker(Arc::new(move || {
            std::hint::black_box(&captured);
        }));
        Scope::new_root().signal(0).sender()
    })
    .join()
    .expect("UI thread finished");

    assert!(!sender.set(1));
    assert_eq!(Arc::strong_count(&resource), 1);
}
