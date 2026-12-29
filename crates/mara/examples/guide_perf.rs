//! Measuring layout, paint, reactive counts, and frame damage.

use mara::prelude::*;
use mara::reactive::Runtime;
use mara_testing::{Damage, TestApp};

pub fn view(cx: Scope) -> Element {
    let count = cx.signal(0);
    column()
        .padding(20.0)
        .gap(10.0)
        .child(text_rx(move || format!("Count: {}", count.get())))
        .child(
            button("Increment")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
        )
}

pub fn run_headless() {
    let mut app = TestApp::builder().size(320.0, 160.0).build(view);
    app.assert_idle();

    let before_ui = app.stats();
    let before_rt = Runtime::stats();
    app.click("Increment");
    let after_ui = app.stats();
    let after_rt = Runtime::stats();

    assert_eq!(after_rt.nodes, before_rt.nodes);
    assert!(after_ui.paint_passes >= before_ui.paint_passes);
    assert_ne!(*app.last_damage(), Damage::Full);
    app.advance(500);
    app.assert_idle();
}

fn main() -> mara::Result<()> {
    run_headless();
    println!("ui: {:?}", mara::reactive::Runtime::stats());
    Ok(())
}
