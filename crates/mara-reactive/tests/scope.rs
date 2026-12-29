//! Ownership: disposal order, reentrancy, context, leaks.

mod common;

use common::Log;
use mara_reactive::{
    Runtime, Scope, batch, effect, on_cleanup, provide_context, signal, use_context, with_owner,
};

#[test]
fn nested_disposal_runs_children_first_and_cleanups_newest_first() {
    let log = Log::new();
    let note = |log: &Log<&'static str>, text| {
        let log = log.clone();
        move || log.push(text)
    };
    let root = Scope::new_root();
    root.on_cleanup(note(&log, "root"));
    let a = root.child_scope();
    a.on_cleanup(note(&log, "a1"));
    a.on_cleanup(note(&log, "a2"));
    let a_child = a.child_scope();
    a_child.on_cleanup(note(&log, "a.child"));
    let b = root.child_scope();
    b.on_cleanup(note(&log, "b"));
    root.dispose();
    assert_eq!(log.take(), ["b", "a.child", "a2", "a1", "root"]);
    assert!(!a_child.is_alive());
    root.dispose();
    assert!(log.take().is_empty());
}

#[test]
fn cleanups_see_parents_but_not_their_own_signals() {
    let root = Scope::new_root();
    let parent = root.signal(1);
    let child = root.child_scope();
    let own = child.signal(2);
    let log = Log::new();
    let seen = log.clone();
    child.on_cleanup(move || seen.push((parent.try_get(), own.try_get())));
    root.dispose();
    assert_eq!(log.take(), [(Some(1), None)]);
}

#[test]
fn disposing_removes_siblings_in_any_position() {
    let root = Scope::new_root();
    let log = Log::new();
    let children: Vec<_> = (0..5)
        .map(|i| {
            let c = root.child_scope();
            let log = log.clone();
            c.on_cleanup(move || log.push(i));
            c
        })
        .collect();
    for i in [2, 0, 4] {
        children[i].dispose();
    }
    log.take();
    let late = root.child_scope();
    let l = log.clone();
    late.on_cleanup(move || l.push(9));
    root.dispose();
    assert_eq!(log.take(), [9, 3, 1]);
}

#[test]
fn an_effect_disposed_during_a_flush_does_not_run() {
    let root = Scope::new_root();
    let visible = root.signal(true);
    let item = root.signal(Some(1));
    let child = root.child_scope();
    let log = Log::new();
    root.effect(move || {
        if !visible.get() {
            child.dispose();
        }
    });
    let seen = log.clone();
    child.effect(move || {
        let item = item.get().expect("must be disposed before the item goes");
        seen.push(item);
    });
    batch(|| {
        item.set(None);
        visible.set(false);
    });
    assert_eq!(log.take(), [1]);
    assert!(!Runtime::has_pending_work());
}

#[test]
fn a_parent_effect_runs_before_a_child_effect_queued_in_the_same_round() {
    let root = Scope::new_root();
    let tick = root.signal(0);
    let gate = root.signal(true);
    let item = root.signal(Some(1));
    let child = root.child_scope();
    let log = Log::new();
    let go = root.signal(0);
    // Writes from here queue the gate effect while the round is running.
    root.effect(move || {
        if go.get() == 1 {
            gate.set(false);
            item.set(None);
        }
    });
    root.effect(move || {
        if !gate.get() {
            child.dispose();
        }
    });
    let seen = log.clone();
    child.effect(move || {
        tick.get();
        seen.push(item.get().expect("parent effect has to run first"));
    });
    batch(|| {
        go.set(1);
        tick.set(1);
    });
    assert_eq!(log.take(), [1]);
}

#[test]
fn an_effect_may_dispose_its_own_scope() {
    let root = Scope::new_root();
    let outside = root.signal(0);
    let scope = root.child_scope();
    let inside = scope.signal(0);
    let log = Log::new();
    let seen = log.clone();
    let before = Runtime::stats();
    scope.effect(move || {
        let n = outside.get();
        seen.push(n);
        if n == 1 {
            scope.dispose();
            // Still running: everything it does now must be inert.
            assert_eq!(inside.try_get(), None);
            assert_eq!(scope.signal(5).try_get(), None);
            assert_eq!(signal(6).try_get(), None);
            scope.effect(|| unreachable!("disposed scopes run no effects"));
            let seen = seen.clone();
            on_cleanup(move || seen.push(100));
            outside.get();
        }
    });
    outside.set(1);
    Runtime::flush();
    assert_eq!(log.take(), [0, 1, 100]);
    outside.set(2);
    Runtime::flush();
    assert!(log.take().is_empty());
    assert_eq!(Runtime::stats().scopes, before.scopes - 1);
    assert_eq!(Runtime::stats().subscriptions, 0);
}

#[test]
fn an_effect_disposes_its_scope_on_the_first_run() {
    let root = Scope::new_root();
    let child = root.child_scope();
    let n = root.signal(0);
    let before = Runtime::stats().nodes;
    child.effect(move || {
        n.get();
        child.dispose();
        n.get();
    });
    assert!(!child.is_alive());
    assert_eq!(Runtime::stats().nodes, before);
    assert_eq!(Runtime::stats().subscriptions, 0);
}

#[test]
fn a_cleanup_may_dispose_an_ancestor() {
    let root = Scope::new_root();
    let middle = root.child_scope();
    let leaf = middle.child_scope();
    let _sibling = middle.child_scope();
    leaf.on_cleanup(move || root.dispose());
    let before = Runtime::stats().scopes;
    middle.dispose();
    assert!(!root.is_alive());
    assert_eq!(Runtime::stats().scopes, before - 4);
}

#[test]
fn what_an_effect_creates_is_released_before_it_runs_again() {
    let root = Scope::new_root();
    let n = root.signal(0);
    let shared = root.signal(0);
    let log = Log::new();
    let seen = log.clone();
    root.effect(move || {
        let run = n.get();
        let local = signal(run);
        let seen = seen.clone();
        on_cleanup({
            let seen = seen.clone();
            move || seen.push(format!("cleanup {run}"))
        });
        effect(move || seen.push(format!("inner {run} {} {}", local.get(), shared.get())));
    });
    let stats = Runtime::stats();
    assert_eq!(log.take(), ["inner 0 0 0"]);
    n.set(1);
    Runtime::flush();
    assert_eq!(log.take(), ["cleanup 0", "inner 1 1 0"]);
    assert_eq!(Runtime::stats(), stats);
    shared.set(5);
    Runtime::flush();
    assert_eq!(log.take(), ["inner 1 1 5"], "the old inner effect is gone");
}

#[test]
fn context_is_found_through_parents_and_can_be_shadowed() {
    #[derive(Clone, PartialEq, Debug)]
    struct Theme(&'static str);
    let root = Scope::new_root();
    root.provide_context(Theme("light"));
    root.provide_context(7u32);
    let child = root.child_scope();
    let grandchild = child.child_scope();
    assert_eq!(grandchild.use_context::<Theme>(), Some(Theme("light")));
    child.provide_context(Theme("dark"));
    assert_eq!(grandchild.use_context::<Theme>(), Some(Theme("dark")));
    assert_eq!(grandchild.use_context::<u32>(), Some(7));
    assert_eq!(root.use_context::<Theme>(), Some(Theme("light")));
    assert_eq!(root.use_context::<i8>(), None);

    let log = Log::new();
    let seen = log.clone();
    with_owner(grandchild, || {
        effect(move || {
            provide_context(1u8);
            seen.push((use_context::<Theme>(), use_context::<u8>()));
        });
    });
    assert_eq!(log.take(), [(Some(Theme("dark")), Some(1))]);
}

#[test]
fn with_owner_releases_what_a_handler_creates() {
    let node = Scope::new_root();
    let watched = node.signal(1);
    let log = Log::new();
    let seen = log.clone();
    let made = with_owner(node, || {
        assert_eq!(Scope::current(), Some(node));
        signal(2)
    });
    assert_eq!(Scope::current(), None);
    node.effect(move || {
        // A handler called from an effect must not add dependencies to it.
        with_owner(node, || seen.push(watched.get()));
    });
    watched.set(3);
    Runtime::flush();
    assert_eq!(log.take(), [1]);
    node.dispose();
    assert_eq!(made.try_get(), None);
}

#[test]
fn ten_thousand_mounts_leave_nothing_behind() {
    let root = Scope::new_root();
    let global = root.signal(0);
    Runtime::flush();
    let before = Runtime::stats();
    for i in 0..10_000 {
        let row = root.child_scope();
        row.provide_context(i);
        let local = row.signal(i);
        let double = row.memo(move || local.get() + global.get());
        let inner = row.child_scope();
        inner.effect(move || {
            let tmp = signal(double.get());
            effect(move || {
                tmp.get();
            });
        });
        row.spawn(std::future::pending());
        global.set(i);
        Runtime::flush();
        Runtime::poll_tasks();
        row.dispose();
    }
    assert_eq!(Runtime::stats(), before);
    assert!(!Runtime::has_pending_work());
}

#[test]
fn many_siblings_dispose_and_a_deep_tree_does_not_overflow() {
    let root = Scope::new_root();
    let before = Runtime::stats().scopes;
    let siblings: Vec<_> = (0..10_000).map(|_| root.child_scope()).collect();
    for scope in siblings {
        scope.dispose();
    }
    let top = root.child_scope();
    let mut scope = top;
    for _ in 0..200_000 {
        scope = scope.child_scope();
    }
    top.dispose();
    assert_eq!(Runtime::stats().scopes, before);
}
