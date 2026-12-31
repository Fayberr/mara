//! How calendars and date fields look, in every state.

mod common;

use common::{looks, mount_with, settle, sheet};
use mara_testing::{Role, TestApp, role_name, test_id};
use mara_ui::{Element, IntoElement, Styled, column, row};
use mara_widgets::{
    Date, DateRange, Weekday, calendar, calendar_range, date_field, text_input, use_theme,
};

fn d(day: u8) -> Date {
    Date::new(2026, 12, day).expect("a real day")
}

fn all(cx: mara_reactive::Scope) -> ((), Element) {
    let theme = use_theme();
    let range = cx.signal(Some(DateRange::new(d(8), d(18))));
    let one = cx.signal(Some(d(23)));
    let typed = cx.signal(Some(d(24)));
    let name = cx.signal(String::from("Text field"));
    let view = column()
        .gap(12.0)
        .color_rx(move || theme.with(|t| t.colors.text))
        .child(
            row()
                .gap(24.0)
                .child(calendar_range(range).today(d(15)))
                .child(
                    calendar(one)
                        .today(d(15))
                        .first_weekday(Weekday::Sunday)
                        .min(d(3))
                        .blocked(|day| day.weekday() == Weekday::Saturday),
                ),
        )
        // A text field beside, to compare heights, insets and baselines.
        .child(
            row()
                .gap(24.0)
                .child(text_input(name).width(160.0))
                .child(date_field(typed).today(d(15)).width(160.0).test_id("date"))
                .child(date_field(cx.signal(None)).width(160.0).disabled(true)),
        );
    ((), view.into_element())
}

#[test]
fn calendars_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(580.0, 440.0)
                .scale(scale)
                .verify_damage(true)
                .clear(theme.colors.canvas),
            all,
        );
        m.theme.set(theme);
        settle(&mut m.app);
        sheet(&mut m.app, &format!("calendar_{name}_rest"));
        m.app.snapshot(&format!("calendar_{name}"));
        // The keyboard on a day of the range, then on a free one.
        for _ in 0..3 {
            m.app.key("Tab");
        }
        sheet(&mut m.app, &format!("calendar_{name}_focus_end"));
        m.app.key("Right");
        sheet(&mut m.app, &format!("calendar_{name}_focus_free"));
        m.app.key("Left");
        m.app.key("Left");
        sheet(&mut m.app, &format!("calendar_{name}_focus_between"));
        let id = m
            .app
            .find_all(role_name(Role::Cell, "Wednesday, 2 December 2026"))[0];
        let r = m.app.ui().bounds(id).expect("laid out");
        m.app.move_to(r.x + 18.0, r.y + 15.0);
        sheet(&mut m.app, &format!("calendar_{name}_hover"));
        m.app.click_at(r.x + 18.0, r.y + 15.0);
        m.app.move_to(r.x + 18.0 + 72.0, r.y + 15.0 + 36.0);
        sheet(&mut m.app, &format!("calendar_{name}_picking"));
        m.app.key("Escape");
        m.app.click(test_id("date"));
        sheet(&mut m.app, &format!("calendar_{name}_field_focus"));
        m.app.key("Ctrl+A");
        m.app.type_text("31.2.2026");
        sheet(&mut m.app, &format!("calendar_{name}_field_invalid"));
        m.app.key("Escape");
        m.app.key("Alt+Down");
        sheet(&mut m.app, &format!("calendar_{name}_popup"));
    }
}
