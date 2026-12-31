//! Reading a date as it is typed.

use super::value::Date;

/// The order in which day, month and year are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateOrder {
    #[default]
    DayMonthYear,
    YearMonthDay,
    MonthDayYear,
}

impl DateOrder {
    /// The character between the parts unless another is asked for.
    pub(super) fn separator(self) -> char {
        match self {
            DateOrder::DayMonthYear => '.',
            DateOrder::YearMonthDay => '-',
            DateOrder::MonthDayYear => '/',
        }
    }

    pub(super) fn write(self, date: Date, separator: char) -> String {
        let (y, m, d) = (date.year(), date.month(), date.day());
        let s = separator;
        match self {
            DateOrder::DayMonthYear => format!("{d:02}{s}{m:02}{s}{y:04}"),
            DateOrder::YearMonthDay => format!("{y:04}{s}{m:02}{s}{d:02}"),
            DateOrder::MonthDayYear => format!("{m:02}{s}{d:02}{s}{y:04}"),
        }
    }

    pub(super) fn placeholder(self, separator: char) -> String {
        let s = separator;
        match self {
            DateOrder::DayMonthYear => format!("dd{s}mm{s}yyyy"),
            DateOrder::YearMonthDay => format!("yyyy{s}mm{s}dd"),
            DateOrder::MonthDayYear => format!("mm{s}dd{s}yyyy"),
        }
    }
}

/// What a text says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Typed {
    Empty,
    /// Could still become a date.
    Incomplete,
    Date(Date),
    /// No way of typing on makes it a date.
    Wrong,
}

/// Reads `text`, whose parts may be split by any of `.`, `-`, `/`, a space or
/// `separator`. A year has four digits, a day or month one or two.
pub(super) fn read(text: &str, order: DateOrder, separator: char) -> Typed {
    let text = text.trim();
    if text.is_empty() {
        return Typed::Empty;
    }
    let splits = |c: char| matches!(c, '.' | '-' | '/' | ' ') || c == separator;
    let parts: Vec<&str> = text.split(splits).collect();
    if parts.len() > 3 {
        // A date in a locale that ends with a separator, such as `1.2.2026.`
        return Typed::Wrong;
    }
    // Which part is the year, the month and the day.
    let (year_at, month_at, day_at) = match order {
        DateOrder::DayMonthYear => (2, 1, 0),
        DateOrder::YearMonthDay => (0, 1, 2),
        DateOrder::MonthDayYear => (2, 0, 1),
    };
    let mut values = [None; 3];
    for (at, part) in parts.iter().enumerate() {
        // Only the part still being typed may be empty.
        if part.is_empty() {
            if at + 1 < parts.len() || at == 0 {
                return Typed::Wrong;
            }
            continue;
        }
        let year = at == year_at;
        let longest = if year { 4 } else { 2 };
        if part.len() > longest || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Typed::Wrong;
        }
        let Ok(number) = part.parse::<i32>() else {
            return Typed::Wrong;
        };
        let finished = part.len() == longest || at + 1 < parts.len();
        let most = if year {
            9999
        } else if at == month_at {
            12
        } else {
            31
        };
        // `0` may still become `05`.
        if number > most || (number == 0 && finished) {
            return Typed::Wrong;
        }
        let whole = if year { part.len() == 4 } else { number > 0 };
        if year && !whole && at + 1 < parts.len() {
            return Typed::Wrong;
        }
        values[at] = whole.then_some(number);
    }
    let (Some(year), Some(month), Some(day)) = (values[year_at], values[month_at], values[day_at])
    else {
        return Typed::Incomplete;
    };
    // Both fit in a byte: they were held to 12 and 31 above.
    match Date::new(year, month as u8, day as u8) {
        Some(date) => Typed::Date(date),
        None => Typed::Wrong,
    }
}

#[cfg(test)]
mod tests {
    use super::DateOrder::*;
    use super::*;

    fn d(year: i32, month: u8, day: u8) -> Typed {
        Typed::Date(Date::new(year, month, day).expect("a real day"))
    }

    #[test]
    fn each_order_reads_its_own_dates() {
        for (order, text) in [
            (DayMonthYear, "05.03.2026"),
            (DayMonthYear, "5/3/2026"),
            (DayMonthYear, " 5-3-2026 "),
            (YearMonthDay, "2026-03-05"),
            (YearMonthDay, "2026.3.5"),
            (MonthDayYear, "3/5/2026"),
            (MonthDayYear, "03 05 2026"),
        ] {
            assert_eq!(
                read(text, order, order.separator()),
                d(2026, 3, 5),
                "{text}"
            );
        }
    }

    #[test]
    fn every_beginning_of_a_date_is_incomplete_or_a_date() {
        for (order, text) in [
            (DayMonthYear, "29.02.2024"),
            (YearMonthDay, "2024-02-29"),
            (MonthDayYear, "02/29/2024"),
        ] {
            for end in 1..text.len() {
                let typed = read(&text[..end], order, order.separator());
                // In year-month-day the first digit of the day already is one.
                let allowed =
                    typed == Typed::Incomplete || (order == YearMonthDay && typed == d(2024, 2, 2));
                assert!(allowed, "{:?} {typed:?}", &text[..end]);
            }
            assert_eq!(read(text, order, order.separator()), d(2024, 2, 29));
        }
    }

    #[test]
    fn what_cannot_become_a_date_is_wrong() {
        for text in [
            "31.02.2026",
            "29.02.2025",
            "31.04.2026",
            "32",
            "00.",
            "1.13",
            "1.0.",
            "1..2",
            ".1",
            "1.2.20.",
            "1.2.20 6",
            "1.2.20261",
            "1.2.0000",
            "123",
            "a",
            "1.2.-2026",
        ] {
            assert_eq!(read(text, DayMonthYear, '.'), Typed::Wrong, "{text}");
        }
        for text in ["", "   "] {
            assert_eq!(read(text, DayMonthYear, '.'), Typed::Empty);
        }
        for text in ["0", "3", "31.0", "31.2.", "1.2.202"] {
            assert_eq!(read(text, DayMonthYear, '.'), Typed::Incomplete, "{text}");
        }
    }
}
