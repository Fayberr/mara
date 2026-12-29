//! Load-independent costs of the counter example, checked by `tools/bench`.
//!
//! Uses the system's fonts on purpose: finding them is a large part of a small app's start.

#[path = "measure.rs"]
mod measure;

use crate::counter;
use mara_testing::{TestApp, Wakeup, role};

#[test]
#[ignore = "run by tools/bench in release mode"]
fn budget() {
    let mut app = measure::start("counter", || {
        let mut app = TestApp::builder()
            .size(480.0, 320.0)
            .verify_damage(false)
            .build(counter);
        app.render();
        app
    });
    app.advance(2000);
    let busy = !matches!(app.wakeup(), Wakeup::Idle);
    measure::report("counter", "busy_at_rest", f64::from(busy));
    let button = role(mara_testing::Role::Button);
    measure::per_frame("counter", "hover", 40, |i| {
        app.move_to(60.0, if i % 2 == 0 { 70.0 } else { 200.0 });
    });
    measure::per_frame("counter", "click", 40, |_| app.click(button.clone()));
}
