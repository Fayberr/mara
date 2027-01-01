//! The accent color, the text size and less transparency, as the system sets them.

use mara_scene::host::HostRequest;
use mara_testing::{Color, TestApp, test_id};
use mara_types::WindowEvent;
use mara_ui::prelude::*;
use mara_ui::{accent_color, less_transparency, text_scale};
use std::cell::RefCell;
use std::rc::Rc;

const RED: Color = Color::hex(0xff0000);
const BLUE: Color = Color::hex(0x0000ff);

fn asked(app: &TestApp) -> usize {
    let follow = |r: &&HostRequest| **r == HostRequest::FollowSystemLook;
    app.requests().iter().filter(follow).count()
}

#[test]
fn code_sees_the_look_and_every_change() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = seen.clone();
    let mut app = TestApp::new(move |_| {
        effect(move || {
            let now = (accent_color(), text_scale(), less_transparency());
            record.borrow_mut().push(now);
        });
        column()
    });
    assert_eq!(
        *seen.borrow(),
        [(None, 1.0, false)],
        "before the system answers"
    );
    app.window_event(WindowEvent::AccentColorChanged(Some(RED)));
    app.window_event(WindowEvent::TextScaleChanged(1.5));
    app.window_event(WindowEvent::LessTransparencyChanged(true));
    app.window_event(WindowEvent::LessTransparencyChanged(true));
    app.window_event(WindowEvent::AccentColorChanged(None));
    assert_eq!(
        seen.borrow()[1..],
        [
            (Some(RED), 1.0, false),
            (Some(RED), 1.5, false),
            (Some(RED), 1.5, true),
            (None, 1.5, true),
        ]
    );
}

#[test]
fn only_a_window_that_reads_the_look_asks_for_it_and_only_once() {
    let mut app = TestApp::new(|_| column().child("Nothing of the system"));
    app.settle();
    assert_eq!(asked(&app), 0);

    let mut app = TestApp::new(|_| {
        let size = text("Large").font_size_rx(|| 14.0 * text_scale());
        let bar = row().size(9.0).bg_rx(|| accent_color().unwrap_or(BLUE));
        column().child(size).child(bar)
    });
    app.window_event(WindowEvent::TextScaleChanged(2.0));
    app.settle();
    assert_eq!(asked(&app), 1);
    app.assert_idle();
}

#[test]
fn a_look_read_first_by_a_click_is_asked_for_then() {
    let mut app = TestApp::new(|_| {
        row().test_id("go").size(40.0).on_click(|| {
            accent_color();
        })
    });
    assert_eq!(asked(&app), 0);
    app.click(test_id("go"));
    assert_eq!(asked(&app), 1);
}

#[test]
fn text_grows_with_the_system_and_nonsense_is_normal() {
    let mut app = TestApp::builder().text_scale(2.0).build(|_| {
        column().align(Align::Start).child(
            text("Readable")
                .test_id("t")
                .font_size_rx(|| 14.0 * text_scale()),
        )
    });
    let width = |app: &TestApp| {
        let node = app.find(test_id("t")).expect("the text");
        app.ui().bounds(node).expect("its place").width
    };
    let large = width(&app);
    app.window_event(WindowEvent::TextScaleChanged(1.0));
    let normal = width(&app);
    assert!((large / normal - 2.0).abs() < 0.1, "{large} to {normal}");
    for nonsense in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        app.window_event(WindowEvent::TextScaleChanged(nonsense));
        assert_eq!(width(&app), normal, "{nonsense}");
    }
}

/// Red and blue halves behind a pane of glass.
#[test]
fn glass_turns_plain_and_back() {
    let mut app = TestApp::builder().size(200.0, 100.0).build(|_| {
        let half = |color| row().width(100.0).height(100.0).bg(color);
        row().full().child(half(RED)).child(half(BLUE)).child(
            row()
                .absolute()
                .inset(0.0)
                .backdrop_blur(20.0)
                .glass(Glass::default())
                .bg(Color::WHITE.with_alpha(0.5))
                .solid_rx(|| less_transparency().then_some(Color::hex(0x204060))),
        )
    });
    let mixed = app.pixels().rgb_at(100, 50);
    assert!(mixed[0] > 100 && mixed[2] > 100, "blurred: {mixed:?}");
    app.window_event(WindowEvent::LessTransparencyChanged(true));
    for x in [1, 50, 99, 100, 150, 198] {
        assert_eq!(app.pixels().rgb_at(x, 50), [0x20, 0x40, 0x60], "at {x}");
    }
    app.window_event(WindowEvent::LessTransparencyChanged(false));
    assert_eq!(app.pixels().rgb_at(100, 50), mixed);
}
