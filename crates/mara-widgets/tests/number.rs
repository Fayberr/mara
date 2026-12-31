//! The number field: entries, limits, steps and accessibility.

mod common;

use common::{Settled, mount_with};
use mara_reactive::Signal;
use mara_testing::{Damage, Role, TestApp, role, role_name, test_id, text_contains};
use mara_types::Key;
use mara_ui::{Element, Interactive, IntoElement, Overflow, Styled, column, row, text};
use mara_widgets::{Steppers, number_field, use_theme};

#[derive(Clone, Copy)]
struct State {
    value: Signal<f64>,
    changes: Signal<Vec<f64>>,
    escapes: Signal<u32>,
}

/// 0 to 500 px in steps of 1, and a second control to leave to.
fn width(cx: mara_reactive::Scope) -> (State, Element) {
    let value = cx.signal(100.0);
    let changes = cx.signal(Vec::new());
    let escapes = cx.signal(0);
    let field = number_field(value)
        .range(0.0, 500.0)
        .unit("px")
        .prefix(text("W").test_id("short"))
        .scrub()
        .width(200.0)
        .aria_label("Width")
        .on_change(move |v| changes.update(|c| c.push(v)));
    let view = column()
        .gap(8.0)
        .on_key_down(move |e| {
            if e.key().is_some_and(|k| k.key == Key::Escape) {
                escapes.update(|n| *n += 1);
            }
        })
        .child(field)
        .child(row().height(20.0).width(60.0).focusable(true).child("next"));
    (
        State {
            value,
            changes,
            escapes,
        },
        view,
    )
}

fn app() -> common::Mounted<State> {
    mount_with(TestApp::builder().size(300.0, 200.0), width)
}

fn field() -> mara_testing::Query {
    role(Role::SpinButton)
}

/// What the field says, as a screen reader hears it.
fn shown(app: &TestApp) -> String {
    let id = app.find(field()).expect("the field");
    let node = app.ui().access_tree().get(id).cloned().expect("accessible");
    node.value.unwrap_or_default().to_string()
}

/// Focuses the field by keyboard and replaces its text.
fn enter(app: &mut TestApp, text: &str) {
    app.click(field());
    app.key("Ctrl+A");
    if text.is_empty() {
        app.key("Backspace");
    } else {
        app.type_text(text);
    }
}

#[test]
fn the_value_changes_only_when_an_entry_is_finished() {
    let mut m = app();
    enter(&mut m.app, "2");
    m.app.type_text("5");
    assert_eq!(m.state.value.get(), 100.0);
    assert_eq!(shown(&m.app), "25 px");
    m.app.key("Enter");
    assert_eq!(m.state.value.get(), 25.0);
    assert_eq!(m.state.changes.get(), [25.0]);
    // Leaving finishes an entry too, and the same number is no change.
    enter(&mut m.app, "42");
    m.app.key("Tab");
    assert_eq!(m.state.value.get(), 42.0);
    enter(&mut m.app, "42.0");
    m.app.key("Tab");
    assert_eq!(m.state.changes.get(), [25.0, 42.0]);
    assert_eq!(shown(&m.app), "42 px");
}

#[test]
fn commas_units_and_limits_are_taken() {
    let mut m = app();
    for (typed, value) in [("12,4", 12.0), ("7 px", 7.0), ("9000", 500.0), ("-5", 0.0)] {
        enter(&mut m.app, typed);
        m.app.key("Enter");
        assert_eq!(m.state.value.get(), value, "{typed}");
    }
}

#[test]
fn empty_and_wrong_entries_give_the_old_value_back() {
    let mut m = app();
    for typed in ["", "-", "abc", "1.2.3"] {
        enter(&mut m.app, typed);
        m.app.key("Enter");
        assert_eq!(m.state.value.get(), 100.0, "{typed:?}");
        assert_eq!(shown(&m.app), "100 px", "{typed:?}");
    }
    assert!(m.state.changes.get().is_empty());
}

#[test]
fn a_wrong_entry_is_marked_while_typed() {
    let mut m = app();
    enter(&mut m.app, "1");
    let edge = |app: &TestApp| {
        let id = app.find(field()).expect("field");
        let r = app.ui().bounds(id).expect("laid out");
        app.pixels()
            .rgb_at((r.x + r.width / 2.0) as u32, r.y as u32)
    };
    common::settle(&mut m.app);
    let good = edge(&m.app);
    m.app.type_text("x");
    common::settle(&mut m.app);
    let bad = edge(&m.app);
    assert!(common::differs(good, bad), "{good:?} {bad:?}");
    let danger = mara_widgets::Theme::light().colors.danger;
    let danger = [danger.r, danger.g, danger.b].map(|c| (c * 255.0).round() as u8);
    assert!(!common::differs(bad, danger), "{bad:?} {danger:?}");
}

#[test]
fn escape_takes_back_the_typing_and_then_goes_on() {
    let mut m = app();
    enter(&mut m.app, "7");
    m.app.key("Escape");
    assert_eq!(shown(&m.app), "100 px");
    assert_eq!(m.state.escapes.get(), 0);
    m.app.key("Escape");
    assert_eq!(m.state.escapes.get(), 1);
    assert_eq!(m.state.value.get(), 100.0);
}

#[test]
fn keys_step_from_what_the_field_says() {
    let mut m = app();
    m.app.click(field());
    for (key, value) in [
        ("Up", 101.0),
        ("Shift+Up", 111.0),
        ("PageUp", 121.0),
        ("Down", 120.0),
        ("Shift+Down", 110.0),
        ("PageDown", 100.0),
    ] {
        m.app.key(key);
        assert_eq!(m.state.value.get(), value, "{key}");
    }
    enter(&mut m.app, "499");
    m.app.key("Up");
    m.app.key("Up");
    assert_eq!(m.state.value.get(), 500.0);
    // Typing goes on after a step.
    enter(&mut m.app, "30");
    m.app.key("Up");
    m.app.key("Ctrl+A");
    m.app.type_text("8");
    m.app.key("Enter");
    assert_eq!(m.state.value.get(), 8.0);
}

#[test]
fn step_buttons_click_focus_the_text_and_stop_at_the_limits() {
    let mut m = app();
    let more = role_name(Role::Button, "Increase");
    let less = role_name(Role::Button, "Decrease");
    m.app.click(more.clone());
    assert_eq!(m.state.value.get(), 101.0);
    let tree = m.app.ui().access_tree();
    assert_eq!(tree.focus(), m.app.find(field()));
    m.app.click(less.clone());
    m.app.click(less.clone());
    assert_eq!(m.state.value.get(), 99.0);
    // Tab leaves the field without stopping at the buttons.
    m.app.key("Tab");
    assert_ne!(m.app.ui().access_tree().focus(), m.app.find(more.clone()));
    m.state.value.set(500.0);
    m.app.render();
    let id = m.app.find(more.clone()).expect("button");
    assert!(
        m.app
            .ui()
            .access_tree()
            .get(id)
            .expect("node")
            .state
            .disabled
    );
    m.app.click(more);
    assert_eq!(m.state.value.get(), 500.0);
    // Away from the blinking caret nothing is left to do.
    m.app.click_at(290.0, 190.0);
    m.app.assert_idle_after_settling();
}

#[test]
fn the_wheel_steps_only_with_the_focus() {
    let mut m = mount_with(TestApp::builder().size(300.0, 160.0), |cx| {
        let value = cx.signal(10.0);
        let changes = cx.signal(Vec::new());
        let escapes = cx.signal(0);
        let page = column()
            .height(100.0)
            .overflow_y(Overflow::Scroll)
            .test_id("page")
            .child(number_field(value).width(200.0).shrink(0.0))
            .child(column().height(300.0).shrink(0.0).child(text("below")));
        (
            State {
                value,
                changes,
                escapes,
            },
            page,
        )
    });
    let top = |app: &TestApp| {
        let id = app.find("below").expect("text");
        app.ui().bounds(id).expect("laid out").y
    };
    let start = top(&m.app);
    m.app.scroll(field(), -48.0);
    common::settle(&mut m.app);
    assert_eq!(m.state.value.get(), 10.0);
    assert!(top(&m.app) < start, "the page scrolls");
    m.app.scroll(test_id("page"), 500.0);
    common::settle(&mut m.app);
    m.app.click(field());
    let held = top(&m.app);
    // Toward the top adds, one step for a notch.
    m.app.scroll(field(), 48.0);
    m.app.scroll(field(), 48.0);
    assert_eq!(m.state.value.get(), 12.0);
    // A touchpad's small moves add up to steps.
    for _ in 0..4 {
        m.app.scroll(field(), -12.0);
    }
    assert_eq!(m.state.value.get(), 11.0);
    assert_eq!(top(&m.app), held, "the page stays");
}

#[test]
fn dragging_the_prefix_changes_the_value() {
    let mut m = app();
    let id = m.app.find(test_id("short")).expect("prefix");
    let r = m.app.ui().bounds(id).expect("laid out");
    let (x, y) = (r.x + r.width / 2.0, r.y + r.height / 2.0);
    m.app.drag((x, y), (x + 41.0, y));
    assert_eq!(m.state.value.get(), 110.0);
    m.app.drag((x, y), (x - 80.0, y));
    assert_eq!(m.state.value.get(), 90.0);
}

#[test]
fn the_app_sets_the_value_without_undoing_typing() {
    let mut m = app();
    m.state.value.set(33.0);
    m.app.render();
    assert_eq!(shown(&m.app), "33 px");
    enter(&mut m.app, "4");
    m.state.value.set(33.0);
    m.app.render();
    assert_eq!(shown(&m.app), "4 px");
    m.state.value.set(f64::NAN);
    m.app.render();
    assert_eq!(shown(&m.app), "");
    m.app.key("Up");
    assert_eq!(m.state.value.get(), 1.0);
    assert!(m.state.changes.get() == [1.0]);
}

#[test]
fn a_value_finer_than_the_precision_survives_a_visit() {
    let mut m = app();
    m.state.value.set(12.375);
    m.app.render();
    m.app.click(field());
    m.app.key("Tab");
    assert_eq!(m.state.value.get(), 12.375);
}

#[test]
fn a_screen_reader_finds_the_field_and_its_buttons() {
    let mut m = app();
    let id = m
        .app
        .find(role_name(Role::SpinButton, "Width"))
        .expect("named field");
    let tree = m.app.ui().access_tree();
    let node = tree.get(id).expect("accessible field");
    assert_eq!(node.value.as_deref(), Some("100 px"));
    for name in ["Increase", "Decrease"] {
        assert!(
            m.app.find(role_name(Role::Button, name)).is_some(),
            "{name}"
        );
    }
    m.app.click(field());
    m.app.key("Ctrl+A");
    m.app.type_text("5");
    assert!(matches!(m.app.last_damage(), Damage::Rects(_)));
}

#[test]
fn own_parts_keep_the_behaviour() {
    let mut m = mount_with(TestApp::builder().size(320.0, 160.0), |cx| {
        let value = cx.signal(2.0);
        let changes = cx.signal(Vec::new());
        let escapes = cx.signal(0);
        let theme = use_theme();
        let field = number_field(value)
            .range(0.0, 3.0)
            .step(0.5)
            .decimal_mark(',')
            .unit("kg")
            .steppers(Steppers::Sides)
            .button_view(|b| {
                text(if b.increases() { "more" } else { "less" })
                    .padding_x(6.0)
                    .opacity_rx(move || if b.enabled() { 1.0 } else { 0.3 })
            })
            .unit_view(|unit| text(format!("[{unit}]")))
            .frame_view(move |state| {
                row()
                    .gap(4.0)
                    .padding(6.0)
                    .color_rx(move || theme.with(|t| t.colors.text))
                    .border_rx(move || {
                        theme.with(|t| {
                            let color = if state.invalid() {
                                t.colors.danger
                            } else if state.focused() {
                                t.colors.accent
                            } else {
                                t.colors.border
                            };
                            (2.0, color)
                        })
                    })
            })
            .width(220.0);
        (
            State {
                value,
                changes,
                escapes,
            },
            column().child(field).into_element(),
        )
    });
    assert_eq!(shown(&m.app), "2,0 kg");
    assert!(m.app.find(text_contains("[kg]")).is_some());
    let (less, more) = (
        role_name(Role::Button, "Decrease"),
        role_name(Role::Button, "Increase"),
    );
    let x = |app: &TestApp, q: &mara_testing::Query| {
        let id = app.find(q.clone()).expect("part");
        app.ui().bounds(id).expect("laid out").x
    };
    let text_field = field();
    assert!(x(&m.app, &less) < x(&m.app, &more));
    assert!(x(&m.app, &less) >= x(&m.app, &text_field));
    m.app.click(more.clone());
    assert_eq!(m.state.value.get(), 2.5);
    enter(&mut m.app, "1.5");
    m.app.key("Enter");
    assert_eq!(m.state.value.get(), 1.5);
    assert_eq!(shown(&m.app), "1,5 kg");
    m.app.key("Down");
    assert_eq!(m.state.value.get(), 1.0);
}

#[test]
fn rtl_scrubbing_increases_toward_the_reading_end() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(360.0, 360.0), move |cx| {
            let (s, view) = width(cx);
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (s, view.direction(dir))
        });
        let id = m.app.find(test_id("short")).expect("scrub prefix");
        let p = m.app.ui().bounds(id).expect("prefix bounds").center();
        let delta = if rtl { -40.0 } else { 40.0 };
        m.app.drag(p, (p.x + delta, p.y));
        assert_eq!(m.state.value.get(), 110.0);
        m.app.drag(p, (p.x - delta, p.y));
        assert_eq!(m.state.value.get(), 100.0);
    }
}
