//! Disposed handles, borrow conflicts, cycles and panics.

mod common;

use common::{Log, panic_message};
use mara_reactive::{Memo, Runtime, Scope, batch, effect, signal};
use std::cell::Cell;
use std::rc::Rc;

fn here(line: u32) -> String {
    format!("{}:{line}:", file!())
}

#[test]
fn disposed_handles_panic_on_get_and_ignore_writes() {
    let cx = Scope::new_root();
    let signal_line = line!() + 1;
    let n = cx.signal(1);
    let memo_line = line!() + 1;
    let m = cx.memo(move || n.get());
    assert_eq!(m.get(), 1);
    cx.dispose();

    assert_eq!(n.try_get(), None);
    assert_eq!(m.try_get(), None);
    assert!(!n.set(2));
    assert!(!n.update(|_| unreachable!()));

    let read_line = line!() + 2;
    let message = panic_message(|| {
        n.get();
    });
    assert!(message.contains("disposed"), "{message}");
    assert!(message.contains(&here(signal_line)), "{message}");
    assert!(message.contains(&here(read_line)), "{message}");

    let read_line = line!() + 2;
    let message = panic_message(|| {
        m.get();
    });
    assert!(message.contains(&here(memo_line)), "{message}");
    assert!(message.contains(&here(read_line)), "{message}");
}

#[test]
fn a_reused_slot_does_not_alias_the_old_handle() {
    let root = Scope::new_root();
    let first = root.child_scope();
    let old = first.signal(1);
    let old_scope = first;
    first.dispose();
    // The arena hands the freed slots out again.
    let second = root.child_scope();
    let new = second.signal(2);
    assert_ne!(old, new);
    assert_eq!(old.try_get(), None);
    assert!(!old.set(9));
    assert_eq!(new.get(), 2);
    old_scope.dispose();
    assert!(second.is_alive());
    assert_eq!(old_scope.signal(3).try_get(), None);
}

#[test]
fn reading_a_signal_while_updating_it_is_explained() {
    let cx = Scope::new_root();
    let line = line!() + 1;
    let n = cx.signal(1);
    let message = panic_message(|| {
        n.update(|_| {
            n.get();
        });
    });
    assert!(message.contains("while it is being updated"), "{message}");
    assert!(message.contains(&here(line)), "{message}");
    assert!(!message.contains("RefCell"), "{message}");

    let message = panic_message(|| {
        n.with(|_| {
            n.set(2);
        })
    });
    assert!(message.contains("while it is being read"), "{message}");

    // Both left the signal usable.
    assert!(n.set(3));
    assert_eq!(n.get(), 3);
}

#[test]
fn a_memo_may_be_recomputed_while_its_old_value_is_borrowed() {
    let cx = Scope::new_root();
    let n = cx.signal(1);
    let m = cx.memo(move || n.get() * 2);
    m.with(|old| {
        n.set(5);
        assert_eq!(m.get(), 10);
        assert_eq!(*old, 2);
    });
}

#[test]
fn a_memo_depending_on_itself_is_reported() {
    let cx = Scope::new_root();
    let slot: Rc<Cell<Option<Memo<i32>>>> = Rc::default();
    let inner = slot.clone();
    let line = line!() + 1;
    let m = cx.memo(move || inner.get().map_or(0, |me| me.get() + 1));
    slot.set(Some(m));
    let message = panic_message(|| {
        m.get();
    });
    assert!(message.contains("depends on itself"), "{message}");
    assert!(message.contains(&here(line)), "{message}");
}

#[test]
fn an_effect_cycle_is_reported_and_the_runtime_recovers() {
    let cx = Scope::new_root();
    let a = cx.signal(0);
    let b = cx.signal(0);
    let enabled = cx.signal(false);
    let log = Log::new();
    let seen = log.clone();
    let bystander = line!() + 1;
    cx.effect(move || seen.push(a.get()));
    let first = line!() + 1;
    cx.effect(move || {
        if enabled.get() {
            b.set(a.get() + 1);
        }
    });
    let second = line!() + 1;
    cx.effect(move || {
        if enabled.get() {
            a.set(b.get() + 1);
        }
    });
    Runtime::flush();
    enabled.set(true);
    let message = panic_message(Runtime::flush);
    assert!(message.contains("reactive cycle"), "{message}");
    assert!(
        message.contains(&here(first)) || message.contains(&here(second)),
        "{message}"
    );
    assert!(!message.contains(&here(bystander)), "{message}");
    assert!(!Runtime::has_pending_work());

    enabled.set(false);
    Runtime::flush();
    log.take();
    a.set(-5);
    Runtime::flush();
    assert_eq!(log.take(), [-5]);
}

#[test]
fn effects_stay_subscribed_through_memos_after_a_cycle() {
    let cx = Scope::new_root();
    let a = cx.signal(0);
    let b = cx.signal(0);
    let a_memo = cx.memo(move || a.get());
    let b_memo = cx.memo(move || b.get());
    let enabled = cx.signal(false);
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || {
        let v = a_memo.get();
        seen.push(("a", v));
        if enabled.get() {
            b.set(v + 1);
        }
    });
    let seen = log.clone();
    cx.effect(move || {
        let v = b_memo.get();
        seen.push(("b", v));
        if enabled.get() {
            a.set(v + 1);
        }
    });
    batch(|| {});
    for _ in 0..2 {
        enabled.set(true);
        assert!(panic_message(Runtime::flush).contains("reactive cycle"));
        enabled.set(false);
        Runtime::flush();
        log.take();
        // The abort left both memos stale in one of the two chains.
        a.set(-1);
        b.set(-2);
        Runtime::flush();
        assert_eq!(log.take(), [("a", -1), ("b", -2)]);
    }
}

#[test]
fn a_panicking_effect_leaves_the_runtime_usable() {
    let cx = Scope::new_root();
    let n = cx.signal(0);
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || {
        let v = n.get();
        signal(v);
        assert!(v != 1, "boom");
        seen.push(("fragile", v));
    });
    let seen = log.clone();
    cx.effect(move || seen.push(("steady", n.get())));
    log.take();

    let message = panic_message(|| {
        batch(|| n.set(1));
    });
    assert!(message.contains("boom"), "{message}");
    assert!(Runtime::has_pending_work(), "the other effect still waits");
    assert_eq!(Scope::current(), None);
    Runtime::flush();
    assert_eq!(log.take(), [("steady", 1)]);

    batch(|| n.set(2));
    assert_eq!(log.take(), [("fragile", 2), ("steady", 2)]);
    cx.dispose();
    assert_eq!(Runtime::stats().nodes, 0);
    assert_eq!(Runtime::stats().scopes, 0);
}

#[test]
fn a_panicking_memo_is_retried_and_its_readers_recover() {
    let cx = Scope::new_root();
    let n = cx.signal(0);
    let checked = cx.memo(move || {
        let v = n.get();
        assert!(v % 2 == 0, "odd input");
        v
    });
    let through = cx.memo(move || checked.get() + 1);
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || seen.push(through.get()));
    log.take();

    n.set(1);
    assert!(panic_message(Runtime::flush).contains("odd input"));
    assert!(
        panic_message(|| {
            through.get();
        })
        .contains("odd input")
    );
    for good in [4, 6] {
        n.set(good);
        Runtime::flush();
        assert_eq!(log.take(), [good + 1]);
    }
}

#[test]
fn an_effect_whose_first_memo_read_panics_still_recovers() {
    let cx = Scope::new_root();
    let n = cx.signal(1);
    let checked = cx.memo(move || {
        let v = n.get();
        assert!(v % 2 == 0, "odd input");
        v
    });
    let log = Log::new();
    let seen = log.clone();
    let message = panic_message(|| cx.effect(move || seen.push(checked.get())));
    assert!(message.contains("odd input"));
    n.set(8);
    Runtime::flush();
    assert_eq!(log.take(), [8]);
}

#[test]
fn a_panicking_cleanup_does_not_stop_disposal() {
    let cx = Scope::new_root();
    let child = cx.child_scope();
    let log = Log::new();
    let seen = log.clone();
    cx.on_cleanup(move || seen.push("parent"));
    child.on_cleanup(|| panic!("cleanup failed"));
    let message = panic_message(|| cx.dispose());
    assert!(message.contains("cleanup failed"));
    assert_eq!(log.take(), ["parent"]);
    assert_eq!(Runtime::stats().scopes, 0);
    // Flushing works again, so no disposal is still considered running.
    let cx = Scope::new_root();
    let n = cx.signal(0);
    let seen = log.clone();
    cx.effect(move || {
        n.get();
        seen.push("ran");
    });
    batch(|| n.set(1));
    assert_eq!(log.take(), ["ran", "ran"]);
}

#[test]
fn free_functions_need_an_owner() {
    let line = line!() + 1;
    let message = panic_message(|| effect(|| {}));
    assert!(message.contains("outside any scope"), "{message}");
    assert!(message.contains(&here(line)), "{message}");
}
