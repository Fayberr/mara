//! Civil time and the text the field reads and writes.

use std::fmt;
use std::ops::Range;

const DAY: u32 = 24 * 60 * 60;

/// A time of day to whole seconds.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(u32);

impl Time {
    /// Midnight.
    pub const MIN: Self = Self(0);
    /// The last second of the day.
    pub const MAX: Self = Self(DAY - 1);

    /// Makes a time from a 24-hour hour, minute and second, checking each part.
    pub const fn new(hour: u8, minute: u8, second: u8) -> Option<Self> {
        if hour < 24 && minute < 60 && second < 60 {
            Some(Self(
                hour as u32 * 3600 + minute as u32 * 60 + second as u32,
            ))
        } else {
            None
        }
    }

    /// Converts a count of seconds since midnight into a time within the same day.
    pub const fn from_seconds(seconds: u32) -> Option<Self> {
        if seconds < DAY {
            Some(Self(seconds))
        } else {
            None
        }
    }

    /// Whole seconds since midnight.
    pub const fn as_seconds(self) -> u32 {
        self.0
    }

    /// The hour, from 0 to 23.
    pub const fn hour(self) -> u8 {
        (self.0 / 3600) as u8
    }

    /// The minute within the hour.
    pub const fn minute(self) -> u8 {
        (self.0 / 60 % 60) as u8
    }

    /// The second within the minute.
    pub const fn second(self) -> u8 {
        (self.0 % 60) as u8
    }

    pub(super) fn turn(self, seconds: i64) -> Self {
        Self((i64::from(self.0) + seconds).rem_euclid(i64::from(DAY)) as u32)
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}:{:02}:{:02}",
            self.hour(),
            self.minute(),
            self.second()
        )
    }
}

impl fmt::Debug for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// How a time field writes its hour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeFormat {
    /// Hours 00 through 23.
    #[default]
    Hour24,
    /// Hours 01 through 12, followed by AM or PM.
    Hour12,
}

#[derive(Clone, Copy)]
pub(super) struct Rules {
    pub min: Time,
    pub max: Time,
    pub step: u32,
    pub seconds: bool,
    pub format: TimeFormat,
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    Hour,
    Minute,
    Second,
    Period,
}

impl Part {
    pub fn unit(self) -> i64 {
        match self {
            Self::Hour => 3600,
            Self::Minute => 60,
            Self::Second => 1,
            Self::Period => 12 * 3600,
        }
    }

    pub fn span(self, seconds: bool) -> Range<usize> {
        match self {
            Self::Hour => 0..2,
            Self::Minute => 3..5,
            Self::Second => 6..8,
            Self::Period if seconds => 9..11,
            Self::Period => 6..8,
        }
    }
}

impl Rules {
    pub fn write(self, time: Time) -> String {
        let hour = time.hour();
        let shown = match self.format {
            TimeFormat::Hour24 => hour,
            TimeFormat::Hour12 => (hour + 11) % 12 + 1,
        };
        let mut text = format!("{shown:02}:{:02}", time.minute());
        if self.seconds {
            text.push_str(&format!(":{:02}", time.second()));
        }
        if self.format == TimeFormat::Hour12 {
            text.push_str(if hour < 12 { " AM" } else { " PM" });
        }
        text
    }

    pub fn allows(self, time: Time) -> bool {
        (self.min..=self.max).contains(&time)
    }

    pub fn placeholder(self) -> &'static str {
        match (self.seconds, self.format) {
            (false, TimeFormat::Hour24) => "hh:mm",
            (true, TimeFormat::Hour24) => "hh:mm:ss",
            (false, TimeFormat::Hour12) => "hh:mm AM",
            (true, TimeFormat::Hour12) => "hh:mm:ss AM",
        }
    }

    pub fn part(self, text: &str, caret: usize) -> Part {
        let (digits, period) = split(text);
        if period.is_some() && caret > digits.len() {
            return if self.format == TimeFormat::Hour12 {
                Part::Period
            } else {
                Part::Hour
            };
        }
        let digits_before = digits
            .bytes()
            .take(caret)
            .filter(u8::is_ascii_digit)
            .count();
        let digits_total = digits.bytes().filter(u8::is_ascii_digit).count();
        let part = if digits.contains([':', '.']) {
            digits
                .bytes()
                .take(caret)
                .filter(|b| matches!(b, b':' | b'.'))
                .count()
        } else {
            let hour_digits = digits_total.saturating_sub(if digits_total > 4 { 4 } else { 2 });
            if digits_total < 3 || digits_before <= hour_digits {
                0
            } else if digits_before <= hour_digits + 2 {
                1
            } else {
                2
            }
        };
        match part {
            0 => Part::Hour,
            1 => Part::Minute,
            _ if self.seconds => Part::Second,
            _ => Part::Minute,
        }
    }

    pub fn read(self, text: &str) -> Option<Time> {
        let (digits, period) = split(text.trim_start());
        let mut hour;
        let mut minute = 0;
        let mut second = 0;
        if digits.contains([':', '.']) {
            let mut pieces = digits.split([':', '.']);
            hour = number(pieces.next()?)?;
            minute = number(pieces.next()?)?;
            if let Some(piece) = pieces.next() {
                if !self.seconds || pieces.next().is_some() {
                    return None;
                }
                second = number(piece)?;
            }
        } else {
            if !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            hour = match digits.len() {
                1..=2 => number(digits)?,
                len @ 3..=4 => {
                    minute = number(&digits[len - 2..])?;
                    number(&digits[..len - 2])?
                }
                len @ 5..=6 if self.seconds => {
                    minute = number(&digits[len - 4..len - 2])?;
                    second = number(&digits[len - 2..])?;
                    number(&digits[..len - 4])?
                }
                _ => return None,
            };
        }
        if let Some(pm) = period {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + if pm { 12 } else { 0 };
        }
        Time::new(hour, minute, second)
    }
}

fn number(text: &str) -> Option<u8> {
    let text = text.trim();
    (text.len() <= 2 && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

fn split(text: &str) -> (&str, Option<bool>) {
    let text = text.trim_end();
    for (ending, pm) in [("am", false), ("pm", true)] {
        let at = text.len().saturating_sub(ending.len());
        if text
            .get(at..)
            .is_some_and(|s| s.eq_ignore_ascii_case(ending))
        {
            return (text[..at].trim_end(), Some(pm));
        }
    }
    (text, None)
}
