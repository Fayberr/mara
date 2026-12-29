//! Load-independent costs of the vault workspace, checked by `tools/bench`.

#[path = "../../tests/budget/measure.rs"]
mod measure;

use crate::build_app;
use mara::prelude::Point;
use mara_testing::{TestApp, test_id};

#[test]
#[ignore = "run by tools/bench in release mode"]
fn budget() {
    let mut app = measure::start("vault", || {
        let mut app = TestApp::builder()
            .size(1200.0, 780.0)
            .verify_damage(false)
            .build(|cx| build_app(cx, false, true, false));
        app.render();
        app
    });
    app.advance(300);

    measure::per_frame("vault", "hover", 40, |i| {
        app.move_to(330.0, 150.0 + (i % 10) as f32 * 52.0);
    });
    measure::per_frame("vault", "scroll", 40, |i| {
        let step = if (i / 10) % 2 == 0 { -40.0 } else { 40.0 };
        app.scroll(test_id("item-list"), Point::new(0.0, step));
    });
    // One frame a second: the one-time code ring is the only thing that moves.
    measure::per_frame("vault", "moving", 20, |_| app.advance(1000));
    app.click(test_id("search-input"));
    let letters: Vec<String> = "github mail bank admin "
        .chars()
        .map(String::from)
        .collect();
    measure::per_frame("vault", "typing", 40, |i| {
        app.type_text(&letters[i % letters.len()]);
    });
}
