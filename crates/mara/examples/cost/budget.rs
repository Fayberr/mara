//! Load-independent costs of ordinary programs, run by `tools/bench`.

#[path = "../../tests/budget/measure.rs"]
mod measure;

use super::scenes::{self, Handles};
use mara::prelude::{Point, Theme};
use mara_testing::{TestApp, Wakeup, test_id};
use std::cell::Cell;

fn mount(name: &'static str) -> (TestApp, Handles) {
    let handles = Cell::new(None);
    let size = if name == "small" {
        (480.0, 320.0)
    } else {
        (960.0, 640.0)
    };
    let mut app = TestApp::builder()
        .size(size.0, size.1)
        .verify_damage(false)
        .build(|cx| {
            let (h, element) = scenes::view(cx, name);
            handles.set(Some(h));
            element
        });
    app.render();
    (app, handles.get().expect("mounted"))
}

#[test]
#[ignore = "run by tools/bench in release mode"]
fn budget() {
    let only = std::env::var("MARA_COST_SCENE").ok();
    for name in scenes::NAMES {
        if only.as_deref().is_some_and(|only| only != name) {
            continue;
        }
        let (mut app, handles) = measure::start(name, || mount(name));
        if name != "motion" {
            app.advance(2000);
            let busy = !matches!(app.wakeup(), Wakeup::Idle);
            measure::report(name, "busy_at_rest", f64::from(busy));
        }
        measure::per_frame(name, "hover", 40, |i| {
            app.move_to(150.0, 40.0 + (i % 10) as f32 * 24.0);
        });
        if matches!(name, "form" | "pictures" | "table") {
            app.scroll(test_id("scroll"), Point::new(0.0, -200.0));
            measure::per_frame(name, "scroll", 40, |i| {
                let y = if (i / 10) % 2 == 0 { -40.0 } else { 40.0 };
                app.scroll(test_id("scroll"), Point::new(0.0, y));
            });
            app.scroll(test_id("scroll"), Point::new(0.0, 10_000.0));
            app.settle();
        }
        if matches!(name, "form" | "editor") {
            app.click(test_id("type"));
            app.advance(300);
            measure::per_frame(name, "typing", 40, |i| {
                app.type_text(["a", "b", " ", "c"][i % 4]);
            });
        }
        if name == "motion" {
            measure::per_frame(name, "frame", 60, |_| app.advance(16));
        }
        if name == "overlays" {
            measure::per_frame(name, "menu", 10, |_| {
                app.click("Actions");
                app.advance(400);
                app.key("Escape");
                app.advance(400);
            });
            measure::per_frame(name, "dialog", 10, |_| {
                handles.dialog.set(true);
                app.advance(400);
                handles.dialog.set(false);
                app.advance(400);
            });
        }
        measure::per_frame(name, "theme", 10, |i| {
            handles.theme.set(if i % 2 == 0 {
                Theme::light()
            } else {
                Theme::dark()
            });
            app.render();
        });
        measure::per_frame(name, "resize", 20, |i| {
            let less = (i % 10) as f32 * 7.0;
            app.resize(size_of_window(name).0 - less, size_of_window(name).1 - less);
        });
    }
}

fn size_of_window(name: &str) -> (f32, f32) {
    if name == "small" {
        (480.0, 320.0)
    } else {
        (960.0, 640.0)
    }
}
