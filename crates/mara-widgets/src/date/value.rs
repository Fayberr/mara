//! A day in the proleptic Gregorian calendar, without time or time zone.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Days of the week, Monday first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    const ALL: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];

    /// 0 for Monday to 6 for Sunday.
    pub fn index(self) -> usize {
        self as usize
    }

    /// The day `days` after this one.
    pub fn plus(self, days: usize) -> Weekday {
        Self::ALL[(self.index() + days % 7) % 7]
    }
}

/// A day from 1 January of year 1 to 31 December 9999.
///
/// ```
/// use mara_widgets::{Date, Weekday};
/// let day = Date::new(2026, 12, 31).expect("a real day");
/// assert_eq!(day.weekday(), Weekday::Thursday);
/// assert_eq!(day.checked_add_days(1), Date::new(2027, 1, 1));
/// assert_eq!(Date::new(2025, 2, 29), None);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

/// Day number of 1970-01-01 is 0.
const fn number(year: i32, month: u8, day: u8) -> i64 {
    let y = year as i64 - (month <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let from_march = (month as i64 + 9) % 12;
    let doy = (153 * from_march + 2) / 5 + day as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

impl Date {
    /// 1 January of year 1.
    pub const MIN: Date = Date {
        year: 1,
        month: 1,
        day: 1,
    };
    /// 31 December 9999.
    pub const MAX: Date = Date {
        year: 9999,
        month: 12,
        day: 31,
    };

    /// `None` if there is no such day.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        let known = (1..=9999).contains(&year) && (1..=12).contains(&month);
        (known && day >= 1 && day <= Self::days_in_month(year, month)).then_some(Date {
            year,
            month,
            day,
        })
    }

    pub fn year(self) -> i32 {
        self.year
    }

    /// 1 to 12.
    pub fn month(self) -> u8 {
        self.month
    }

    /// 1 to 31.
    pub fn day(self) -> u8 {
        self.day
    }

    pub fn is_leap_year(year: i32) -> bool {
        year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
    }

    /// 28 to 31, and 0 for a month outside 1 to 12.
    pub fn days_in_month(year: i32, month: u8) -> u8 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if Self::is_leap_year(year) => 29,
            2 => 28,
            _ => 0,
        }
    }

    pub fn weekday(self) -> Weekday {
        // Day 0 was a Thursday.
        let index = (number(self.year, self.month, self.day) + 3).rem_euclid(7);
        Weekday::ALL[index as usize]
    }

    /// How many days `later` is after this day, negative if it is before.
    pub fn days_until(self, later: Date) -> i64 {
        number(later.year, later.month, later.day) - number(self.year, self.month, self.day)
    }

    fn from_number(days: i64) -> Option<Date> {
        if !(number(1, 1, 1)..=number(9999, 12, 31)).contains(&days) {
            return None;
        }
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let from_march = (5 * doy + 2) / 153;
        let day = doy - (153 * from_march + 2) / 5 + 1;
        let month = if from_march < 10 {
            from_march + 3
        } else {
            from_march - 9
        };
        let year = yoe + era * 400 + i64::from(month <= 2);
        Date::new(year as i32, month as u8, day as u8)
    }

    /// `None` outside [`MIN`](Self::MIN) to [`MAX`](Self::MAX).
    pub fn checked_add_days(self, days: i64) -> Option<Date> {
        Self::from_number(number(self.year, self.month, self.day).checked_add(days)?)
    }

    /// The same day of the month, or the month's last if it is shorter.
    pub fn checked_add_months(self, months: i64) -> Option<Date> {
        let index = i64::from(self.year) * 12 + i64::from(self.month) - 1;
        let index = index.checked_add(months)?;
        let year = i32::try_from(index.div_euclid(12)).ok()?;
        let month = index.rem_euclid(12) as u8 + 1;
        let day = self.day.min(Self::days_in_month(year, month));
        Date::new(year, month, day)
    }

    /// The day it is now in UTC by the system clock, which near midnight is
    /// not the day where the user is. Apps that know the local day give it to
    /// the calendar with `today`.
    pub fn today_utc() -> Date {
        let seconds = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(after) => i64::try_from(after.as_secs()).unwrap_or(0),
            Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(0),
        };
        Self::from_number(seconds.div_euclid(86_400)).unwrap_or(Date::MIN)
    }
}

/// `2026-12-31`.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl fmt::Debug for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Days from `start` to `end`, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DateRange {
    start: Date,
    end: Date,
}

impl DateRange {
    /// The days between the two, whichever comes first.
    pub fn new(a: Date, b: Date) -> DateRange {
        DateRange {
            start: a.min(b),
            end: a.max(b),
        }
    }

    pub fn start(self) -> Date {
        self.start
    }

    pub fn end(self) -> Date {
        self.end
    }

    /// The number of days, including both ends.
    pub fn days(self) -> u32 {
        (self.start.days_until(self.end) + 1) as u32
    }

    pub fn contains(self, day: Date) -> bool {
        (self.start..=self.end).contains(&day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Weekday::*;

    fn d(year: i32, month: u8, day: u8) -> Date {
        Date::new(year, month, day).expect("a real day")
    }

    #[test]
    fn known_days_fall_on_their_weekdays() {
        for (date, weekday) in [
            (d(1, 1, 1), Monday),
            (d(1582, 10, 15), Friday),
            (d(1600, 1, 1), Saturday),
            (d(1700, 1, 1), Friday),
            (d(1776, 7, 4), Thursday),
            (d(1900, 1, 1), Monday),
            (d(1900, 3, 1), Thursday),
            (d(1969, 7, 20), Sunday),
            (d(1970, 1, 1), Thursday),
            (d(2000, 1, 1), Saturday),
            (d(2000, 2, 29), Tuesday),
            (d(2024, 2, 29), Thursday),
            (d(2026, 12, 31), Thursday),
            (d(2100, 3, 1), Monday),
            (d(9999, 12, 31), Friday),
        ] {
            assert_eq!(date.weekday(), weekday, "{date}");
        }
    }

    #[test]
    fn months_and_leap_years() {
        for (year, leap) in [(1600, true), (1700, false), (1900, false), (2000, true)] {
            assert_eq!(Date::is_leap_year(year), leap, "{year}");
        }
        assert_eq!(Date::days_in_month(2023, 2), 28);
        assert_eq!(Date::days_in_month(2024, 2), 29);
        assert_eq!(Date::days_in_month(2024, 4), 30);
        assert_eq!(Date::days_in_month(2024, 13), 0);
        for (y, m, day) in [(2025, 2, 29), (2024, 4, 31), (2024, 0, 1), (2024, 1, 0)] {
            assert_eq!(Date::new(y, m, day), None);
        }
        assert_eq!(Date::new(0, 1, 1), None);
        assert_eq!(Date::new(10_000, 1, 1), None);
    }

    #[test]
    fn every_day_from_1600_to_9999_follows_the_one_before() {
        let mut date = d(1600, 1, 1);
        let (mut weekday, mut count) = (date.weekday(), 1_i64);
        while let Some(next) = date.checked_add_days(1) {
            let same_month = next.month == date.month && next.day == date.day + 1;
            let next_month = next.day == 1
                && date.day == Date::days_in_month(date.year, date.month)
                && (next.month == date.month + 1 || (next.month == 1 && date.month == 12));
            assert!(same_month || next_month, "{date} then {next}");
            weekday = weekday.plus(1);
            assert_eq!(next.weekday(), weekday, "{next}");
            (date, count) = (next, count + 1);
        }
        assert_eq!(date, Date::MAX);
        // 21 times the 146 097 days of 400 years.
        assert_eq!(count, 21 * 146_097);
        assert_eq!(d(1600, 1, 1).days_until(Date::MAX), count - 1);
    }

    #[test]
    fn arithmetic_is_checked_and_months_keep_the_day_if_they_can() {
        assert_eq!(Date::MAX.checked_add_days(1), None);
        assert_eq!(Date::MIN.checked_add_days(-1), None);
        assert_eq!(Date::MIN.checked_add_days(i64::MAX), None);
        assert_eq!(Date::MIN.checked_add_months(i64::MIN), None);
        assert_eq!(Date::MIN.checked_add_months(-1), None);
        assert_eq!(Date::MAX.checked_add_months(1), None);
        assert_eq!(d(2024, 1, 31).checked_add_months(1), Some(d(2024, 2, 29)));
        assert_eq!(d(2024, 2, 29).checked_add_months(12), Some(d(2025, 2, 28)));
        assert_eq!(
            d(2024, 1, 15).checked_add_months(-13),
            Some(d(2022, 12, 15))
        );
        assert_eq!(d(2026, 3, 5).to_string(), "2026-03-05");
        let range = DateRange::new(d(2026, 3, 9), d(2026, 3, 5));
        assert_eq!((range.start(), range.end()), (d(2026, 3, 5), d(2026, 3, 9)));
    }
}
