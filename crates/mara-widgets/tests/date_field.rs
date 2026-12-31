//! Date fields: typing, orders, what is refused and the calendar behind the
//! button.

mod common;

use common::{mount_with, settle};
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role_name, test_id};
use mara_ui::{IntoElement, Styled, column};
use mara_widgets::{Date, DateOrder, Weekday, date_field, text_input};

fn d(month: u8, day: u8) -> Date {
    Date::new(2026, month, day).expect("a real day")
}

#[derive(Clone, Copy)]
struct State {
    day: Signal<Option<Date>>,
    changes: Signal<u32>,
}

fn app(order: DateOrder) -> common::Mounted<State> {
    let mut m = mount_with(TestApp::builder().size(340.0, 420.0), move |cx| {
        let s = State {
            day: cx.signal(Some(d(12, 24))),
            changes: cx.signal(0),
        };
        let view = column()
            .gap(8.0)
            .child(
                date_field(s.day)
                    .order(order)
                    .today(d(12, 15))
                    .min(d(1, 1))
                    .blocked(|day| day.weekday() == Weekday::Sunday)
                    .on_change(move |_| s.changes.update(|c| *c += 1))
                    .width(200.0)
                    .test_id("date"),
            )
            .child(text_input(cx.signal(String::new())).test_id("other"));
        (s, view.into_element())
    });
    settle(&mut m.app);
    m
}

fn enter(app: &mut TestApp, text: &str) {
    app.click(test_id("date"));
    app.key("Ctrl+A");
    app.type_text(text);
    settle(app);
}

fn value_of(app: &TestApp) -> String {
    common::value(app, app.find(test_id("date")).expect("the field"))
}

/// The color of the field's left edge, halfway down.
fn edge(app: &TestApp) -> [u8; 3] {
    let id = app.find(test_id("date")).expect("the field");
    let r = app.ui().bounds(id).expect("laid out");
    common::pixel(app, r.x + 0.4, r.y + r.height / 2.0)
}

fn red(color: [u8; 3]) -> bool {
    color[0] > 150 && color[1] < 100
}

#[test]
fn every_order_writes_and_reads_its_own_way() {
    for (order, written, typed) in [
        (DateOrder::DayMonthYear, "24.12.2026", "5.3.2026"),
        (DateOrder::YearMonthDay, "2026-12-24", "2026-3-5"),
        (DateOrder::MonthDayYear, "12/24/2026", "3/5/2026"),
    ] {
        let mut m = app(order);
        assert_eq!(value_of(&m.app), written);
        enter(&mut m.app, typed);
        assert_eq!(
            m.state.day.get(),
            Some(d(12, 24)),
            "not before it is finished"
        );
        m.app.key("Enter");
        settle(&mut m.app);
        assert_eq!(m.state.day.get(), Some(d(3, 5)), "{order:?}");
        assert_eq!(m.state.changes.get(), 1);
    }
}

#[test]
fn nothing_changes_while_the_text_is_incomplete() {
    let mut m = app(DateOrder::DayMonthYear);
    enter(&mut m.app, "1");
    for next in [".", "3", ".", "2", "0", "2"] {
        m.app.type_text(next);
        assert_eq!(m.state.day.get(), Some(d(12, 24)));
        assert!(
            !red(edge(&m.app)),
            "unfinished is not yet wrong: {}",
            value_of(&m.app)
        );
    }
    // Leaving it there keeps it, marked, and keeps the value.
    m.app.click(test_id("other"));
    settle(&mut m.app);
    assert_eq!(value_of(&m.app), "1.3.202");
    assert!(red(edge(&m.app)));
    assert_eq!(m.state.day.get(), Some(d(12, 24)));
    assert_eq!(m.state.changes.get(), 0);
    // Finished on leaving, it counts.
    enter(&mut m.app, "1.3.2026");
    m.app.click(test_id("other"));
    settle(&mut m.app);
    // 1 March 2026 is a Sunday.
    assert_eq!(m.state.day.get(), Some(d(12, 24)));
    assert!(red(edge(&m.app)), "a blocked day is refused");
    enter(&mut m.app, "2.3.2026");
    m.app.click(test_id("other"));
    settle(&mut m.app);
    assert_eq!(m.state.day.get(), Some(d(3, 2)));
    assert_eq!(value_of(&m.app), "02.03.2026");
    assert!(!red(edge(&m.app)));
}

#[test]
fn impossible_dates_show_as_invalid_and_escape_takes_them_back() {
    let mut m = app(DateOrder::DayMonthYear);
    for text in ["31.2.2026", "41", "3.13", "1.1.2025", "abc"] {
        enter(&mut m.app, text);
        m.app.key("Enter");
        settle(&mut m.app);
        assert_eq!(m.state.day.get(), Some(d(12, 24)), "{text}");
        assert!(red(edge(&m.app)), "{text}");
        assert_eq!(value_of(&m.app), text, "what was typed stays");
        m.app.key("Escape");
        settle(&mut m.app);
        assert_eq!(value_of(&m.app), "24.12.2026");
        assert!(!red(edge(&m.app)));
    }
}

#[test]
fn an_empty_field_is_no_date_and_the_app_can_set_one() {
    let mut m = app(DateOrder::DayMonthYear);
    enter(&mut m.app, "");
    m.app.key("Backspace");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(m.state.day.get(), None);
    assert!(m.app.find("dd.mm.yyyy").is_some());
    assert!(!red(edge(&m.app)));
    m.state.day.set(Some(d(7, 7)));
    settle(&mut m.app);
    assert_eq!(value_of(&m.app), "07.07.2026");
}

#[test]
fn the_button_and_alt_down_open_a_calendar_that_gives_the_keyboard_back() {
    let mut m = app(DateOrder::DayMonthYear);
    let open = role_name(Role::Button, "Open calendar");
    m.app.click(open.clone());
    settle(&mut m.app);
    assert!(m.app.find("December 2026").is_some());
    // On the chosen day: one to the left and take it.
    m.app.key("Left");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(m.state.day.get(), Some(d(12, 23)));
    assert_eq!(value_of(&m.app), "23.12.2026");
    assert_eq!(m.state.changes.get(), 1);
    assert!(m.app.find("December 2026").is_none(), "closed");
    m.app.key("Ctrl+A");
    m.app.type_text("2.2.2026");
    m.app.key("Alt+Down");
    settle(&mut m.app);
    // What was typed counts, and the calendar shows it.
    assert!(m.app.find("February 2026").is_some(), "{}", m.app.tree());
    m.app.key("Escape");
    settle(&mut m.app);
    assert!(m.app.find("February 2026").is_none());
    m.app.key("Ctrl+A");
    m.app.type_text("3.2.2026");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(
        m.state.day.get(),
        Some(d(2, 3)),
        "the text has the keys again"
    );
}
