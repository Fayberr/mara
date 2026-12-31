//! Calendars: keys, pointer, focus, ranges, limits and what a screen reader
//! hears.

mod common;

use common::{Settled, mount_with, settle};
use mara_reactive::Signal;
use mara_testing::{Damage, Role, TestApp, role, role_name};
use mara_ui::{Element, IntoElement, Rect, column};
use mara_widgets::{CalendarNames, Date, DateRange, Weekday, calendar, calendar_range, text_input};

fn d(month: u8, day: u8) -> Date {
    Date::new(2026, month, day).expect("a real day")
}

#[derive(Clone, Copy)]
struct State {
    day: Signal<Option<Date>>,
    range: Signal<Option<DateRange>>,
    shown: Signal<Date>,
    changes: Signal<u32>,
}

/// December 2026 begins on a Tuesday. Today is the 15th, Sundays are blocked,
/// and days run from 10 November to 20 January.
fn view(ranged: bool) -> impl Fn(mara_reactive::Scope) -> (State, Element) {
    move |cx| {
        let s = State {
            day: cx.signal(None),
            range: cx.signal(None),
            shown: cx.signal(d(12, 15)),
            changes: cx.signal(0),
        };
        let view = if ranged {
            calendar_range(s.range).on_range(move |_| s.changes.update(|c| *c += 1))
        } else {
            calendar(s.day).on_change(move |_| s.changes.update(|c| *c += 1))
        };
        let view = view
            .today(d(12, 15))
            .shown(s.shown)
            .min(d(11, 10))
            .max(Date::new(2027, 1, 20).expect("a real day"))
            .blocked(|day| day.weekday() == Weekday::Sunday);
        (s, view.into_element())
    }
}

fn app(ranged: bool) -> common::Mounted<State> {
    let mut m = mount_with(TestApp::builder().size(300.0, 320.0), view(ranged));
    settle(&mut m.app);
    m
}

fn press(app: &mut TestApp, keys: &str) {
    app.key(keys);
    settle(app);
}

fn focused(app: &TestApp) -> String {
    let tree = app.ui().access_tree();
    tree.iter()
        .find(|n| n.state.focused)
        .map(|n| n.name.to_string())
        .unwrap_or_default()
}

fn name(day: Date) -> String {
    let names = CalendarNames::default();
    format!(
        "{}, {} {} {}",
        names.weekdays[day.weekday().index()],
        day.day(),
        names.months[usize::from(day.month() - 1)],
        day.year()
    )
}

/// The cell of `day`, whatever is said after its date.
fn cell(app: &TestApp, day: Date) -> mara_testing::NodeId {
    let mut wanted = name(day);
    if day == d(12, 15) {
        wanted.push_str(", today");
    }
    if day.weekday() == Weekday::Sunday {
        wanted.push_str(", unavailable");
    }
    app.find(role_name(Role::Cell, &wanted))
        .expect("the day is shown")
}

fn click_day(app: &mut TestApp, day: Date) {
    let r: Rect = app.ui().bounds(cell(app, day)).expect("laid out");
    app.click_at(r.x + r.width / 2.0, r.y + r.height / 2.0);
    settle(app);
}

#[test]
fn the_keys_walk_the_grid_as_aria_says() {
    let mut m = app(false);
    // Previous, next, then the grid is one stop: the day it is on.
    press(&mut m.app, "Tab");
    press(&mut m.app, "Tab");
    press(&mut m.app, "Tab");
    assert_eq!(focused(&m.app), format!("{}, today", name(d(12, 15))));
    for (key, day) in [
        ("Right", d(12, 16)),
        ("Down", d(12, 23)),
        ("Left", d(12, 22)),
        ("Up", d(12, 15)),
        ("Home", d(12, 14)),
        ("End", d(12, 20)),
        ("Down", d(12, 27)),
        ("PageUp", d(11, 27)),
        ("PageDown", d(12, 27)),
        ("Down", Date::new(2027, 1, 3).expect("a real day")),
        ("Up", d(12, 27)),
    ] {
        press(&mut m.app, key);
        assert_eq!(m.state.shown.get(), day, "{key}");
        assert!(
            focused(&m.app).starts_with(&name(day)),
            "{key}: {}",
            focused(&m.app)
        );
    }
    // Years and months stop at the limits.
    press(&mut m.app, "Shift+PageDown");
    assert_eq!(
        m.state.shown.get(),
        Date::new(2027, 1, 20).expect("a real day")
    );
    press(&mut m.app, "Right");
    assert_eq!(
        m.state.shown.get(),
        Date::new(2027, 1, 20).expect("a real day")
    );
    press(&mut m.app, "Shift+PageUp");
    assert_eq!(m.state.shown.get(), d(11, 10));
    press(&mut m.app, "Left");
    assert_eq!(m.state.shown.get(), d(11, 10));
    assert_eq!(m.state.day.get(), None, "walking chooses nothing");
    press(&mut m.app, "Tab");
    assert_ne!(focused(&m.app), name(d(11, 11)), "Tab leaves the grid");
}

#[test]
fn enter_space_and_a_click_choose_but_not_blocked_days() {
    let mut m = app(false);
    click_day(&mut m.app, d(12, 9));
    assert_eq!(m.state.day.get(), Some(d(12, 9)));
    press(&mut m.app, "Right");
    press(&mut m.app, "Enter");
    assert_eq!(m.state.day.get(), Some(d(12, 10)));
    press(&mut m.app, "Right");
    press(&mut m.app, "Space");
    assert_eq!(m.state.day.get(), Some(d(12, 11)));
    assert_eq!(m.state.changes.get(), 3);
    // Sunday the 13th can be walked to and not taken.
    press(&mut m.app, "Right");
    press(&mut m.app, "Right");
    assert!(focused(&m.app).ends_with("unavailable"));
    press(&mut m.app, "Enter");
    click_day(&mut m.app, d(12, 13));
    assert_eq!(m.state.day.get(), Some(d(12, 11)));
    assert_eq!(m.state.changes.get(), 3);
    m.app.assert_idle_after_settling();
}

#[test]
fn a_value_set_by_the_app_turns_the_page_and_is_read_back() {
    let mut m = app(false);
    m.state.day.set(Date::new(2027, 1, 5));
    settle(&mut m.app);
    assert_eq!(
        m.state.shown.get(),
        Date::new(2027, 1, 5).expect("a real day")
    );
    assert_eq!(m.state.changes.get(), 0);
    m.state
        .shown
        .set(Date::new(2031, 6, 1).expect("a real day"));
    settle(&mut m.app);
    assert_eq!(
        m.state.shown.get(),
        Date::new(2027, 1, 20).expect("a real day")
    );
}

#[test]
fn a_range_takes_two_ends_in_either_order_and_escape_gives_up_the_first() {
    let mut m = app(true);
    click_day(&mut m.app, d(12, 18));
    assert_eq!(m.state.range.get(), None, "one end is no range");
    click_day(&mut m.app, d(12, 9));
    assert_eq!(
        m.state.range.get(),
        Some(DateRange::new(d(12, 9), d(12, 18)))
    );
    assert_eq!(m.state.changes.get(), 1);
    click_day(&mut m.app, d(12, 2));
    press(&mut m.app, "Escape");
    press(&mut m.app, "Right");
    assert_eq!(
        m.state.range.get(),
        Some(DateRange::new(d(12, 9), d(12, 18)))
    );
    // By keys, over a blocked Sunday.
    press(&mut m.app, "Enter");
    press(&mut m.app, "Down");
    press(&mut m.app, "Enter");
    assert_eq!(
        m.state.range.get(),
        Some(DateRange::new(d(12, 3), d(12, 10)))
    );
    let tree = m.app.ui().access_tree();
    let chosen = tree.iter().filter(|n| n.state.selected).count();
    assert_eq!(chosen, 8, "both ends and the days between");
}

#[test]
fn the_buttons_turn_the_month_and_stop_at_the_limits() {
    let mut m = app(false);
    let previous = role_name(Role::Button, "Previous month");
    let next = role_name(Role::Button, "Next month");
    m.app.click(previous.clone());
    settle(&mut m.app);
    assert_eq!(m.state.shown.get(), d(11, 15));
    assert!(m.app.find("November 2026").is_some());
    let id = m.app.find(previous.clone()).expect("the button");
    let tree = m.app.tree();
    assert!(
        m.app.ui().bounds(id).is_some() && tree.contains("[disabled]"),
        "{tree}"
    );
    m.app.click(next.clone());
    m.app.click(next);
    settle(&mut m.app);
    assert!(m.app.find("January 2027").is_some());
}

#[test]
fn a_screen_reader_hears_a_grid_with_named_days() {
    let m = app(false);
    let grid = m.app.find(role_name(Role::Table, "December 2026"));
    assert!(grid.is_some(), "{}", m.app.tree());
    assert_eq!(m.app.find_all(role(Role::ColumnHeader)).len(), 7);
    assert_eq!(m.app.find_all(role(Role::Row)).len(), 7);
    assert_eq!(
        m.app.find_all(role(Role::Cell)).len(),
        31,
        "blank cells are unheard"
    );
    cell(&m.app, d(12, 31));
    cell(&m.app, d(12, 6));
}

#[test]
fn weeks_start_where_asked_and_names_are_the_apps() {
    let mut names = CalendarNames::default();
    names.months[11] = "Dezember".into();
    names.weekdays_short[6] = "So".into();
    let mut m = mount_with(TestApp::builder().size(300.0, 320.0), move |cx| {
        let day = cx.signal(Some(d(12, 1)));
        let view = calendar(day)
            .today(d(12, 15))
            .first_weekday(Weekday::Sunday)
            .names(names.clone());
        ((), view.into_element())
    });
    settle(&mut m.app);
    assert!(m.app.find("Dezember 2026").is_some());
    let x = |text: &str| {
        let id = m.app.find(text).expect("a text");
        m.app.ui().bounds(id).expect("laid out").x
    };
    assert!(x("So") < x("Mo"), "Sunday comes first");
    // Tuesday the 1st is the third column.
    assert!((x("1") + 2.0 - x("Tu")).abs() < 8.0);
    press(&mut m.app, "Tab");
    press(&mut m.app, "Tab");
    press(&mut m.app, "Tab");
    press(&mut m.app, "Home");
    assert!(
        focused(&m.app).starts_with("Sunday, 29 November"),
        "{}",
        focused(&m.app)
    );
}

#[test]
fn moving_repaints_only_part_and_looks_like_a_whole_frame() {
    let mut m = mount_with(
        TestApp::builder().size(300.0, 320.0).verify_damage(true),
        view(true),
    );
    settle(&mut m.app);
    click_day(&mut m.app, d(12, 9));
    press(&mut m.app, "Right");
    assert!(matches!(m.app.last_damage(), Damage::Rects(_)));
    press(&mut m.app, "Down");
    press(&mut m.app, "Enter");
    press(&mut m.app, "PageDown");
    let r = m.app.ui().bounds(
        m.app
            .find(role_name(Role::Button, "Previous month"))
            .expect("button"),
    );
    let r = r.expect("laid out");
    m.app.move_to(r.x + 4.0, r.y + 4.0);
    settle(&mut m.app);
}

#[test]
fn own_days_keep_the_behaviour() {
    let mut m = mount_with(TestApp::builder().size(300.0, 320.0), |cx| {
        let day = cx.signal(None);
        let view = calendar(day)
            .today(d(12, 15))
            .day_view(|s| {
                mara_ui::text_rx(move || {
                    let mark = if s.selected() { "*" } else { "" };
                    format!("{}{mark}", s.date().day())
                })
            })
            .title_view(|t| mara_ui::text_rx(move || format!("{}/{}", t.month(), t.year())));
        (
            day,
            column()
                .child(view)
                .child(text_input(cx.signal(String::new()))),
        )
    });
    settle(&mut m.app);
    assert!(m.app.find("12/2026").is_some());
    click_day(&mut m.app, d(12, 9));
    assert_eq!(m.state.get(), Some(d(12, 9)));
    assert!(m.app.find("9*").is_some());
    press(&mut m.app, "Right");
    press(&mut m.app, "Enter");
    assert!(m.app.find("10*").is_some());
}

#[test]
fn range_length_and_blocked_ends_hold_for_pointer_and_keyboard() {
    let mut m = mount_with(TestApp::builder().size(300.0, 320.0), |cx| {
        let value = cx.signal(None);
        let widget = mara_widgets::date_range(value)
            .today(d(12, 15))
            .min_days(3)
            .max_days(6)
            .blocked(|day| day.weekday() == Weekday::Sunday);
        (value, widget.into_element())
    });
    settle(&mut m.app);
    click_day(&mut m.app, d(12, 13));
    assert_eq!(
        m.state.get(),
        None,
        "a blocked first end does not start a range"
    );
    click_day(&mut m.app, d(12, 11));
    press(&mut m.app, "Right");
    press(&mut m.app, "Enter");
    assert_eq!(m.state.get(), None, "both ends count toward the minimum");
    click_day(&mut m.app, d(12, 13));
    assert_eq!(
        m.state.get(),
        None,
        "the blocked Sunday cannot end the range"
    );
    press(&mut m.app, "Down");
    press(&mut m.app, "Enter");
    assert_eq!(m.state.get(), None, "the range is longer than six days");
    press(&mut m.app, "Up");
    press(&mut m.app, "Right");
    press(&mut m.app, "Enter");
    let range = m.state.get().expect("Monday ends the range");
    assert_eq!(range, DateRange::new(d(12, 11), d(12, 14)));
    assert_eq!(range.days(), 4);
}

#[test]
fn a_day_too_far_away_begins_a_new_range() {
    let mut m = mount_with(TestApp::builder().size(300.0, 320.0), |cx| {
        let value = cx.signal(None);
        let widget = mara_widgets::date_range(value)
            .today(d(12, 15))
            .min_days(2)
            .max_days(4);
        (value, widget.into_element())
    });
    settle(&mut m.app);
    // Taken before, since days out of reach are called unavailable while choosing.
    let [third, far, end] = [3, 14, 16].map(|day| {
        let r = m.app.ui().bounds(cell(&m.app, d(12, day)));
        r.expect("laid out").center()
    });
    let click = |app: &mut TestApp, at: mara_types::Point| {
        app.click_at(at.x, at.y);
        settle(app);
    };
    click(&mut m.app, third);
    click(&mut m.app, third);
    assert_eq!(m.state.get(), None, "too short: the first day stays");
    click(&mut m.app, far);
    assert_eq!(m.state.get(), None);
    click(&mut m.app, end);
    assert_eq!(m.state.get(), Some(DateRange::new(d(12, 14), d(12, 16))));
}

#[test]
fn range_preview_follows_the_pointer_then_keyboard_across_weeks() {
    let mut m = app(true);
    click_day(&mut m.app, d(12, 11));
    let end = cell(&m.app, d(12, 15));
    let bounds = m.app.ui().bounds(end).expect("a day bounds");
    m.app.move_to(
        bounds.x + bounds.width / 2.0,
        bounds.y + bounds.height / 2.0,
    );
    settle(&mut m.app);
    let highlighted = |app: &TestApp| {
        app.ui()
            .access_tree()
            .iter()
            .filter(|n| n.state.selected)
            .count()
    };
    assert_eq!(
        highlighted(&m.app),
        5,
        "including the blocked Sunday in between"
    );
    assert_eq!(m.state.range.get(), None);
    press(&mut m.app, "Down");
    assert_eq!(highlighted(&m.app), 8, "one week from the keyboard anchor");
    m.app.move_to(
        bounds.x + bounds.width / 2.0 + 1.0,
        bounds.y + bounds.height / 2.0,
    );
    settle(&mut m.app);
    assert_eq!(highlighted(&m.app), 5, "even a move inside the same cell");
    press(&mut m.app, "Escape");
    assert_eq!(highlighted(&m.app), 0);
    assert_eq!(m.state.changes.get(), 0);
}

#[test]
fn rtl_calendar_week_and_month_navigation_follow_the_visible_order() {
    use mara_ui::{Direction, Styled};

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(300.0, 320.0), move |cx| {
            let (s, calendar) = view(false)(cx);
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (s, calendar.direction(dir))
        });
        let button_x = |app: &TestApp, name| {
            let id = app
                .find(role_name(Role::Button, name))
                .expect("month button");
            app.ui().bounds(id).expect("month button bounds").center().x
        };
        assert_eq!(
            button_x(&m.app, "Previous month") > button_x(&m.app, "Next month"),
            rtl
        );
        let earlier = m.app.ui().bounds(cell(&m.app, d(12, 14))).expect("Monday");
        let later = m
            .app
            .ui()
            .bounds(cell(&m.app, d(12, 16)))
            .expect("Wednesday");
        assert_eq!(earlier.x > later.x, rtl);
        click_day(&mut m.app, d(12, 15));
        press(&mut m.app, "Left");
        assert_eq!(m.state.shown.get(), if rtl { d(12, 16) } else { d(12, 14) });
        press(&mut m.app, "Right");
        assert_eq!(m.state.shown.get(), d(12, 15));
        m.app.click(role_name(Role::Button, "Previous month"));
        assert_eq!(m.state.shown.get().month(), 11);
    }
}
