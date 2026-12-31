//! Editing a time, stepping its parts and choosing from the picker.

mod common;

use common::{Mounted, mount_with, settle, value};
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role_name, test_id};
use mara_ui::{IntoElement, Styled, column, row, text};
use mara_widgets::{Time, TimeField, TimeFormat, text_input, time_field};

fn t(hour: u8, minute: u8, second: u8) -> Time {
    Time::new(hour, minute, second).expect("a time")
}

#[derive(Clone, Copy)]
struct State {
    time: Signal<Option<Time>>,
    changes: Signal<u32>,
}

fn app(initial: Time, configure: impl Fn(TimeField) -> TimeField + 'static) -> Mounted<State> {
    let mut m = mount_with(TestApp::builder().size(360.0, 420.0), move |cx| {
        let s = State {
            time: cx.signal(Some(initial)),
            changes: cx.signal(0),
        };
        let field = configure(time_field(s.time).on_change(move |_| s.changes.update(|n| *n += 1)));
        let view = column()
            .gap(8.0)
            .child(field.width(180.0).aria_label("Time").test_id("time"))
            .child(text_input(cx.signal(String::new())).test_id("other"));
        (s, view.into_element())
    });
    settle(&mut m.app);
    m
}

fn enter(app: &mut TestApp, input: &str) {
    app.click(test_id("time"));
    app.key("Ctrl+A");
    app.type_text(input);
}

fn shown(app: &TestApp) -> String {
    value(app, app.find(test_id("time")).expect("time field"))
}

#[test]
fn forgiving_input_commits_on_enter_or_blur_and_escape_restores() {
    let mut m = app(t(18, 30, 0), |field| field.format(TimeFormat::Hour12));
    for (typed, expected, display) in [
        ("930", t(9, 30, 0), "09:30 AM"),
        ("9:31", t(9, 31, 0), "09:31 AM"),
        (" 9.32 ", t(9, 32, 0), "09:32 AM"),
        ("9 pm", t(21, 0, 0), "09:00 PM"),
        ("12am", t(0, 0, 0), "12:00 AM"),
        ("12 PM", t(12, 0, 0), "12:00 PM"),
    ] {
        enter(&mut m.app, typed);
        assert_ne!(m.state.time.get(), Some(expected));
        m.app.key("Enter");
        settle(&mut m.app);
        assert_eq!(m.state.time.get(), Some(expected), "{typed}");
        assert_eq!(shown(&m.app), display);
    }
    enter(&mut m.app, "13 pm");
    m.app.click(test_id("other"));
    assert_eq!(m.state.time.get(), Some(t(12, 0, 0)));
    assert_eq!(shown(&m.app), "13 pm");
    m.app.click(test_id("time"));
    m.app.key("Escape");
    assert_eq!(shown(&m.app), "12:00 PM");
    enter(&mut m.app, "15:29");
    m.app.click(test_id("other"));
    assert_eq!(m.state.time.get(), Some(t(15, 29, 0)));
    enter(&mut m.app, "");
    m.app.key("Backspace");
    m.app.key("Enter");
    assert_eq!(m.state.time.get(), None);
    assert_eq!(m.state.changes.get(), 8);
}

#[test]
fn keys_step_the_part_and_wrap_with_carry() {
    let mut m = app(t(23, 59, 59), |field| field.seconds(true));
    m.app.click(test_id("time"));
    m.app.key("End");
    m.app.key("Up");
    assert_eq!(m.state.time.get(), Some(Time::MIN));
    m.app.key("Down");
    assert_eq!(m.state.time.get(), Some(Time::MAX));
    m.app.key("Home");
    m.app.key("Up");
    assert_eq!(m.state.time.get(), Some(t(0, 59, 59)));
    m.app.key("Home");
    for _ in 0..3 {
        m.app.key("Right");
    }
    m.app.key("Up");
    assert_eq!(m.state.time.get(), Some(t(1, 0, 59)));

    let mut pm = app(t(9, 0, 0), |field| field.format(TimeFormat::Hour12));
    pm.app.click(test_id("time"));
    pm.app.key("End");
    pm.app.key("Down");
    assert_eq!(pm.state.time.get(), Some(t(21, 0, 0)));
}

#[test]
fn wheel_requires_focus_and_limits_are_exposed() {
    let min = t(8, 0, 0);
    let max = t(18, 0, 0);
    let mut m = app(min, move |field| field.range(min, max));
    let id = m
        .app
        .find(role_name(Role::SpinButton, "Time"))
        .expect("named spin button");
    let tree = m.app.ui().access_tree();
    let node = tree.get(id).expect("accessible");
    assert_eq!(node.value.as_deref(), Some("08:00"));
    assert_eq!(node.detail.min, Some(28800.0));
    assert_eq!(node.detail.max, Some(64800.0));
    assert_eq!(node.detail.now, Some(28800.0));
    m.app.scroll(test_id("time"), 48.0);
    assert_eq!(m.state.time.get(), Some(min));
    m.app.click(test_id("time"));
    m.app.key("Home");
    m.app.scroll(test_id("time"), -48.0);
    assert_eq!(m.state.time.get(), Some(min));
    m.app.scroll(test_id("time"), 48.0);
    assert_eq!(m.state.time.get(), Some(t(9, 0, 0)));
    enter(&mut m.app, "19:30");
    m.app.key("Enter");
    assert_eq!(m.state.time.get(), Some(t(9, 0, 0)));
    m.state.time.set(Some(max));
    settle(&mut m.app);
    assert_eq!(shown(&m.app), "18:00");
}

#[test]
fn picker_shows_the_current_time_and_can_be_driven_by_key_or_pointer() {
    let mut m = app(t(17, 15, 0), |field| field.min(t(8, 0, 0)).step(15 * 60));
    let list = role_name(Role::ListBox, "Times");
    let open = role_name(Role::Button, "Open time picker");
    m.app.click(open.clone());
    settle(&mut m.app);
    let current = role_name(Role::ListOption, "17:15");
    let selected = m.app.find(current).expect("current option is visible");
    let tree = m.app.ui().access_tree();
    assert!(tree.get(selected).expect("option").state.selected);
    m.app.key("Down");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(m.state.time.get(), Some(t(17, 30, 0)));
    assert_eq!(m.state.changes.get(), 1);
    assert!(m.app.find(list.clone()).is_none());
    m.app.key("Alt+Down");
    settle(&mut m.app);
    m.app.click(role_name(Role::ListOption, "17:45"));
    settle(&mut m.app);
    assert_eq!(m.state.time.get(), Some(t(17, 45, 0)));
    m.app.key("Alt+Down");
    settle(&mut m.app);
    m.app.key("Escape");
    settle(&mut m.app);
    assert!(m.app.find(list).is_none());
    m.app.key("Ctrl+A");
    m.app.type_text("845");
    m.app.key("Enter");
    assert_eq!(m.state.time.get(), Some(t(8, 45, 0)));
}

#[test]
fn own_parts_keep_their_picker_actions() {
    let mut m = app(t(9, 0, 10), |field| {
        field
            .min(t(9, 0, 0))
            .max(t(9, 1, 0))
            .step(10)
            .frame_view(|_| row().padding(4.0))
            .button_view(|_| text("Clock"))
            .popup_view(|content| column().padding(3.0).child(content))
            .option_view(|option| {
                row()
                    .child(text(option.label()))
                    .child(text(option.time().second().to_string()))
            })
    });
    m.app.click(role_name(Role::Button, "Open time picker"));
    settle(&mut m.app);
    m.app.click(role_name(Role::ListOption, "09:00:20"));
    settle(&mut m.app);
    assert_eq!(m.state.time.get(), Some(t(9, 0, 20)));
}

#[test]
fn rtl_time_picker_button_and_selection_follow_the_field() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let dir = if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        };
        let mut m = app(t(13, 30, 0), move |field| field.direction(dir));
        let button = role_name(Role::Button, "Open time picker");
        let id = m.app.find(button.clone()).expect("picker button");
        let field = m.app.find(test_id("time")).expect("time field");
        let x = |id| m.app.ui().bounds(id).expect("laid out").center().x;
        assert_eq!(x(id) < x(field), rtl);
        m.app.click(button);
        m.app.key("Down");
        m.app.key("Enter");
        assert_eq!(m.state.time.get(), Some(t(14, 0, 0)));
    }
}
