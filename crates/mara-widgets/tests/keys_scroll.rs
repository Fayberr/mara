//! Keys a widget uses must not also scroll the container around it.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_scene::host::WindowContent;
use mara_testing::{Role, TestApp, role, role_name};
use mara_types::{Key, KeyCode, KeyEvent, KeyState, Modifiers, WindowEvent};
use mara_ui::{Element, Interactive, Overflow, Styled, column, row, text};
use mara_widgets::{button, radio_group, segmented, slider, tabs, text_area, text_input};

/// Where the page starts out, so that a leaked key shows in either direction.
const START: f32 = 200.0;

/// `widget` in the middle of a page that can scroll both ways.
fn page(widget: Element) -> Element {
    column()
        .height(240.0)
        .overflow(Overflow::Scroll)
        .test_id("page")
        .child(row().height(300.0).shrink(0.0))
        .child(column().shrink(0.0).child(widget))
        .child(row().height(900.0).shrink(0.0))
}

fn offset(app: &TestApp) -> f32 {
    let page = app.ui().find("page").expect("page");
    app.ui().scroll_offset(page).expect("scroll").y
}

fn rewind(app: &mut TestApp) {
    let page = app.ui().find("page").expect("page");
    app.ui_mut()
        .set_scroll_offset(page, mara_testing::Point::new(0.0, START));
    app.render();
}

fn mounted<T: Copy + 'static>(view: impl Fn(Scope) -> (T, Element) + 'static) -> Mounted<T> {
    let mut m = mount(move |cx| {
        let (state, widget) = view(cx);
        (state, page(widget))
    });
    rewind(&mut m.app);
    m
}

/// Presses each key and checks that the page stayed where it was.
fn assert_keys_stay(app: &mut TestApp, keys: &[&str]) {
    for key in keys {
        app.key(key);
        app.advance(800);
        assert_eq!(offset(app), START, "{key} scrolled the page");
    }
}

/// A key the widget has no use for reaches the page, so the checks above
/// would have seen a leak.
fn assert_key_scrolls(app: &mut TestApp, key: &str) {
    app.key(key);
    app.advance(800);
    assert_ne!(offset(app), START, "{key} should scroll the page");
}

/// A key held down: a press that is a repeat.
fn hold(app: &mut TestApp, key: Key, code: KeyCode) {
    let mut event = KeyEvent::new(key, code, KeyState::Pressed, Modifiers::NONE);
    event.repeat = true;
    app.ui_mut().handle(WindowEvent::Key(event));
    app.advance(800);
}

#[test]
fn text_input_keys() {
    let mut m = mounted(|cx| {
        let value = cx.signal("hello".to_string());
        (value, column().width(240.0).child(text_input(value)))
    });
    let value: Signal<String> = m.state;
    m.app.click(role(Role::TextInput));
    assert_keys_stay(
        &mut m.app,
        &[
            "End",
            "Space",
            "a",
            "Left",
            "Right",
            "Home",
            "Delete",
            "End",
            "Backspace",
            "Shift+Left",
            "Ctrl+a",
            "Enter",
            // Not used by a single line field, and still no scrolling.
            "Up",
            "Down",
        ],
    );
    assert_eq!(value.get_untracked(), "ello ");
    assert_key_scrolls(&mut m.app, "PageDown");
}

#[test]
fn text_area_keys() {
    let mut m = mounted(|cx| {
        let value = cx.signal("one\ntwo".to_string());
        (
            value,
            column().width(200.0).child(text_area(value).rows(2, 4)),
        )
    });
    let value: Signal<String> = m.state;
    m.app.click(role(Role::TextInput));
    assert_keys_stay(
        &mut m.app,
        &[
            "Up",
            "Up",
            "Down",
            "Down",
            "Left",
            "Right",
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "Ctrl+Home",
            "Ctrl+End",
            "Space",
            "Enter",
            "a",
        ],
    );
    assert!(
        value.get_untracked().contains(" \na"),
        "{}",
        value.get_untracked()
    );
}

#[test]
fn slider_keys() {
    let mut m = mounted(|cx| {
        let value = cx.signal(20.0_f32);
        let widget = column()
            .width(216.0)
            .child(slider(value).range(0.0, 100.0).step(5.0));
        (value, widget)
    });
    let value: Signal<f32> = m.state;
    m.app.click(role(Role::Slider));
    let clicked = value.get_untracked();
    assert_keys_stay(&mut m.app, &["Right", "Up", "Left", "Down"]);
    assert_eq!(value.get_untracked(), clicked);
    assert_keys_stay(&mut m.app, &["End", "Right", "PageDown", "PageUp", "Home"]);
    assert_eq!(value.get_untracked(), 0.0);
    assert_key_scrolls(&mut m.app, "Space");
}

/// Arrows, Home, End, Space and Enter on a chosen item of a set.
const CHOICE_KEYS: [&str; 8] = [
    "Right", "Down", "Left", "Up", "End", "Home", "Space", "Enter",
];

#[test]
fn tabs_keys() {
    let mut m = mounted(|cx| {
        let open = cx.signal(0);
        let widget = tabs(open)
            .tab("General", |_| text("general panel"))
            .tab("Privacy", |_| text("privacy panel"))
            .tab("About", |_| text("about panel"));
        (open, column().child(widget))
    });
    let open: Signal<usize> = m.state;
    m.app.click(role_name(Role::Tab, "Privacy"));
    assert_keys_stay(&mut m.app, &CHOICE_KEYS);
    assert_eq!(open.get_untracked(), 0, "Home was last");
    hold(&mut m.app, Key::Space, KeyCode::Space);
    assert_eq!(offset(&m.app), START, "held Space scrolled the page");
    assert_key_scrolls(&mut m.app, "PageDown");
}

#[test]
fn radio_keys() {
    let mut m = mounted(|cx| {
        let plan = cx.signal(0);
        (
            plan,
            column().child(radio_group(plan, ["Free", "Team", "Business"])),
        )
    });
    let plan: Signal<usize> = m.state;
    m.app.click("Team");
    assert_keys_stay(&mut m.app, &CHOICE_KEYS);
    assert_eq!(plan.get_untracked(), 0);
    hold(&mut m.app, Key::Space, KeyCode::Space);
    assert_eq!(offset(&m.app), START, "held Space scrolled the page");
    assert_key_scrolls(&mut m.app, "PageDown");
}

#[test]
fn segmented_keys() {
    let mut m = mounted(|cx| {
        let range = cx.signal(0);
        (
            range,
            column().child(segmented(range, ["Day", "Week", "Month"])),
        )
    });
    let range: Signal<usize> = m.state;
    m.app.click("Week");
    assert_keys_stay(&mut m.app, &CHOICE_KEYS);
    assert_eq!(range.get_untracked(), 0);
    hold(&mut m.app, Key::Enter, KeyCode::Enter);
    assert_eq!(offset(&m.app), START, "held Enter scrolled the page");
    assert_key_scrolls(&mut m.app, "PageDown");
}

#[test]
fn a_held_key_on_a_button_neither_scrolls_nor_clicks_again() {
    let mut m = mounted(|cx| {
        let clicks = cx.signal(0);
        let widget = button("Save").on_click(move || clicks.update(|n| *n += 1));
        (clicks, column().child(widget))
    });
    let clicks: Signal<u32> = m.state;
    m.app.click("Save");
    hold(&mut m.app, Key::Space, KeyCode::Space);
    hold(&mut m.app, Key::Enter, KeyCode::Enter);
    assert_eq!((clicks.get_untracked(), offset(&m.app)), (1, START));
}
