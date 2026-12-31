//! A month of days to choose one day or a range from.

use super::look;
use super::model::{Info, Limits, Model, Pick, RangeLength, Run};
use super::names::CalendarNames;
use super::value::{Date, DateRange, Weekday};
use crate::part::{Part, part};
use crate::theme::{Theme, use_theme};
use mara_reactive::{Memo, Scope, Signal, untrack};
use mara_types::{Key, SharedStr};
use mara_ui::{
    AccessDetail, Element, Event, FocusExt, FocusHandle, Interactive, IntoElement, Justify, Role,
    StyleParts, Styled, column, row,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// The side of the square each day has.
pub(super) const SLOT: f32 = 36.0;
/// Weeks a month can touch.
const WEEKS: usize = 6;

/// The state of one day, for its view. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct DayState {
    info: Memo<Info>,
    hovered: Signal<bool>,
    ring: Memo<bool>,
    pub(super) ranged: bool,
}

impl DayState {
    /// The day. Meaningless while [`blank`](Self::blank).
    pub fn date(&self) -> Date {
        self.info.get().date
    }

    /// Whether no day of the shown month is here. The view is hidden then.
    pub fn blank(&self) -> bool {
        self.info.get().blank
    }

    /// The chosen day, or the first or last day of the chosen range.
    pub fn selected(&self) -> bool {
        self.info.get().selected
    }

    /// The first day of a range longer than a day.
    pub fn range_start(&self) -> bool {
        self.info.get().starts
    }

    /// The last day of a range longer than a day.
    pub fn range_end(&self) -> bool {
        self.info.get().ends
    }

    /// Between the ends of a range.
    pub fn in_range(&self) -> bool {
        self.info.get().between
    }

    /// Whether this day is part of the range the user is still choosing.
    pub fn preview(&self) -> bool {
        self.info.get().preview
    }

    pub(super) fn day_allowed(&self) -> bool {
        self.info.get().day_allowed
    }

    pub(super) fn anchor(&self) -> bool {
        self.info.get().anchor
    }

    pub fn today(&self) -> bool {
        self.info.get().today
    }

    /// False for a blocked day or an end that falls outside the limits.
    pub fn available(&self) -> bool {
        self.info.get().available
    }

    /// Whether it has the keyboard, and should show it: a day that was clicked
    /// does not until a key is used.
    pub fn focused(&self) -> bool {
        self.ring.get()
    }

    pub fn hovered(&self) -> bool {
        self.hovered.get()
    }
}

/// The state of the button to the month before or after, for its view.
#[derive(Clone, Copy, Debug)]
pub struct NavState {
    forward: bool,
    enabled: Memo<bool>,
}

impl NavState {
    /// True for the button to the month after.
    pub fn forward(&self) -> bool {
        self.forward
    }

    /// False when there is no month to go to within the limits.
    pub fn enabled(&self) -> bool {
        self.enabled.get()
    }
}

/// The shown month, for the view of the title. Reactive.
#[derive(Clone, Debug)]
pub struct CalendarTitle {
    month: Memo<(i32, u8)>,
    names: Rc<CalendarNames>,
}

impl CalendarTitle {
    pub fn year(&self) -> i32 {
        self.month.get().0
    }

    /// 1 to 12.
    pub fn month(&self) -> u8 {
        self.month.get().1
    }

    /// The month's name.
    pub fn name(&self) -> SharedStr {
        self.names.months[usize::from(self.month() - 1) % 12].clone()
    }

    /// `December 2026`.
    pub fn text(&self) -> String {
        format!("{} {}", self.name(), self.year())
    }
}

type Label = Rc<dyn Fn(Date) -> String>;
type Header = Rc<dyn Fn(Element, Element, Element) -> Element>;

#[derive(Default)]
struct Looks {
    day: Option<Part<DayState>>,
    weekday: Option<Part<Weekday>>,
    title: Option<Part<CalendarTitle>>,
    nav: Option<Part<NavState>>,
    header: Option<Header>,
}

/// A calendar. Built by [`calendar`] or [`calendar_range`].
pub struct Calendar {
    root: Element,
    pick: Pick,
    today: Option<Date>,
    first: Weekday,
    limits: Limits,
    length: RangeLength,
    names: CalendarNames,
    shown: Option<Signal<Date>>,
    autofocus: bool,
    taken: Option<Rc<dyn Fn()>>,
    label: Option<Label>,
    on_day: Run<Date>,
    on_range: Run<DateRange>,
    looks: Looks,
}

impl std::fmt::Debug for Calendar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Calendar")
            .field("first_weekday", &self.first)
            .field("min", &self.limits.min)
            .field("max", &self.limits.max)
            .finish_non_exhaustive()
    }
}

fn new(pick: Pick) -> Calendar {
    Calendar {
        root: column().width(SLOT * 7.0).shrink(0.0).gap(4.0),
        pick,
        today: None,
        first: Weekday::Monday,
        limits: Limits {
            min: Date::MIN,
            max: Date::MAX,
            blocked: None,
        },
        length: RangeLength::default(),
        names: CalendarNames::default(),
        shown: None,
        autofocus: false,
        taken: None,
        label: None,
        on_day: RefCell::default(),
        on_range: RefCell::default(),
        looks: Looks::default(),
    }
}

/// A month showing `value`, where one day can be chosen.
///
/// A click or Enter chooses. The keys move as in the ARIA date grid: arrows by
/// day and week, Home and End to the ends of the week, Page Up and Down by
/// month and with Shift by year. Days that cannot be chosen can be walked over
/// but not taken.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::{Date, Weekday, calendar};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let day = cx.signal(Date::new(2026, 12, 24));
/// let view = calendar(day)
///     .first_weekday(Weekday::Sunday)
///     .blocked(|day| day.weekday() == Weekday::Sunday);
/// # });
/// ```
pub fn calendar(value: Signal<Option<Date>>) -> Calendar {
    new(Pick::One(value))
}

/// A month showing `value`, where a range of days can be chosen: the first
/// click or Enter takes one end, the second the other, in either order. The
/// value changes at the second; Escape gives the first up. A range may span
/// blocked days, but cannot begin or end on one.
pub fn date_range(value: Signal<Option<DateRange>>) -> Calendar {
    new(Pick::Range(value))
}

/// A range calendar, also available as [date_range].
pub fn calendar_range(value: Signal<Option<DateRange>>) -> Calendar {
    date_range(value)
}

impl Calendar {
    /// The day marked as today. Without it, the day in UTC by the system
    /// clock when the calendar is built, see [`Date::today_utc`].
    pub fn today(mut self, today: Date) -> Self {
        self.today = Some(today);
        self
    }

    /// The day weeks start on, Monday by default.
    pub fn first_weekday(mut self, day: Weekday) -> Self {
        self.first = day;
        self
    }

    /// The earliest day that can be chosen or shown.
    pub fn min(mut self, day: Date) -> Self {
        self.limits.min = day;
        self
    }

    /// The latest day that can be chosen or shown.
    pub fn max(mut self, day: Date) -> Self {
        self.limits.max = day;
        self
    }

    /// Days for which this returns true cannot be chosen. It may read signals.
    pub fn blocked(mut self, blocked: impl Fn(Date) -> bool + 'static) -> Self {
        self.limits.blocked = Some(Rc::new(blocked));
        self
    }

    /// The shortest range, counting both ends. Zero is treated as one day.
    pub fn min_days(mut self, days: u32) -> Self {
        self.length.min = days.max(1);
        self
    }

    /// The longest range, counting both ends. At least the minimum length. A click on a day
    /// further away begins a new range there.
    pub fn max_days(mut self, days: u32) -> Self {
        self.length.max = days.max(1);
        self
    }

    /// The words shown and said, English by default.
    pub fn names(mut self, names: CalendarNames) -> Self {
        self.names = names;
        self
    }

    /// Keeps the day the keyboard is on in `day`. The calendar shows its
    /// month, so setting it turns the pages.
    pub fn shown(mut self, day: Signal<Date>) -> Self {
        self.shown = Some(day);
        self
    }

    /// Gives that day the keyboard when the calendar appears.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// What a screen reader calls a day, instead of
    /// `Thursday, 31 December 2026`.
    pub fn day_label(mut self, label: impl Fn(Date) -> String + 'static) -> Self {
        self.label = Some(Rc::new(label));
        self
    }

    /// Runs when the user chose a day.
    pub fn on_change<R>(mut self, mut run: impl FnMut(Date) -> R + 'static) -> Self {
        *self.on_day.get_mut() = Some(Box::new(move |day| {
            run(day);
        }));
        self
    }

    /// Runs when the user chose a range.
    pub fn on_range<R>(mut self, mut run: impl FnMut(DateRange) -> R + 'static) -> Self {
        *self.on_range.get_mut() = Some(Box::new(move |range| {
            run(range);
        }));
        self
    }

    /// For a calendar in a field's popup, which has its limits already and
    /// closes when a day is taken.
    pub(super) fn popup(mut self, limits: Limits, taken: Rc<dyn Fn()>) -> Self {
        self.limits = limits;
        self.taken = Some(taken);
        self
    }

    /// Replaces what a day looks like. The view fills a square of 36 pixels in
    /// width; the calendar gives it its clicks, keys, focus and name.
    pub fn day_view<E: IntoElement>(mut self, view: impl Fn(DayState) -> E + 'static) -> Self {
        self.looks.day = Some(part(view));
        self
    }

    /// Replaces a column title.
    pub fn weekday_view<E: IntoElement>(mut self, view: impl Fn(Weekday) -> E + 'static) -> Self {
        self.looks.weekday = Some(part(view));
        self
    }

    /// Replaces the month and year above the grid.
    pub fn title_view<E: IntoElement>(
        mut self,
        view: impl Fn(CalendarTitle) -> E + 'static,
    ) -> Self {
        self.looks.title = Some(part(view));
        self
    }

    /// Replaces the line above the grid. The view gets the button to the month
    /// before, the title and the button to the month after, and places them.
    pub fn header_view<E: IntoElement>(
        mut self,
        view: impl Fn(Element, Element, Element) -> E + 'static,
    ) -> Self {
        self.looks.header = Some(Rc::new(move |previous, title, next| {
            view(previous, title, next).into_element()
        }));
        self
    }

    /// Replaces both buttons that turn the month.
    pub fn nav_view<E: IntoElement>(mut self, view: impl Fn(NavState) -> E + 'static) -> Self {
        self.looks.nav = Some(part(view));
        self
    }
}

impl Styled for Calendar {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

/// What the cells share.
struct Grid {
    model: Model,
    names: Rc<CalendarNames>,
    handles: Vec<FocusHandle>,
    label: Option<Label>,
}

impl Grid {
    fn name(&self, info: Info) -> String {
        let day = info.date;
        let mut name = match &self.label {
            Some(label) => label(day),
            None => format!(
                "{}, {} {} {}",
                self.names.weekdays[day.weekday().index()],
                day.day(),
                self.names.months[usize::from(day.month() - 1)],
                day.year()
            ),
        };
        for (holds, word) in [
            (info.today, &self.names.today),
            (!info.available, &self.names.unavailable),
        ] {
            if holds {
                name.push_str(", ");
                name.push_str(word);
            }
        }
        name
    }

    fn key(&self, e: &mut Event) {
        let Some(event) = e.key() else {
            return;
        };
        let m = event.modifiers;
        if m.control || m.alt || m.super_key {
            return;
        }
        let model = &self.model;
        let pages = if m.shift { 12 } else { 1 };
        let day = match crate::style::reading_key(&event.key, e.is_rtl()) {
            Key::ArrowLeft => model.step(-1, 0),
            Key::ArrowRight => model.step(1, 0),
            Key::ArrowUp => model.step(-7, 0),
            Key::ArrowDown => model.step(7, 0),
            Key::Home => model.week_edge(false),
            Key::End => model.week_edge(true),
            Key::PageUp => model.step(0, -pages),
            Key::PageDown => model.step(0, pages),
            Key::Escape if model.pending.get_untracked().is_some() => {
                model.pending.set(None);
                e.prevent_default();
                e.stop_propagation();
                return;
            }
            _ => return,
        };
        e.prevent_default();
        e.stop_propagation();
        let day = model.go(day);
        // The range being chosen follows the keyboard as it does the pointer.
        model.preview_to(day);
        e.focus(self.handles[model.cell(day)]);
    }
}

fn cell(
    grid: &Rc<Grid>,
    theme: Signal<Theme>,
    index: usize,
    view: &Option<Part<DayState>>,
    autofocus: bool,
) -> Element {
    let cx = Scope::current().expect("calendar requires an active scope");
    let shared = grid.clone();
    let info = cx.memo(move || shared.model.info(index));
    let focused = cx.signal(false);
    // Set by the pointer, so that a click leaves no ring behind.
    let pointed = cx.signal(false);
    let state = DayState {
        info,
        hovered: cx.signal(false),
        ring: cx.memo(move || focused.get() && !pointed.get()),
        ranged: matches!(grid.model.pick, Pick::Range(_)),
    };
    let hovered = state.hovered;
    let element = match view {
        Some(view) => view(state),
        None => look::day(theme, state),
    };
    let (clicked, named) = (grid.clone(), grid.clone());
    let element = element
        .role(Role::Cell)
        .focusable(true)
        .focus_handle(grid.handles[index])
        .tab_stop_rx(move || info.get().cursor)
        .visible_rx(move || !info.get().blank)
        .aria_label_rx(move || SharedStr::from(named.name(info.get())))
        .aria_selected_rx(move || {
            let info = info.get();
            (info.selected && (!info.preview || info.available || info.anchor)) || info.between
        })
        .aria_detail({
            let mut detail = AccessDetail::default();
            detail.column_index = Some(index % 7);
            Arc::new(detail)
        })
        .on_focus(move || focused.set(true))
        .on_blur(move || {
            focused.set(false);
            pointed.set(false);
        })
        .on_key_down(move |_| pointed.set(false))
        .on_pointer_down(move |_| pointed.set(true))
        .on_pointer_enter(move |_| {
            hovered.set(true);
        })
        .on_pointer_leave(move |_| hovered.set(false))
        .on_click(move || {
            let info = info.get_untracked();
            if !info.blank {
                clicked.model.choose(info.date);
            }
        });
    let element = if state.ranged {
        let over = grid.clone();
        let preview = move || {
            let info = info.get_untracked();
            if !info.blank {
                over.model.preview_to(info.date);
            }
        };
        let entering = preview.clone();
        element
            .on_pointer_enter(move |_| entering())
            .on_pointer_move(move |_| preview())
    } else {
        element
    };
    let element = if autofocus {
        element.autofocus()
    } else {
        element
    };
    column()
        .width(SLOT)
        .height(SLOT)
        .justify(Justify::Center)
        .child(element)
}

impl IntoElement for Calendar {
    fn into_element(self) -> Element {
        let Calendar {
            root,
            pick,
            today,
            first,
            mut limits,
            length,
            names,
            shown,
            autofocus,
            taken,
            label,
            on_day,
            on_range,
            looks,
        } = self;
        let cx = Scope::current().expect("calendar requires an active scope");
        let theme = use_theme();
        limits.max = limits.max.max(limits.min);
        let today = today.unwrap_or_else(Date::today_utc);
        // The ends of the chosen days, one day being both.
        let chosen = cx.memo(move || match pick {
            Pick::One(value) => value.get().map(|day| (day, day)),
            Pick::Range(value) => value.get().map(|r| (r.start(), r.end())),
        });
        let start = chosen.get_untracked().map_or(today, |(start, _)| start);
        let cursor = shown.unwrap_or_else(|| cx.signal(limits.clamp(start)));
        let names = Rc::new(names);
        let grid = Rc::new(Grid {
            model: Model {
                pick,
                cursor,
                pending: cx.signal(None),
                hovered: cx.signal(None),
                limits,
                length,
                today,
                first,
                on_day,
                on_range,
                taken,
            },
            names: names.clone(),
            handles: (0..WEEKS * 7).map(|_| cx.focus_handle()).collect(),
            label,
        });
        // A value set from outside is shown; a day kept from outside stays
        // within the limits.
        let follow = grid.clone();
        let seen = Cell::new(chosen.get_untracked());
        cx.effect(move || {
            let now = chosen.get();
            if now == seen.replace(now) {
                return;
            }
            untrack(|| {
                follow.model.pending.set(None);
                if let Some((start, end)) = now
                    && !(start..=end).contains(&follow.model.cursor.get())
                {
                    follow.model.go(start);
                }
            });
        });
        let kept = grid.clone();
        cx.effect(move || {
            let day = cursor.get();
            untrack(|| kept.model.go(day));
        });

        let month = cx.memo(move || {
            let day = cursor.get();
            (day.year(), day.month())
        });
        let title = CalendarTitle {
            month,
            names: names.clone(),
        };
        let heading = title.clone();
        let title_element = match &looks.title {
            Some(view) => view(title.clone()),
            None => {
                let shown = title.clone();
                look::title(theme, move || shown.text())
            }
        };
        let nav = |forward: bool| {
            let limit = grid.clone();
            let enabled = cx.memo(move || {
                let month = Model::month_of(limit.model.cursor.get());
                if forward {
                    let next = month.checked_add_months(1);
                    next.is_some_and(|d| d <= limit.model.limits.max)
                } else {
                    month > limit.model.limits.min
                }
            });
            let state = NavState { forward, enabled };
            let element = match &looks.nav {
                Some(view) => view(state),
                None => look::nav(theme, state),
            };
            let turned = grid.clone();
            let name = if forward {
                grid.names.next_month.clone()
            } else {
                grid.names.previous_month.clone()
            };
            element
                .role(Role::Button)
                .aria_label(name)
                .focusable(true)
                .disabled_rx(move || !enabled.get())
                .on_click(move || {
                    let step = if forward { 1 } else { -1 };
                    let day = turned.model.step(0, step);
                    let day = turned.model.go(day);
                    turned.model.preview_to(day);
                })
        };
        let heading_line = row()
            .grow(1.0)
            .justify(Justify::Center)
            .role(Role::Status)
            .child(title_element);
        let header = match &looks.header {
            Some(view) => view(nav(false), heading_line, nav(true)),
            None => row()
                .height(32.0)
                .align(mara_ui::Align::Center)
                .padding_x(4.0)
                .child(nav(false))
                .child(heading_line)
                .child(nav(true)),
        };

        let weekdays = row().role(Role::Row).children((0..7).map(|column_index| {
            let day = first.plus(column_index);
            let element = match &looks.weekday {
                Some(view) => view(day),
                None => look::weekday(theme, names.weekdays_short[day.index()].clone()),
            };
            let mut detail = AccessDetail::default();
            detail.column_index = Some(column_index);
            column().width(SLOT).child(
                element
                    .role(Role::ColumnHeader)
                    .aria_label(names.weekdays[day.index()].clone())
                    .aria_detail(Arc::new(detail)),
            )
        }));
        // The day that takes the keyboard when the calendar appears.
        let first_focus = autofocus.then(|| grid.model.cell(untrack(|| cursor.get())));
        let weeks: Vec<Element> = (0..WEEKS)
            .map(|week| {
                let mut detail = AccessDetail::default();
                detail.row_index = Some(week + 1);
                let row = row().role(Role::Row).aria_detail(Arc::new(detail));
                row.children((0..7).map(|d| {
                    let index = week * 7 + d;
                    cell(&grid, theme, index, &looks.day, first_focus == Some(index))
                }))
            })
            .collect();
        let keys = grid.clone();
        let mut detail = AccessDetail::default();
        detail.row_count = Some(WEEKS + 1);
        detail.column_count = Some(7);
        let days = column()
            .role(Role::Table)
            .aria_label_rx(move || SharedStr::from(heading.text()))
            .aria_detail(Arc::new(detail))
            .child(weekdays)
            .children(weeks)
            .on_key_down(move |e| keys.key(e));
        root.child(header).child(days)
    }
}
