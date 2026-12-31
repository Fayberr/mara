//! The words a calendar shows and says.

use mara_types::SharedStr;

/// The words of a calendar. The default is English.
///
/// ```
/// use mara_widgets::CalendarNames;
/// let mut names = CalendarNames::default();
/// names.months[0] = "Januar".into();
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct CalendarNames {
    /// January first.
    pub months: [SharedStr; 12],
    /// Monday first, whatever day the calendar starts its weeks on.
    pub weekdays: [SharedStr; 7],
    /// The column titles, Monday first.
    pub weekdays_short: [SharedStr; 7],
    pub previous_month: SharedStr,
    pub next_month: SharedStr,
    /// Said of the day that is today.
    pub today: SharedStr,
    /// Said of a day that cannot be chosen.
    pub unavailable: SharedStr,
    /// The button of a date field.
    pub open: SharedStr,
}

fn words<const N: usize>(words: [&'static str; N]) -> [SharedStr; N] {
    words.map(SharedStr::from_static)
}

impl Default for CalendarNames {
    fn default() -> Self {
        CalendarNames {
            months: words([
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ]),
            weekdays: words([
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
                "Sunday",
            ]),
            weekdays_short: words(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]),
            previous_month: SharedStr::from_static("Previous month"),
            next_month: SharedStr::from_static("Next month"),
            today: SharedStr::from_static("today"),
            unavailable: SharedStr::from_static("unavailable"),
            open: SharedStr::from_static("Open calendar"),
        }
    }
}
