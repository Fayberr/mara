//! Sizes by content, sums and ranges of lengths, and aspect ratios with bounds.

mod common;

use common::Harness;
use mara_scene::host::WindowContent;
use mara_types::WindowEvent;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

fn cell(id: &'static str) -> Element {
    row().test_id(id)
}

fn width(ui: &Harness, id: &str) -> f32 {
    ui.bounds(id).width
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.02, "{a} is not {b}");
}

#[test]
fn a_column_is_as_tall_as_its_boxes_with_bounded_ratios() {
    let ui = Harness::new(|_| {
        column()
            .width(176.0)
            .align(Align::Start)
            .align_self(Align::Start)
            .test_id("all")
            .child(cell("a").width(pct(25.0)).min_width(60.0).aspect_ratio(3.0))
            .child(
                cell("b")
                    .width(pct(75.0))
                    .max_width(100.0)
                    .aspect_ratio(2.0),
            )
            .child(cell("c").width(150.0).max_width(120.0).aspect_ratio(4.0))
    });
    close(ui.bounds("a").height, 20.0);
    close(ui.bounds("b").height, 50.0);
    close(ui.bounds("c").height, 30.0);
    close(ui.bounds("all").height, 100.0);
}

#[test]
fn a_row_is_as_wide_as_its_boxes_with_bounded_ratios() {
    let ui = Harness::new(|_| {
        row().align(Align::Start).justify(Justify::Start).child(
            row()
                .height(100.0)
                .align(Align::Start)
                .test_id("all")
                .child(
                    cell("a")
                        .height(pct(80.0))
                        .max_height(50.0)
                        .aspect_ratio(2.0),
                )
                .child(
                    cell("b")
                        .height(pct(10.0))
                        .min_height(30.0)
                        .aspect_ratio(1.0),
                ),
        )
    });
    close(width(&ui, "a"), 100.0);
    close(width(&ui, "b"), 30.0);
    close(width(&ui, "all"), 130.0);
}

#[test]
fn sums_and_ranges_follow_the_parent() {
    let mut ui = Harness::sized(
        |_| {
            column()
                .align(Align::Start)
                .child(cell("sum").width(pct(100.0) - 48.0).height(10.0))
                .child(
                    cell("range")
                        .width(pct(50.0).clamp(120.0, pct(100.0) - 240.0))
                        .height(10.0),
                )
                .child(
                    cell("max")
                        .width(900.0)
                        .max_width(pct(50.0) + 10.0)
                        .height(10.0),
                )
                .child(
                    cell("min")
                        .min_width((pct(25.0) + 1.0).at_least(90.0))
                        .height(10.0),
                )
                .child(
                    column()
                        .height(200.0)
                        .child(cell("tall").height(pct(100.0) - 30.0).shrink(0.0)),
                )
        },
        400.0,
        600.0,
    );
    let widths = |ui: &Harness| ["sum", "range", "max", "min"].map(|id| width(ui, id));
    assert_eq!(widths(&ui), [352.0, 160.0, 210.0, 101.0]);
    assert_eq!(ui.bounds("tall").height, 170.0);
    ui.send(WindowEvent::Resized(Size::new(200.0, 600.0)));
    assert_eq!(widths(&ui), [152.0, 120.0, 110.0, 90.0]);
}

#[test]
fn a_range_that_changes_takes_effect_and_can_glide() {
    let slot: Rc<Cell<Option<Signal<f32>>>> = Rc::default();
    let out = slot.clone();
    let mut ui = Harness::sized(
        move |cx| {
            let least = cx.signal(100.0);
            out.set(Some(least));
            let range = move || pct(10.0).at_least(least.get());
            column()
                .align(Align::Start)
                .child(cell("jumps").width_rx(range).height(10.0))
                .child(
                    cell("glides")
                        .width_rx(range)
                        .height(10.0)
                        .transition(Transition::new([Prop::Width], ms(100), Ease::LINEAR)),
                )
        },
        400.0,
        300.0,
    );
    slot.get().expect("mounted").set(200.0);
    ui.frame();
    assert_eq!(width(&ui, "jumps"), 200.0);
    ui.advance(50);
    ui.frame();
    let between = width(&ui, "glides");
    assert!((120.0..180.0).contains(&between), "{between}");
    ui.advance(100);
    ui.frame();
    ui.frame();
    assert_eq!(width(&ui, "glides"), 200.0);
    assert_eq!(ui.ui.next_wakeup(), mara_scene::host::Wakeup::Idle);
}

const WORDS: &str = "several words that wrap";

#[test]
fn widths_by_content() {
    let ui = Harness::sized(
        |_| {
            column()
                .width(120.0)
                .align_self(Align::Start)
                .child(text(WORDS).test_id("min").width(min_content()))
                .child(text(WORDS).test_id("max").width(max_content()))
                .child(text(WORDS).test_id("fit").width(fit_content()))
                .child(text("a b").test_id("short").width(fit_content()))
                .child(text("several").test_id("word").width(max_content()))
        },
        500.0,
        400.0,
    );
    close(width(&ui, "min"), width(&ui, "word"));
    assert!(width(&ui, "max") > 130.0);
    close(width(&ui, "fit"), 120.0);
    assert!(width(&ui, "short") < 30.0);
}

#[test]
fn bounds_by_content_follow_the_content() {
    let slot: Rc<Cell<Option<Signal<String>>>> = Rc::default();
    let out = slot.clone();
    let mut ui = Harness::sized(
        move |cx| {
            let words = cx.signal("wide".to_string());
            out.set(Some(words));
            column()
                .align(Align::Start)
                .child(text_rx(words).test_id("natural").width(max_content()))
                .child(
                    row()
                        .width(10.0)
                        .min_width(max_content())
                        .test_id("least")
                        .child(text_rx(words)),
                )
                .child(
                    row()
                        .width(400.0)
                        .max_width(max_content())
                        .test_id("most")
                        .child(text_rx(words)),
                )
                .child(
                    column()
                        .width(60.0)
                        .height(4.0)
                        .min_height(min_content())
                        .shrink(0.0)
                        .test_id("tall")
                        .child(text_rx(words)),
                )
                .child(cell("after").size(5.0))
        },
        500.0,
        400.0,
    );
    let check = |ui: &Harness| {
        close(width(ui, "least"), width(ui, "natural"));
        close(width(ui, "most"), width(ui, "natural"));
        let tall = ui.bounds("tall");
        close(ui.bounds("after").y, tall.y + tall.height);
        tall.height
    };
    let one_line = check(&ui);
    slot.get()
        .expect("mounted")
        .set("many more words in here".into());
    ui.frame();
    assert!(check(&ui) > 2.5 * one_line);
    slot.get().expect("mounted").set("few".into());
    ui.frame();
    close(check(&ui), one_line);
}
