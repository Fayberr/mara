//! A date field, its calendar and the fields of a color picker with the app's
//! own parts keep their behaviour.

mod common;

use common::{looks, mount_with, settle, sheet, value};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role, role_name};
use mara_ui::{
    Align, BorderColors, Color, Element, IntoElement, Styled, column, row, text, text_rx,
};
use mara_widgets::{Date, DateFieldState, color_picker, date_field, use_theme};
use std::cell::Cell;

thread_local! {
    static STATE: Cell<Option<DateFieldState>> = const { Cell::new(None) };
}

const INDIGO: u32 = 0x364fc7;

fn own(value: Signal<Option<Date>>) -> mara_widgets::DateField {
    let theme = use_theme();
    let ink = move || theme.with(|t| t.colors.text);
    date_field(value)
        .frame_view(move |field| {
            STATE.set(Some(field));
            row()
                .align(Align::Center)
                .height(36.0)
                .padding_x(4.0)
                .color_rx(ink)
                .border_width(2.0)
                .border_color_rx(move || {
                    let color = if field.invalid() {
                        Color::hex(0xe03131)
                    } else if field.focused() {
                        Color::hex(INDIGO)
                    } else {
                        ink()
                    };
                    BorderColors([color; 4])
                })
        })
        .width(200.0)
        .button_view(move |field| {
            column()
                .padding((3.0, 8.0))
                .bg_rx(move || {
                    if field.open() {
                        Color::hex(0x5c3bb0)
                    } else {
                        Color::hex(INDIGO)
                    }
                })
                .color(Color::WHITE)
                .child(text("pick").font_size(11.0))
        })
        .popup_view(|calendar| {
            column()
                .padding(10.0)
                .bg(Color::hex(0x101a33))
                .color(Color::WHITE)
                .child(calendar)
        })
        .calendar_view(|calendar| {
            calendar
                .header_view(|previous, title, next| {
                    row()
                        .align(Align::Center)
                        .gap(4.0)
                        .child(title)
                        .child(previous)
                        .child(next)
                })
                .title_view(|month| text_rx(move || month.text()).color(Color::WHITE))
                .nav_view(|nav| {
                    let arrow = if nav.forward() { ">" } else { "<" };
                    column().size(28.0).center().child(text(arrow))
                })
                .weekday_view(|day| {
                    column()
                        .center()
                        .height(22.0)
                        .child(text(format!("{day:?}")[..1].to_owned()).font_size(11.0))
                })
                .day_view(|day| {
                    column()
                        .height(30.0)
                        .center()
                        .bg_rx(move || {
                            if day.selected() {
                                Color::hex(INDIGO)
                            } else {
                                Color::TRANSPARENT
                            }
                        })
                        .border_width(1.0)
                        .border_color_rx(move || {
                            let ring = day.focused() || day.today();
                            BorderColors(
                                [if ring {
                                    Color::WHITE
                                } else {
                                    Color::TRANSPARENT
                                }; 4],
                            )
                        })
                        .child(text_rx(move || day.date().day().to_string()))
                })
        })
}

fn screen(cx: Scope, replaced: bool) -> (Signal<Option<Date>>, Element) {
    let day = cx.signal(Date::new(2026, 12, 24));
    let today = Date::new(2026, 12, 31).expect("a date");
    let control = if replaced { own(day) } else { date_field(day) };
    let view = column()
        .align(Align::Start)
        .child(control.today(today).into_element());
    (day, view)
}

fn pair(replaced: bool) -> common::Mounted<Signal<Option<Date>>> {
    mount_with(TestApp::builder().size(360.0, 420.0), move |cx| {
        screen(cx, replaced)
    })
}

fn told(app: &TestApp) -> String {
    let mut out = Vec::new();
    for r in [Role::TextInput, Role::Dialog, Role::Table, Role::Cell] {
        for id in app.find_all(role(r)) {
            let name = app.ui().aria_label(id).map(|s| s.to_string());
            if r != Role::Cell || app.ui().focused() == Some(id) {
                out.push(format!("{r:?} {name:?} {}", value(app, id)));
            }
        }
    }
    for name in ["Previous month", "Next month"] {
        out.push(
            app.find_all(role_name(Role::Button, name))
                .len()
                .to_string(),
        );
    }
    out.join("; ")
}

#[test]
fn typing_keys_and_accessibility_are_those_of_the_themed_field() {
    let mut runs = Vec::new();
    for replaced in [false, true] {
        let mut m = pair(replaced);
        let mut run = Vec::new();
        let step = |app: &TestApp, day: Signal<Option<Date>>| {
            format!("{} | {:?}", told(app), day.get_untracked())
        };
        m.app.key("Tab");
        for key in [
            "Alt+ArrowDown",
            "ArrowRight",
            "ArrowDown",
            "PageDown",
            "Enter",
            "Alt+ArrowDown",
            "Escape",
            "Ctrl+A",
        ] {
            m.app.key(key);
            settle(&mut m.app);
            run.push(step(&m.app, m.state));
        }
        for typed in ["1.2.2027", "Enter", "Ctrl+A", "99", "Enter", "Escape"] {
            if typed.starts_with(char::is_numeric) {
                m.app.type_text(typed);
            } else {
                m.app.key(typed);
            }
            settle(&mut m.app);
            run.push(step(&m.app, m.state));
        }
        runs.push(run);
    }
    for (i, (a, b)) in runs[0].iter().zip(&runs[1]).enumerate() {
        assert_eq!(a, b, "step {i}");
    }
    assert_eq!(
        runs[0]
            .last()
            .map(|s| s.ends_with(&format!("{:?}", Date::new(2027, 2, 1)))),
        Some(true),
        "{:?}",
        runs[0].last()
    );
}

#[test]
fn the_parts_read_focus_invalid_and_open() {
    let mut m = pair(true);
    let s = STATE.get().expect("the field was built");
    assert!(!s.focused() && !s.invalid() && !s.open());
    m.app.click("pick");
    settle(&mut m.app);
    assert!(s.open() && !s.focused(), "the calendar has the keyboard");
    m.app
        .click(role_name(Role::Cell, "Tuesday, 15 December 2026"));
    settle(&mut m.app);
    assert_eq!(m.state.get_untracked(), Date::new(2026, 12, 15));
    assert!(!s.open() && s.focused());
    m.app.key("Ctrl+A");
    m.app.type_text("45");
    assert!(s.invalid());
    m.app.key("Escape");
    assert!(!s.invalid());
}

#[derive(Clone, Copy)]
struct Picker {
    color: Signal<Color>,
}

fn picker(cx: Scope, replaced: bool) -> (Picker, Element) {
    let color = cx.signal(Color::hex(0x3465d9));
    let theme = use_theme();
    let ink = move || theme.with(|t| t.colors.text);
    let mut control = color_picker(color);
    if replaced {
        control = control.field_view(move |field| {
            row()
                .align(Align::Center)
                .height(30.0)
                .padding_x(4.0)
                .min_width(0.0)
                .color_rx(ink)
                .border_bottom_rx(move || {
                    let color = if field.invalid() {
                        Color::hex(0xe03131)
                    } else if field.focused() {
                        Color::hex(INDIGO)
                    } else {
                        ink()
                    };
                    (if field.focused() { 3.0 } else { 1.0 }, color)
                })
        });
    }
    let view = column().color_rx(ink).child(control);
    (Picker { color }, view)
}

#[test]
fn own_color_fields_take_entries_like_the_themed_ones() {
    let mut runs = Vec::new();
    for replaced in [false, true] {
        let mut m = mount_with(TestApp::builder().size(300.0, 440.0), move |cx| {
            picker(cx, replaced)
        });
        let mut run = Vec::new();
        m.app.click(role_name(Role::TextInput, "Hex color"));
        m.app.key("Ctrl+A");
        m.app.type_text("ff8800");
        m.app.key("Enter");
        run.push(m.state.color.get_untracked());
        m.app.click(role_name(Role::SpinButton, "Green"));
        m.app.key("ArrowUp");
        m.app.key("Ctrl+A");
        m.app.type_text("10");
        m.app.key("Tab");
        run.push(m.state.color.get_untracked());
        let names: Vec<String> = [Role::TextInput, Role::SpinButton]
            .into_iter()
            .flat_map(|r| m.app.find_all(role(r)))
            .map(|id| {
                let name = m.app.ui().aria_label(id).map(|s| s.to_string());
                format!("{name:?} {}", value(&m.app, id))
            })
            .collect();
        runs.push((run, names));
    }
    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[0].0[0], Color::hex(0xff8800));
}

#[test]
fn dates_and_color_fields_of_the_apps_own() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(300.0, 400.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            |cx| screen(cx, true),
        );
        m.theme.set(theme.clone());
        m.app.render();
        m.app.key("Tab");
        m.app.key("Alt+ArrowDown");
        m.app.advance(500);
        sheet(&mut m.app, &format!("date_own_{name}"));
        m.app.snapshot(&format!("date_own_{name}"));

        let mut m = mount_with(
            TestApp::builder()
                .size(300.0, 420.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            |cx| picker(cx, true),
        );
        m.theme.set(theme);
        m.app.render();
        m.app.click(role_name(Role::TextInput, "Hex color"));
        settle(&mut m.app);
        sheet(&mut m.app, &format!("color_own_{name}"));
        m.app.snapshot(&format!("color_own_{name}"));
    }
}
