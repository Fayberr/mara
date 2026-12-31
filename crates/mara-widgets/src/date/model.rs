//! What a calendar knows: the day the keyboard is on, what is chosen and
//! which days can be.

use super::value::{Date, DateRange, Weekday};
use mara_reactive::{Signal, untrack};
use std::cell::RefCell;
use std::rc::Rc;

/// What the calendar chooses into.
#[derive(Clone, Copy)]
pub(super) enum Pick {
    One(Signal<Option<Date>>),
    Range(Signal<Option<DateRange>>),
}

pub(super) type Blocked = Option<Rc<dyn Fn(Date) -> bool>>;
pub(super) type Run<V> = RefCell<Option<Box<dyn FnMut(V)>>>;

#[derive(Clone)]
pub(super) struct Limits {
    pub min: Date,
    pub max: Date,
    pub blocked: Blocked,
}

impl Limits {
    pub fn allows(&self, day: Date) -> bool {
        (self.min..=self.max).contains(&day) && !self.blocked.as_ref().is_some_and(|f| f(day))
    }

    pub fn clamp(&self, day: Date) -> Date {
        day.max(self.min).min(self.max)
    }
}

/// Inclusive length limits, applied when taking the second end.
#[derive(Clone, Copy)]
pub(super) struct RangeLength {
    pub min: u32,
    pub max: u32,
}

impl Default for RangeLength {
    fn default() -> Self {
        Self {
            min: 1,
            max: u32::MAX,
        }
    }
}

impl RangeLength {
    fn allows(self, range: DateRange) -> bool {
        (self.min..=self.max.max(self.min)).contains(&range.days())
    }
}

/// One cell of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Info {
    pub date: Date,
    /// No day of the shown month falls here.
    pub blank: bool,
    /// The chosen day, or an end of the chosen range.
    pub selected: bool,
    /// The first and last day of a range that is more than one day long.
    pub starts: bool,
    pub ends: bool,
    /// Strictly inside a range.
    pub between: bool,
    pub preview: bool,
    pub anchor: bool,
    pub today: bool,
    pub available: bool,
    pub day_allowed: bool,
    /// The day the keyboard is on.
    pub cursor: bool,
}

pub(super) struct Model {
    pub pick: Pick,
    /// The day the keyboard is on; its month is the one shown.
    pub cursor: Signal<Date>,
    /// The first end of a range that is being chosen.
    pub pending: Signal<Option<Date>>,
    pub hovered: Signal<Option<Date>>,
    pub limits: Limits,
    pub length: RangeLength,
    pub today: Date,
    pub first: Weekday,
    pub on_day: Run<Date>,
    pub on_range: Run<DateRange>,
    /// Runs when a day or range was taken, changed or not.
    pub taken: Option<Rc<dyn Fn()>>,
}

impl Model {
    /// The first day of the month of `day`.
    pub fn month_of(day: Date) -> Date {
        Date::new(day.year(), day.month(), 1).unwrap_or(day)
    }

    /// Which cell the first of the shown month is in.
    pub fn offset(&self, month: Date) -> i64 {
        ((month.weekday().index() + 7 - self.first.index()) % 7) as i64
    }

    /// The cell of `day` in the grid of its month.
    pub fn cell(&self, day: Date) -> usize {
        let month = Self::month_of(day);
        (self.offset(month) + month.days_until(day)) as usize
    }

    fn range(&self, first: Option<Date>) -> Option<DateRange> {
        let Pick::Range(value) = self.pick else {
            return None;
        };
        match first {
            // Toward the pointer, so the range can be seen before it is chosen.
            Some(first) => Some(DateRange::new(first, self.hovered.get().unwrap_or(first))),
            None => value.get(),
        }
    }

    /// What cell `index` shows now. Reactive.
    pub fn info(&self, index: usize) -> Info {
        let month = Self::month_of(self.cursor.get());
        let date = month
            .checked_add_days(index as i64 - self.offset(month))
            .filter(|d| d.month() == month.month() && d.year() == month.year());
        let Some(date) = date else {
            return Info {
                date: month,
                blank: true,
                selected: false,
                starts: false,
                ends: false,
                between: false,
                preview: false,
                anchor: false,
                today: false,
                available: false,
                day_allowed: false,
                cursor: false,
            };
        };
        let (mut selected, mut starts, mut ends, mut between) = (false, false, false, false);
        let first = self.pending.get();
        let day_allowed = self.limits.allows(date);
        let mut available = day_allowed;
        match self.pick {
            Pick::One(value) => selected = value.get() == Some(date),
            Pick::Range(_) => {
                if let Some(range) = self.range(first) {
                    let long = range.start() != range.end();
                    selected = date == range.start() || date == range.end();
                    starts = long && date == range.start();
                    ends = long && date == range.end();
                    between = !selected && range.contains(date);
                }
                if let Some(first) = first {
                    available &= self.length.allows(DateRange::new(first, date));
                }
            }
        }
        Info {
            date,
            blank: false,
            selected,
            starts,
            ends,
            between,
            preview: first.is_some() && (selected || between),
            anchor: first == Some(date),
            today: date == self.today,
            available,
            day_allowed,
            cursor: date == self.cursor.get(),
        }
    }

    /// Takes a click or Enter on `day`.
    pub fn choose(&self, day: Date) {
        self.go(day);
        if !self.limits.allows(day) {
            return;
        }
        match self.pick {
            Pick::One(value) => {
                if value.get_untracked() != Some(day) {
                    value.set(Some(day));
                    if let Some(run) = self.on_day.borrow_mut().as_mut() {
                        run(day);
                    }
                }
                self.done();
            }
            Pick::Range(value) => {
                let Some(first) = self.pending.get_untracked() else {
                    self.hovered.set(Some(day));
                    self.pending.set(Some(day));
                    return;
                };
                let range = DateRange::new(first, day);
                if !self.length.allows(range) {
                    // Too far away for this range, so a new one begins there. Without
                    // it a wrong first day could only be given up with Escape.
                    if range.days() > self.length.max {
                        self.hovered.set(Some(day));
                        self.pending.set(Some(day));
                    }
                    return;
                }
                self.pending.set(None);
                if value.get_untracked() != Some(range) {
                    value.set(Some(range));
                    if let Some(run) = self.on_range.borrow_mut().as_mut() {
                        run(range);
                    }
                }
                self.done();
            }
        }
    }

    /// Follows the latest pointer or keyboard move while choosing a range.
    pub fn preview_to(&self, day: Date) {
        if self.pending.get_untracked().is_some() && self.hovered.get_untracked() != Some(day) {
            self.hovered.set(Some(day));
        }
    }

    fn done(&self) {
        if let Some(taken) = &self.taken {
            taken();
        }
    }

    /// Puts the keyboard on `day`, or the nearest day within the limits.
    pub fn go(&self, day: Date) -> Date {
        let day = self.limits.clamp(day);
        if untrack(|| self.cursor.get()) != day {
            self.cursor.set(day);
        }
        day
    }

    /// The day `days` and `months` from the cursor, stopping at the ends.
    pub fn step(&self, days: i64, months: i64) -> Date {
        let from = self.cursor.get_untracked();
        let to = from
            .checked_add_months(months)
            .and_then(|d| d.checked_add_days(days));
        to.unwrap_or(if days + months < 0 {
            Date::MIN
        } else {
            Date::MAX
        })
    }

    /// The first or last day of the cursor's week.
    pub fn week_edge(&self, last: bool) -> Date {
        let from = self.cursor.get_untracked();
        let into = ((from.weekday().index() + 7 - self.first.index()) % 7) as i64;
        let days = if last { 6 - into } else { -into };
        from.checked_add_days(days)
            .unwrap_or(if last { Date::MAX } else { Date::MIN })
    }
}
