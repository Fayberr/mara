use mara::prelude::*;
use mara::widgets::{Date, DateOrder, Weekday, calendar_range, date_field};

pub fn view(cx: Scope) -> Element {
    let today = Date::new(2026, 12, 15).unwrap_or_else(Date::today_utc);
    let due = cx.signal(today.checked_add_days(9));
    let stay = cx.signal(None);
    column()
        .gap(12.0)
        .padding(16.0)
        .align(Align::Start)
        .child(
            date_field(due)
                .order(DateOrder::YearMonthDay)
                .today(today)
                .min(today)
                .blocked(|day| day.weekday() == Weekday::Sunday)
                .width(200.0)
                .aria_label("Due"),
        )
        .child(
            calendar_range(stay)
                .today(today)
                .first_weekday(Weekday::Sunday),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Dates").size(320.0, 380.0), view)
        .run()
}
