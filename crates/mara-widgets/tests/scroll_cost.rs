//! What one scrolled frame costs under borders and rounded corners. Not a pass
//! or fail check, so ignored by default:
//!
//! `scripts/cargo test --release -p mara-widgets --test scroll_cost -- --ignored --nocapture`
//!
//! For instruction counts run the test binary under `perf stat` with
//! `MARA_SCROLL_CASE` set to one case, once with `MARA_SCROLL_FRAMES=0` and once
//! with a number of frames, and divide the difference.

mod common;

use common::{mount_with, settle};
use mara_testing::{Damage, TestApp, test_id};
use mara_types::Point;
use mara_ui::{
    Color, Element, IntoElement, ListExt, ListSignal, Styled, column, text, text_rx,
    virtual_list,
};
use mara_widgets::{table, table_column};

const CASES: [&str; 5] = ["plain", "rounded", "bordered", "table", "frozen"];

fn list(rows: ListSignal<u32>) -> Element {
    virtual_list(
        rows,
        30.0,
        |&id| id,
        |_, id| {
            column()
                .height(30.0)
                .padding_x(10.0)
                .bg_rx(move || {
                    let shade = if id.get() % 2 == 0 { 0xf4 } else { 0xfc };
                    Color::rgb8(shade, shade, shade)
                })
                .child(text_rx(move || format!("row number {}", id.get())))
        },
    )
    .width(600.0)
    .height(400.0)
    .bg(Color::WHITE)
    .test_id("subject")
}

fn files(rows: ListSignal<u32>, frozen: usize) -> Element {
    let mut view = table(rows, |&id| id);
    for name in ["Name", "Size", "Kind", "Owner"] {
        view = view.column(
            table_column(name, move |_, id| {
                text_rx(move || format!("{name} {}", id.get()))
            })
            .width(180.0),
        );
    }
    view.frozen(frozen)
        .height(400.0)
        .test_id("subject")
        .into_element()
}

fn mounted(case: &'static str) -> TestApp {
    let m = mount_with(
        TestApp::builder().size(640.0, 460.0).verify_damage(false),
        move |cx| {
            let rows = cx.list_signal((0..100_000_u32).collect());
            let view = match case {
                "plain" => list(rows),
                "rounded" => column().child(list(rows).radius(8.0)),
                "bordered" => column().child(list(rows).border(1.0, Color::BLACK).radius(8.0)),
                "table" => files(rows, 0),
                _ => files(rows, 1),
            };
            ((), column().child(view).child(text("below")).into_element())
        },
    );
    let mut app = m.app;
    settle(&mut app);
    app
}

fn painted(damage: &Damage) -> String {
    match damage {
        Damage::None => "nothing".into(),
        Damage::Full => "the whole window".into(),
        Damage::Rects(rects) => format!(
            "{} rects, {} px",
            rects.len(),
            rects
                .iter()
                .map(|r| i64::from(r.width) * i64::from(r.height))
                .sum::<i64>()
        ),
    }
}

#[test]
#[ignore = "a measurement, run by hand"]
fn scrolled_frame_cost() {
    let only = std::env::var("MARA_SCROLL_CASE").ok();
    let frames: u32 = std::env::var("MARA_SCROLL_FRAMES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(40);
    for case in CASES {
        if only.as_deref().is_some_and(|only| only != case) {
            continue;
        }
        let mut app = mounted(case);
        // Into the list, so that both directions have somewhere to go.
        app.scroll(test_id("subject"), Point::new(0.0, -600.0));
        settle(&mut app);
        for n in 0..frames {
            let y = if n % 20 < 10 { -24.0 } else { 24.0 };
            app.scroll(test_id("subject"), Point::new(0.0, y));
        }
        println!("{case}: {}", painted(app.last_damage()));
    }
}
