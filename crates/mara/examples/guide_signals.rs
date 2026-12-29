//! Signals, memos, effects, batching, cleanup, and ownership.

use mara::prelude::*;
use mara::reactive::{Runtime, batch, untrack};

pub fn view(cx: Scope) -> Element {
    let first = cx.signal(String::from("Ada"));
    let last = cx.signal(String::from("Lovelace"));
    let full = cx.memo(move || format!("{} {}", first.get(), last.get()));
    let runs = cx.signal(0u32);

    cx.effect(move || {
        let _name = full.get();
        untrack(|| {
            runs.update(|n| *n += 1);
        });
    });

    cx.on_cleanup(|| {
        // Runs when this view unmounts.
    });

    column()
        .padding(20.0)
        .gap(10.0)
        .child(text_rx(full).font_size(20.0))
        .child(text_rx(move || format!("Effect runs: {}", runs.get())))
        .child(button("Rename").primary().on_click(move || {
            batch(|| {
                first.set("Grace".into());
                last.set("Hopper".into());
            });
        }))
}

pub fn run_headless() {
    let mut app = mara_testing::TestApp::new(view);
    assert!(app.find("Ada Lovelace").is_some());
    assert!(app.find("Effect runs: 1").is_some());
    app.click("Rename");
    Runtime::flush();
    assert!(app.find("Grace Hopper").is_some());
    assert!(app.find("Effect runs: 2").is_some());
    app.advance(500);
    app.assert_idle();
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Signals").size(400.0, 220.0), view)
        .run()
}
