//! Timers in a window: the host sleeps until them and its clock drives them.

mod common;

use mara_reactive::sleep;
use mara_scene::host::Wakeup;
use mara_testing::TestApp;
use mara_ui::prelude::*;
use std::time::Duration;

const SEC: Duration = Duration::from_secs(1);

#[test]
fn a_timeout_wakes_the_window_exactly_then() {
    let mut app = TestApp::new(|cx| {
        let label = cx.signal("waiting");
        cx.timeout(3 * SEC, move || label.set("done"));
        text_rx(label)
    });
    let start = app.now();
    assert_eq!(app.wakeup(), Wakeup::At(start + 3 * SEC));
    app.advance(2_999);
    assert!(app.find("waiting").is_some());
    app.advance(1);
    assert!(app.find("done").is_some());
    app.assert_idle();
}

#[test]
fn an_interval_started_by_a_click_keeps_ticking_until_cancelled() {
    let mut app = TestApp::new(|cx| {
        let ticks = cx.signal(0);
        let running = cx.signal(None);
        column()
            .child(
                row()
                    .on_click(move || {
                        running.set(Some(cx.interval(SEC, move || ticks.update(|n| *n += 1))))
                    })
                    .child("Start"),
            )
            .child(
                row()
                    .on_click(move || {
                        if let Some(timer) = running.get_untracked() {
                            mara_reactive::TimerHandle::cancel(timer);
                        }
                    })
                    .child("Stop"),
            )
            .child(text_rx(move || format!("{} ticks", ticks.get())))
    });
    app.click("Start");
    app.advance(3_000);
    assert!(app.find("3 ticks").is_some(), "{}", app.tree());
    app.click("Stop");
    app.advance(5_000);
    assert!(app.find("3 ticks").is_some());
    app.assert_idle();
}

#[test]
fn a_hidden_row_takes_its_timers_along() {
    let mut app = TestApp::new(|cx| {
        let open = cx.signal(true);
        let fired = cx.signal(false);
        column()
            .child(row().on_click(move || open.set(false)).child("Close"))
            .child(show(open, move |cx| {
                cx.spawn(async move {
                    sleep(2 * SEC).await;
                    fired.set(true);
                });
                text("Open")
            }))
            .child(text_rx(move || format!("fired: {}", fired.get())))
    });
    app.advance(1_000);
    app.click("Close");
    app.advance(5_000);
    assert!(app.find("fired: false").is_some());
    app.assert_idle();
}

#[test]
fn sleep_and_now_follow_the_fake_clock() {
    let mut app = TestApp::new(|cx| {
        let label = cx.signal(String::new());
        let started = cx.now();
        cx.spawn(async move {
            sleep(90 * SEC).await;
            label.set(format!("{} s", (cx.now() - started).as_secs()));
        });
        text_rx(label)
    });
    app.advance(90_000);
    assert!(app.find("90 s").is_some(), "{}", app.tree());
}

#[test]
fn a_tooltip_style_timeout_inside_a_row_runs_with_the_row_as_owner() {
    let mut app = TestApp::new(|cx| {
        let saved = cx.signal(false);
        column()
            .child(
                row()
                    .on_click(move || {
                        saved.set(true);
                        cx.timeout(SEC, move || saved.set(false));
                    })
                    .child("Save"),
            )
            .child(show(saved, |_| text("Saved")))
    });
    app.click("Save");
    assert!(app.find("Saved").is_some());
    app.advance(1_100);
    assert!(app.find("Saved").is_none());
    app.assert_idle();
}
