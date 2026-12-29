//! Propagation: ordering, glitches, dependencies, batching.

mod common;

use common::Log;
use mara_reactive::{Reactive, Runtime, Scope, batch, untrack};

#[test]
fn diamond_runs_the_effect_once_and_never_sees_a_glitch() {
    let cx = Scope::new_root();
    let a = cx.signal(1);
    let left = cx.memo(move || a.get() * 10);
    let right = cx.memo(move || a.get() * 100);
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || seen.push((a.get(), left.get(), right.get())));
    assert_eq!(log.take(), [(1, 10, 100)]);

    a.set(2);
    assert!(log.take().is_empty(), "writes alone run nothing");
    Runtime::flush();
    assert_eq!(log.take(), [(2, 20, 200)]);
    Runtime::flush();
    assert!(log.take().is_empty());
}

#[test]
fn uneven_diamond_updates_the_long_branch_first() {
    let cx = Scope::new_root();
    let a = cx.signal(1);
    let b = cx.memo(move || a.get() + 1);
    let c = cx.memo(move || b.get() + 1);
    let d = cx.memo(move || c.get() + 1);
    let runs = Log::new();
    let r = runs.clone();
    let sum = cx.memo(move || {
        r.push(());
        a.get() + d.get()
    });
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || seen.push(sum.get()));
    runs.take();
    a.set(10);
    Runtime::flush();
    assert_eq!(log.take(), [5, 23]);
    assert_eq!(runs.take().len(), 1);
}

#[test]
fn dynamic_dependencies_unsubscribe() {
    let cx = Scope::new_root();
    let use_left = cx.signal(true);
    let left = cx.signal("l");
    let right = cx.signal("r");
    let log = Log::new();
    let seen = log.clone();
    let before = Runtime::stats().subscriptions;
    cx.effect(move || {
        seen.push(if use_left.get() {
            left.get()
        } else {
            right.get()
        });
    });
    assert_eq!(Runtime::stats().subscriptions - before, 2);
    right.set("r2");
    Runtime::flush();
    assert_eq!(log.take(), ["l"]);

    use_left.set(false);
    Runtime::flush();
    assert_eq!(log.take(), ["r2"]);
    left.set("l2");
    assert!(!Runtime::has_pending_work());
    Runtime::flush();
    assert!(log.take().is_empty());
    assert_eq!(Runtime::stats().subscriptions - before, 2);
}

#[test]
fn an_abandoned_branch_is_not_computed() {
    let cx = Scope::new_root();
    let items = cx.signal(vec![1]);
    let empty = cx.memo(move || items.with(Vec::is_empty));
    let first = cx.memo(move || items.with(|i| i[0]));
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || seen.push(if empty.get() { 0 } else { first.get() }));
    items.set(vec![]);
    // Updating `first` before noticing that `empty` changed would panic.
    Runtime::flush();
    assert_eq!(log.take(), [1, 0]);
}

#[test]
fn equal_memo_values_stop_propagation() {
    let cx = Scope::new_root();
    let n = cx.signal(1);
    let computes = Log::new();
    let c = computes.clone();
    let odd = cx.memo(move || {
        c.push("odd");
        n.get() % 2 == 1
    });
    let c = computes.clone();
    let label = cx.memo(move || {
        c.push("label");
        if odd.get() { "odd" } else { "even" }
    });
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || seen.push(label.get()));
    log.take();
    computes.take();

    n.set(3);
    Runtime::flush();
    assert_eq!(computes.take(), ["odd"]);
    assert!(log.take().is_empty());

    n.set(4);
    Runtime::flush();
    assert_eq!(computes.take(), ["odd", "label"]);
    assert_eq!(log.take(), ["even"]);
}

#[test]
fn memos_are_lazy_and_current_without_a_flush() {
    let cx = Scope::new_root();
    let n = cx.signal(1);
    let runs = Log::new();
    let r = runs.clone();
    let double = cx.memo(move || {
        r.push(());
        n.get() * 2
    });
    assert_eq!(runs.take().len(), 0);
    assert_eq!(double.get(), 2);
    assert_eq!(double.get(), 2);
    assert_eq!(runs.take().len(), 1);
    n.set(4);
    n.set(5);
    assert_eq!(runs.take().len(), 0);
    assert_eq!(double.get(), 10);
    assert_eq!(runs.take().len(), 1);
}

#[test]
fn batch_runs_effects_once_at_the_outermost_end() {
    let cx = Scope::new_root();
    let a = cx.signal(1);
    let b = cx.signal(1);
    let sum = cx.memo(move || a.get() + b.get());
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || seen.push(a.get() * 100 + b.get()));
    log.take();
    batch(|| {
        a.set(2);
        batch(|| b.set(3));
        assert!(log.take().is_empty());
        assert_eq!(sum.get(), 5, "reads inside a batch are current");
        a.set(4);
    });
    assert_eq!(log.take(), [403]);
}

#[test]
fn an_explicit_flush_cannot_publish_half_of_a_batch() {
    let root = Scope::new_root();
    let (a, b) = (root.signal(0), root.signal(0));
    let log = Log::new();
    let seen = log.clone();
    root.effect(move || seen.push((a.get(), b.get())));
    log.take();

    batch(|| {
        a.set(1);
        Runtime::flush();
        b.set(1);
    });

    assert_eq!(log.take(), [(1, 1)]);
}

#[test]
fn untracked_reads_do_not_subscribe() {
    let cx = Scope::new_root();
    let a = cx.signal(1);
    let b = cx.signal(2);
    let c = cx.signal(3);
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || {
        seen.push(a.get() + b.get_untracked() + untrack(|| c.get()));
    });
    b.set(20);
    c.set(30);
    Runtime::flush();
    assert_eq!(log.take(), [6]);
    a.set(10);
    Runtime::flush();
    assert_eq!(log.take(), [60]);
}

#[test]
fn effects_run_in_creation_order() {
    let cx = Scope::new_root();
    let a = cx.signal(0);
    let b = cx.signal(0);
    let log = Log::new();
    let seen = log.clone();
    cx.effect(move || seen.push(("first", b.get())));
    let seen = log.clone();
    cx.effect(move || seen.push(("second", a.get())));
    log.take();
    batch(|| {
        a.set(1);
        b.set(1);
    });
    assert_eq!(log.take(), [("first", 1), ("second", 1)]);
}

#[test]
fn a_chain_of_effects_settles_in_one_flush() {
    let cx = Scope::new_root();
    let links: Vec<_> = (0..500).map(|_| cx.signal(0)).collect();
    for pair in links.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        cx.effect(move || {
            to.set(from.get());
        });
    }
    Runtime::flush();
    links[0].set(7);
    Runtime::flush();
    assert_eq!(links[499].get_untracked(), 7);
}

#[test]
fn an_effect_reading_many_writers_reruns_only_once() {
    let cx = Scope::new_root();
    let go = cx.signal(0);
    let outputs: Vec<_> = (0..300).map(|_| cx.signal(0)).collect();
    let runs = Log::new();
    let r = runs.clone();
    let all = outputs.clone();
    // Created before the writers, so it runs before them.
    cx.effect(move || {
        go.get();
        r.push(all.iter().map(|s| s.get()).sum::<i32>());
    });
    for out in outputs {
        cx.effect(move || {
            out.set(go.get());
        });
    }
    Runtime::flush();
    runs.take();
    go.set(1);
    Runtime::flush();
    assert_eq!(runs.take(), [0, 300]);
}

#[test]
fn an_effect_may_write_what_it_reads_until_it_settles() {
    let cx = Scope::new_root();
    let n = cx.signal(0);
    cx.effect(move || {
        let v = n.get();
        if v < 10 {
            n.set(v + 1);
        }
    });
    assert!(Runtime::has_pending_work());
    Runtime::flush();
    assert_eq!(n.get(), 10);
    assert!(!Runtime::has_pending_work());
}

#[test]
fn reactive_accepts_closures_signals_and_memos() {
    fn watch(cx: Scope, source: impl Reactive<String>, log: Log<String>) {
        cx.effect(move || log.push(source.get()));
    }
    let cx = Scope::new_root();
    let name = cx.signal(String::from("a"));
    let upper = cx.memo(move || name.get().to_uppercase());
    let log = Log::new();
    watch(cx, name, log.clone());
    watch(cx, upper, log.clone());
    watch(cx, move || format!("{}!", name.get()), log.clone());
    log.take();
    name.set("b".into());
    Runtime::flush();
    assert_eq!(log.take(), ["b", "B", "b!"]);
}

/// Random graphs with branching memos, checked against direct evaluation.
#[test]
fn random_graphs_match_direct_evaluation() {
    #[derive(Clone, Copy)]
    struct Def {
        pick: usize,
        then: usize,
        other: usize,
    }
    fn eval(defs: &[Def], inputs: &[i64], i: usize) -> i64 {
        if i < inputs.len() {
            return inputs[i];
        }
        let d = defs[i - inputs.len()];
        let branch = if eval(defs, inputs, d.pick) % 2 == 0 {
            d.then
        } else {
            d.other
        };
        (eval(defs, inputs, branch) + eval(defs, inputs, d.pick)) % 7
    }

    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    const INPUTS: usize = 5;
    for _ in 0..300 {
        let cx = Scope::new_root();
        let mut inputs = [0i64; INPUTS];
        let signals: Vec<_> = inputs.iter().map(|&v| cx.signal(v)).collect();
        let mut nodes: Vec<Box<dyn Fn() -> i64>> = Vec::new();
        let mut handles = Vec::new();
        for &s in &signals {
            nodes.push(Box::new(move || s.get()));
            handles.push(None);
        }
        let mut defs = Vec::new();
        for i in INPUTS..INPUTS + 12 {
            let d = Def {
                pick: random(i),
                then: random(i),
                other: random(i),
            };
            defs.push(d);
            let source = |n: usize| (n < INPUTS).then(|| signals[n]);
            let (ps, ts, os) = (source(d.pick), source(d.then), source(d.other));
            let (pm, tm, om) = (handles[d.pick], handles[d.then], handles[d.other]);
            let read = |s: Option<mara_reactive::Signal<i64>>,
                        m: Option<mara_reactive::Memo<i64>>| {
                s.map(|s| s.get())
                    .or_else(|| m.map(|m| m.get()))
                    .unwrap_or_default()
            };
            let memo = cx.memo(move || {
                let p = read(ps, pm);
                let branch = if p % 2 == 0 {
                    read(ts, tm)
                } else {
                    read(os, om)
                };
                (branch + read(ps, pm)) % 7
            });
            handles.push(Some(memo));
            nodes.push(Box::new(move || memo.get()));
        }
        let log = Log::new();
        let watched: Vec<usize> = (0..4).map(|_| INPUTS + random(12)).collect();
        for (w, &index) in watched.iter().enumerate() {
            let memo = handles[index].expect("index is a memo");
            let log = log.clone();
            cx.effect(move || log.push((w, memo.get())));
        }
        log.take();
        let mut shown: Vec<i64> = watched.iter().map(|&i| eval(&defs, &inputs, i)).collect();
        for _ in 0..30 {
            batch(|| {
                for _ in 0..=random(3) {
                    let i = random(INPUTS);
                    inputs[i] = random(10) as i64;
                    signals[i].set(inputs[i]);
                    // A read in the middle of a batch must not break the flush.
                    if random(3) == 0 {
                        let n = random(nodes.len());
                        assert_eq!(nodes[n](), eval(&defs, &inputs, n));
                    }
                }
            });
            let mut ran = [false; 4];
            for (w, value) in log.take() {
                assert!(!ran[w], "effect ran twice in one flush");
                ran[w] = true;
                shown[w] = value;
            }
            for (w, &index) in watched.iter().enumerate() {
                assert_eq!(shown[w], eval(&defs, &inputs, index), "stale effect");
            }
        }
        cx.dispose();
        assert_eq!(Runtime::stats().subscriptions, 0);
    }
}

#[test]
fn a_partial_update_invalidates_a_memo_even_if_the_app_callback_panics() {
    let root = Scope::new_root();
    let value = root.signal(0);
    let twice = root.memo(move || value.get() * 2);
    assert_eq!(twice.get(), 0);

    let panic = std::panic::catch_unwind(|| {
        value.update(|v| {
            *v = 5;
            panic!("app stopped updating");
        });
    });
    assert!(panic.is_err());
    assert_eq!(value.get(), 5);
    assert_eq!(twice.get(), 10);
}

#[test]
fn disposing_a_signal_invalidates_readers_in_other_live_scopes() {
    let root = Scope::new_root();
    let child = root.child_scope();
    let value = child.signal(3);
    let observed = root.memo(move || value.try_get());
    assert_eq!(observed.get(), Some(3));

    child.dispose();

    assert_eq!(observed.get(), None);
}
