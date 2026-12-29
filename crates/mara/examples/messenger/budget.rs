//! Load-independent costs of the messenger: instructions, allocations and live
//! heap, measured headless in release.
//!
//! `scripts/cargo test --release -p mara --example messenger -- --ignored --exact budget::budget --nocapture`

#[path = "../../tests/budget/measure.rs"]
mod measure;

use crate::server::{BIG_CHANNEL, Config};
use crate::tests::harness::{Alder, quiet};
use mara::prelude::*;
use mara_testing::{Wakeup, test_id};

fn kib(bytes: u64) -> f64 {
    bytes as f64 / 1024.0
}

/// Ten minutes of made-up traffic, four times over, with the heap after each.
fn soak() {
    let config = Config {
        traffic: true,
        pace: 1000,
        ..quiet()
    };
    let mut a = Alder::start(1280.0, 820.0, 1.0, false, config);
    measure::report("messenger", "soak_start_kib", kib(measure::live_bytes()));
    for round in 1..=4 {
        for _ in 0..60 {
            a.pass(10_000);
        }
        let loaded = a.client.main.data.with_untracked(|d| d.messages.len());
        measure::report(
            "messenger",
            &format!("soak_{}0min_kib", round),
            kib(measure::live_bytes()),
        );
        measure::report(
            "messenger",
            &format!("soak_{}0min_rows", round),
            loaded as f64,
        );
        measure::report(
            "messenger",
            &format!("soak_{}0min_scopes", round),
            mara::reactive::Runtime::stats().scopes as f64,
        );
    }
}

#[test]
#[ignore = "run in release mode"]
fn budget() {
    // The pictures stand for what the network delivers.
    crate::art::prepare();
    let mut a = measure::start("messenger", || {
        Alder::mount(1280.0, 820.0, 1.0, false, quiet())
    });
    // The first answers: communities, channels and the first page of the big
    // channel.
    let mut counter = measure::Instructions::open();
    let before = counter.read();
    a.pass(400);
    if let Some((after, before)) = counter.read().zip(before) {
        measure::report(
            "messenger",
            "ready_kinstr",
            (after - before) as f64 / 1000.0,
        );
    }
    let after_start = measure::live_bytes();
    measure::report("messenger", "live_after_start_kib", kib(after_start));
    // Idle: nothing may wake the app.
    a.app.advance(30_000);
    measure::report(
        "messenger",
        "busy_at_rest",
        f64::from(!matches!(a.app.wakeup(), Wakeup::Idle)),
    );

    a.app.click(test_id("composer"));
    let letters: Vec<String> = "The ferry is booked for nine, bring the field kit. "
        .chars()
        .map(String::from)
        .collect();
    measure::per_frame("messenger", "typing", 40, |i| {
        a.app.type_text(&letters[i % letters.len()]);
    });
    measure::per_frame("messenger", "scroll", 60, |i| {
        let step = if (i / 20) % 2 == 0 { 120.0 } else { -120.0 };
        a.app.scroll(test_id("timeline"), Point::new(0.0, step));
    });
    // Scrolling far into history, with pages loading and leaving.
    measure::per_frame("messenger", "scroll_paging", 40, |_| {
        a.app.scroll(test_id("timeline"), Point::new(0.0, 900.0));
        let events = a.link.pass(100);
        a.client.apply(events);
        a.app.advance(16);
    });
    a.client.main.jump_to_latest(a.client);
    a.pass(800);
    measure::report(
        "messenger",
        "live_after_scrolling_kib",
        kib(measure::live_bytes()),
    );

    measure::per_frame("messenger", "arrive", 40, |i| {
        let message = crate::server::test_message(BIG_CHANNEL, 200_000 + i as u32);
        a.client.apply(vec![crate::server::Event::Arrived {
            message,
            thread: None,
        }]);
        a.app.advance(16);
    });

    // Somebody among the 20,000 members changes status, with the list open.
    measure::per_frame("messenger", "presence", 10, |i| {
        let status = if i % 2 == 0 {
            crate::server::Status::Away
        } else {
            crate::server::Status::Online
        };
        a.client
            .apply(vec![crate::server::Event::Presence(vec![(41, status)])]);
        a.app.advance(16);
    });

    let channels: Vec<u32> = a.client.community(0).map_or_else(Vec::new, |c| {
        c.categories
            .iter()
            .flat_map(|k| k.channels.iter().copied())
            .filter(|&id| {
                a.client
                    .channel(id)
                    .is_some_and(|c| c.kind == crate::server::ChannelKind::Text)
            })
            .take(6)
            .collect()
    });
    // Visit each once, so that the measured switches come from the cache.
    for &id in &channels {
        a.client.open(a.client.main, id);
        a.pass(300);
    }
    measure::per_frame("messenger", "switch_cached", 30, |i| {
        a.client.open(a.client.main, channels[i % channels.len()]);
        a.app.advance(16);
    });
    a.client.open(a.client.main, BIG_CHANNEL);
    a.pass(800);
    measure::report(
        "messenger",
        "live_after_switching_kib",
        kib(measure::live_bytes()),
    );
    drop(a);
    // Profiling one scenario: the soak run would drown it.
    if std::env::var_os("MARA_BUDGET_ONLY").is_none() {
        soak();
    }
}
