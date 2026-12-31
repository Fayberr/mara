use mara::prelude::*;
use mara::widgets::{
    Date, DateOrder, Time, TimeFormat, Weekday, date_field, date_range, time_field,
};

pub fn view(cx: Scope) -> Element {
    let today = Date::new(2026, 12, 15).unwrap_or_else(Date::today_utc);
    let due = cx.signal(today.checked_add_days(9));
    let stay = cx.signal(None);
    let arrival = cx.signal(Time::new(16, 30, 0));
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
            time_field(arrival)
                .format(TimeFormat::Hour12)
                .step(15 * 60)
                .width(200.0)
                .aria_label("Arrival time"),
        )
        .child(
            date_range(stay)
                .today(today)
                .first_weekday(Weekday::Sunday)
                .min_days(2)
                .max_days(14),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Dates and times").size(320.0, 420.0), view)
        .run()
}
