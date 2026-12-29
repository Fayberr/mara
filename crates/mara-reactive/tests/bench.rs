//! Timings, not assertions about speed. Run with:
//! `scripts/cargo test --release -p mara-reactive --test bench -- --ignored --nocapture`

use mara_reactive::{Runtime, Scope};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

const ROUNDS: u32 = 5;

/// Sets every signal to a new value and flushes, keeping the best round.
fn measure(label: &str, runs: &Cell<u64>, expected: u64, mut write: impl FnMut(u32)) {
    let mut set = f64::MAX;
    let mut flush = f64::MAX;
    for round in 1..=ROUNDS {
        runs.set(0);
        let start = Instant::now();
        write(round);
        let written = start.elapsed();
        Runtime::flush();
        let total = start.elapsed();
        assert_eq!(runs.get(), expected);
        set = set.min(written.as_secs_f64() * 1e3);
        flush = flush.min((total - written).as_secs_f64() * 1e3);
    }
    println!("{label}: set {set:.2} ms, flush {flush:.2} ms (best of {ROUNDS})");
}

#[test]
#[ignore = "benchmark"]
fn set_and_flush() {
    let runs = Rc::new(Cell::new(0u64));

    let cx = Scope::new_root();
    let signals: Vec<_> = (0..100_000).map(|_| cx.signal(0u32)).collect();
    let start = Instant::now();
    for &s in &signals {
        let runs = runs.clone();
        cx.effect(move || {
            s.get();
            runs.set(runs.get() + 1);
        });
    }
    println!(
        "create 100k effects: {:.2} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    measure("100k signals, 1 effect each", &runs, 100_000, |round| {
        for s in &signals {
            s.set(round);
        }
    });
    let start = Instant::now();
    cx.dispose();
    println!(
        "dispose them: {:.2} ms",
        start.elapsed().as_secs_f64() * 1e3
    );

    let cx = Scope::new_root();
    let one = cx.signal(0u32);
    for _ in 0..10_000 {
        let runs = runs.clone();
        cx.effect(move || {
            one.get();
            runs.set(runs.get() + 1);
        });
    }
    measure("1 signal, 10k effects", &runs, 10_000, |round| {
        one.set(round);
    });
}
