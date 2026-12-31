//! What an app using only the default look pays for one settings page of 40
//! controls. Not a pass or fail check, so ignored by default:
//!
//! `scripts/cargo test --release -p mara-widgets --test settings_cost -- --ignored --nocapture`

#[path = "../../mara/tests/budget/measure.rs"]
mod measure;

use mara_reactive::Scope;
use mara_testing::{Role, TestApp, role_name};
use mara_ui::{Element, Styled, column, row};
use mara_widgets::{
    Theme, button, checkbox, radio_group, segmented, select, slider, switch, tabs, text_input,
    themed,
};

/// Eight of each of five rows of controls.
fn page(cx: Scope) -> Element {
    let theme = cx.signal(Theme::light());
    themed(theme, move |cx| {
        let mut view = column().padding(20.0).gap(4.0);
        for i in 0..8 {
            let on = cx.signal(i % 2 == 0);
            let level = cx.signal(0.3);
            let line = row()
                .gap(12.0)
                .child(switch(on).label(format!("Option {i}")))
                .child(checkbox(on).label(format!("Check {i}")))
                .child(slider(level));
            let chosen = cx.signal(0);
            let line = match i % 4 {
                0 => line
                    .child(button(format!("Apply {i}")))
                    .child(select(chosen, ["One", "Two"])),
                1 => line
                    .child(segmented(chosen, ["Day", "Week"]))
                    .child(text_input(cx.signal(String::new()))),
                2 => line
                    .child(radio_group(chosen, ["Yes", "No"]))
                    .child(button(format!("Reset {i}"))),
                _ => line
                    .child(tabs(chosen).tab("A", |_| column()).tab("B", |_| column()))
                    .child(button(format!("Help {i}"))),
            };
            view = view.child(line);
        }
        view
    })
}

#[test]
#[ignore = "a measurement, run in release mode"]
fn settings_page() {
    let mut app = measure::start("settings", || {
        let mut app = TestApp::builder()
            .size(960.0, 640.0)
            .verify_damage(false)
            .build(page);
        app.render();
        app
    });
    app.advance(2000);
    let button = role_name(Role::Button, "Apply 0");
    let at = app
        .ui()
        .bounds(app.find(button).expect("button"))
        .expect("laid out")
        .center();
    measure::per_frame("settings", "hover", 40, |i| {
        let x = if i % 2 == 0 { at.x } else { 950.0 };
        app.move_to(x, at.y);
    });
}
