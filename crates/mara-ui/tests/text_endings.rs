//! How cut text ends in elements. `TestApp` also checks after every frame that repainting
//! only the damage gives the same pixels as a full repaint.

use mara_testing::{Role, TestApp, role, test_id};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const LONG: &str = "The lamp keeper walked down to the harbor before the first ferry of the day, \
    counted the boats that were still out, and lit the lamp again although it was morning.";

/// The darkest value in a part of the frame, 255 for none.
fn darkest(app: &mut TestApp, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> u8 {
    let pixels = app.render();
    y.flat_map(|y| x.clone().map(move |x| (x, y)))
        .map(|(x, y)| pixels.rgb_at(x, y)[1])
        .min()
        .unwrap_or(255)
}

fn line() -> LineHeight {
    LineHeight::Px(20.0)
}

#[test]
fn a_link_as_the_ending_is_clicked() {
    let clicked = Rc::new(Cell::new(0));
    let seen = clicked.clone();
    let mut app = TestApp::builder().size(200.0, 80.0).build(move |_| {
        column().child(
            text(LONG)
                .line_height(line())
                .max_lines(2)
                .text_ending(span("\u{2026} more").bold().link(5))
                .on_link(move |id| seen.set(id)),
        )
    });
    app.click_at(20.0, 10.0);
    assert_eq!(clicked.get(), 0);
    app.click_at(175.0, 30.0);
    assert_eq!(clicked.get(), 5);
}

#[test]
fn text_is_cut_to_the_height_there_is() {
    let height = Rc::new(Cell::new(None));
    let handle = height.clone();
    let mut app = TestApp::builder().size(200.0, 200.0).build(move |cx| {
        let height = cx.signal(50.0_f32);
        handle.set(Some(height));
        column().align(Align::Start).child(
            text(LONG)
                .line_height(line())
                .width(180.0)
                .height_rx(height)
                .cut_to_height(true)
                .ellipsis(true)
                .test_id("t"),
        )
    });
    let height: Signal<f32> = height.get().expect("mounted");
    let lines = |app: &mut TestApp| {
        (0..10)
            .filter(|n| darkest(app, 0..200, n * 20..n * 20 + 20) < 100)
            .count()
    };
    assert_eq!(lines(&mut app), 2);
    // Taller, not even one line, all of it, and back.
    for (px, shown) in [(60.0, 3), (12.0, 1), (190.0, 8), (79.0, 3), (80.0, 4)] {
        height.set(px);
        app.advance(0);
        let all = lines(&mut app);
        assert!(
            all == shown || (px == 190.0 && all < 9 && all > 6),
            "{px}: {all}"
        );
    }
}

#[test]
fn cut_text_makes_room_for_what_stands_below_it() {
    let mut app = TestApp::builder().size(200.0, 100.0).build(|_| {
        column()
            .full()
            .child(
                text(LONG)
                    .line_height(line())
                    .cut_to_height(true)
                    .ellipsis(true)
                    .test_id("t"),
            )
            .child(row().height(30.0).shrink(0.0).role(Role::Status))
    });
    let bounds = |app: &TestApp, id| app.ui().bounds(id).expect("laid out");
    let t = app.find(test_id("t")).expect("text");
    let below = app.find(role(Role::Status)).expect("below");
    assert_eq!(bounds(&app, t).height, 70.0);
    assert_eq!(bounds(&app, below).bottom(), 100.0);
    assert!(darkest(&mut app, 0..200, 40..60) < 100);
    assert_eq!(darkest(&mut app, 0..200, 60..100), 255);
}

#[test]
fn a_fade_goes_to_nothing_at_the_edge_and_leaves_other_lines_alone() {
    let mut app = TestApp::builder().size(200.0, 80.0).build(|_| {
        column().child(
            text("MMMMMMMMMM MMMMMMMMMM MMMMMMMMMM MMMMMMMMMMMMMMM")
                .line_height(line())
                .line_breaks(LineBreaks::Anywhere)
                .max_lines(2)
                .text_ending(fade_out(80.0)),
        )
    });
    // The full first line, then the second at its start, middle of the fade and end.
    assert!(darkest(&mut app, 180..200, 0..20) < 60);
    assert!(darkest(&mut app, 60..110, 20..40) < 60);
    let middle = darkest(&mut app, 155..165, 20..40);
    assert!((100..180).contains(&middle), "{middle}");
    assert!(darkest(&mut app, 192..200, 20..40) > 210);
}

#[test]
fn fading_text_that_changes_repaints_what_a_full_frame_shows() {
    let words = Rc::new(Cell::new(None));
    let handle = words.clone();
    for scale in [1.0, 1.25] {
        let handle = handle.clone();
        let mut app = TestApp::builder()
            .size(200.0, 100.0)
            .scale(scale)
            .verify_damage(true)
            .build(move |cx| {
                let count = cx.signal(12_usize);
                handle.set(Some(count));
                column().padding(7.5).child(
                    text_rx(move || {
                        LONG.split_inclusive(' ')
                            .take(count.get())
                            .collect::<String>()
                    })
                    .max_lines(2)
                    .text_shadow(Shadow::new(2.0, 2.0, 3.0, Color::hex(0x2563eb)))
                    .text_ending(fade_out(40.0)),
                )
            });
        let count: Signal<usize> = words.get().expect("mounted");
        for n in [3, 30, 11, 1, 14] {
            count.set(n);
            app.advance(0);
            app.render();
        }
    }
}
