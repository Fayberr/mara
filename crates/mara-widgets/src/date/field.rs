//! A field for typing a date, with a calendar behind a button.

use super::calendar::{Calendar, calendar};
use super::model::Limits;
use super::names::CalendarNames;
use super::parse::{DateOrder, Typed, read};
use super::value::{Date, Weekday};
use crate::field::{edit_on, framed};
use crate::icons;
use crate::part::{Part, part};
use crate::popover::popover;
use crate::style::{STATE_PROPS, glyph, motion, token};
use crate::theme::use_theme;
use mara_reactive::{Scope, Signal, signal, untrack};
use mara_types::{CursorIcon, Key, SharedStr};
use mara_ui::{
    Align, Element, Interactive, IntoElement, Placement, StyleParts, Styled, column, row, text,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type Changed = Rc<RefCell<Option<Box<dyn FnMut(Option<Date>)>>>>;
type Adjust = Rc<dyn Fn(Calendar) -> Calendar>;

/// The state of a date field, for the views of its box and button. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct DateFieldState {
    focused: Signal<bool>,
    invalid: Signal<bool>,
    open: Signal<bool>,
}

impl DateFieldState {
    pub fn focused(&self) -> bool {
        self.focused.get()
    }

    /// Whether what is typed is not a date that can be chosen.
    pub fn invalid(&self) -> bool {
        self.invalid.get()
    }

    /// Whether the calendar is showing.
    pub fn open(&self) -> bool {
        self.open.get()
    }
}

/// A date field. Built by [`date_field`].
pub struct DateField {
    root: Element,
    value: Signal<Option<Date>>,
    order: DateOrder,
    separator: Option<char>,
    limits: Limits,
    today: Option<Date>,
    first: Weekday,
    names: CalendarNames,
    changed: Changed,
    state: DateFieldState,
    custom_frame: bool,
    button_view: Option<Part<DateFieldState>>,
    popup_view: Option<Part<Element>>,
    calendar_view: Option<Adjust>,
}

impl std::fmt::Debug for DateField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DateField")
            .field("order", &self.order)
            .finish_non_exhaustive()
    }
}

/// A field showing and editing `value`, with a button that opens a
/// [`calendar`](crate::calendar). Alt+Down opens it too.
///
/// The value changes only when an entry is finished, by Enter or by leaving
/// the field, and only for a whole date that exists and can be chosen; an empty
/// field is no date. Anything else stays as typed and is marked: at once when
/// no way of typing on could make it a date, and on leaving when it is only
/// unfinished. Escape takes back what was typed.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::{Date, DateOrder, date_field};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let born = cx.signal(Date::new(1987, 6, 5));
/// let view = date_field(born).order(DateOrder::YearMonthDay);
/// # });
/// ```
pub fn date_field(value: Signal<Option<Date>>) -> DateField {
    DateField {
        root: row()
            .align(Align::Center)
            .gap(6.0)
            .padding_x(3.0)
            .min_width(140.0),
        value,
        order: DateOrder::default(),
        separator: None,
        limits: Limits {
            min: Date::MIN,
            max: Date::MAX,
            blocked: None,
        },
        today: None,
        first: Weekday::Monday,
        names: CalendarNames::default(),
        changed: Changed::default(),
        state: DateFieldState {
            focused: signal(false),
            invalid: signal(false),
            open: signal(false),
        },
        custom_frame: false,
        button_view: None,
        popup_view: None,
        calendar_view: None,
    }
}

impl DateField {
    /// Day month year by default.
    pub fn order(mut self, order: DateOrder) -> Self {
        self.order = order;
        self
    }

    /// The character written between the parts: by default a point, a hyphen
    /// or a slash, after the order. Digits are not taken.
    pub fn separator(mut self, separator: char) -> Self {
        if !separator.is_alphanumeric() {
            self.separator = Some(separator);
        }
        self
    }

    /// The earliest day that can be entered.
    pub fn min(mut self, day: Date) -> Self {
        self.limits.min = day;
        self
    }

    /// The latest day that can be entered.
    pub fn max(mut self, day: Date) -> Self {
        self.limits.max = day;
        self
    }

    /// Days for which this returns true cannot be entered.
    pub fn blocked(mut self, blocked: impl Fn(Date) -> bool + 'static) -> Self {
        self.limits.blocked = Some(Rc::new(blocked));
        self
    }

    /// The calendar's today, see [`Calendar::today`](crate::Calendar::today).
    pub fn today(mut self, today: Date) -> Self {
        self.today = Some(today);
        self
    }

    /// The day the calendar's weeks start on.
    pub fn first_weekday(mut self, day: Weekday) -> Self {
        self.first = day;
        self
    }

    /// The words of the button and the calendar.
    pub fn names(mut self, names: CalendarNames) -> Self {
        self.names = names;
        self
    }

    /// Replaces the box. The field gives your element the focus, the keys and
    /// the text, and puts text and button into it, so it has to be a
    /// container, usually a row. Set styles for it after this call.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{Align, Color, Styled, row};
    /// use mara_widgets::date_field;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let day = cx.signal(None);
    /// let field = date_field(day).frame_view(|field| {
    ///     row().align(Align::Center).height(32.0).border_bottom_rx(move || {
    ///         let color = if field.invalid() { 0xc92a2a } else { 0x888888 };
    ///         (1.0, Color::hex(color))
    ///     })
    /// });
    /// # });
    /// ```
    pub fn frame_view<E: IntoElement>(mut self, view: impl FnOnce(DateFieldState) -> E) -> Self {
        self.root = view(self.state).into_element();
        self.custom_frame = true;
        self
    }

    /// Replaces the button that opens the calendar. The field gives it its
    /// click and name and keeps the focus in the text.
    pub fn button_view<E: IntoElement>(
        mut self,
        view: impl Fn(DateFieldState) -> E + 'static,
    ) -> Self {
        self.button_view = Some(part(view));
        self
    }

    /// Replaces the panel around the calendar, as
    /// [`Popover::popup_view`](crate::Popover::popup_view) does.
    pub fn popup_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.popup_view = Some(part(view));
        self
    }

    /// Changes the calendar in the popup, above all to give it parts of your
    /// own with [`Calendar::day_view`] and its like.
    pub fn calendar_view(mut self, view: impl Fn(Calendar) -> Calendar + 'static) -> Self {
        self.calendar_view = Some(Rc::new(view));
        self
    }

    /// Runs when the user changed the value.
    pub fn on_change<R>(self, mut run: impl FnMut(Option<Date>) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |day| {
            run(day);
        }));
        self
    }
}

impl Styled for DateField {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for DateField {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

/// What the handlers of one field share.
struct Entry {
    value: Signal<Option<Date>>,
    text: Signal<String>,
    order: DateOrder,
    separator: char,
    limits: Limits,
    changed: Changed,
}

impl Entry {
    fn write(&self, date: Option<Date>) -> String {
        date.map_or_else(String::new, |d| self.order.write(d, self.separator))
    }

    fn read(&self, text: &str) -> Typed {
        match read(text, self.order, self.separator) {
            Typed::Date(date) if !self.limits.allows(date) => Typed::Wrong,
            typed => typed,
        }
    }

    fn edited(&self) -> bool {
        let shown = self.write(self.value.get_untracked());
        self.text.with_untracked(|text| *text != shown)
    }

    fn show(&self, date: Option<Date>) {
        let shown = self.write(date);
        if self.text.with_untracked(|text| *text != shown) {
            self.text.set(shown);
        }
    }

    fn notify(&self, date: Option<Date>) {
        if let Some(run) = self.changed.borrow_mut().as_mut() {
            run(date);
        }
    }

    /// Finishes an entry. Text nobody touched changes nothing.
    fn commit(&self) {
        if !self.edited() {
            return;
        }
        let next = match self.text.with_untracked(|text| self.read(text)) {
            Typed::Date(date) => Some(date),
            Typed::Empty => None,
            Typed::Incomplete | Typed::Wrong => return,
        };
        let changed = next != self.value.get_untracked();
        if changed {
            self.value.set(next);
        }
        self.show(next);
        if changed {
            self.notify(next);
        }
    }
}

impl IntoElement for DateField {
    fn into_element(self) -> Element {
        let DateField {
            root,
            value,
            order,
            separator,
            mut limits,
            today,
            first,
            names,
            changed,
            state,
            custom_frame,
            button_view,
            popup_view,
            calendar_view,
        } = self;
        let cx = Scope::current().expect("date_field requires an active scope");
        let theme = use_theme();
        limits.max = limits.max.max(limits.min);
        let separator = separator.unwrap_or_else(|| order.separator());
        let entry = Rc::new(Entry {
            value,
            text: cx.signal(String::new()),
            order,
            separator,
            limits: limits.clone(),
            changed,
        });
        entry.show(value.get_untracked());
        // A value set by the app replaces the text. A set of the same value
        // must not, or it would undo typing.
        let chosen = cx.memo(move || value.get());
        let shown = entry.clone();
        let seen = Cell::new(value.get_untracked());
        cx.effect(move || {
            let now = chosen.get();
            if seen.replace(now) != now {
                untrack(|| shown.show(now));
            }
        });
        let focused = state.focused;
        let checked = entry.clone();
        let invalid = cx.memo(move || {
            let typed = checked.text.with(|text| checked.read(text));
            let left = !focused.get();
            // Also follows the value, which decides whether the text was typed.
            let shown = checked.write(value.get());
            match typed {
                Typed::Wrong => checked.text.with(|text| *text != shown),
                Typed::Incomplete => left,
                Typed::Empty | Typed::Date(_) => false,
            }
        });

        // Only parts of the app's own read it.
        if custom_frame || button_view.is_some() {
            let shown_invalid = state.invalid;
            cx.effect(move || {
                shown_invalid.set(invalid.get());
            });
        }
        let root = if custom_frame {
            root
        } else {
            let bad: Box<dyn Fn() -> bool> = Box::new(move || invalid.get());
            let root = root.height_rx(token(theme, |t| t.control.md));
            framed(root, theme, Rc::new(RefCell::new(Some(bad))))
        };
        let submitting = entry.clone();
        let (root, input, focus) = edit_on(root, entry.text, move || submitting.commit());

        let open = state.open;
        let (leaving, keys) = (entry.clone(), entry.clone());
        let spoken = entry.clone();
        let root = root
            .aria_value_rx(move || SharedStr::from(spoken.text.get()))
            .on_focus(move || focused.set(true))
            .on_blur(move || {
                focused.set(false);
                leaving.commit();
            })
            .on_key_down(move |e| {
                let Some(event) = e.key() else {
                    return;
                };
                let m = event.modifiers;
                if event.key == Key::ArrowDown && m.alt && !m.control && !m.super_key {
                    keys.commit();
                    open.set(true);
                } else if event.key == Key::Escape && keys.edited() {
                    // With nothing to take back it goes on, to close a dialog.
                    keys.show(keys.value.get_untracked());
                } else {
                    return;
                }
                e.prevent_default();
                e.stop_propagation();
            });

        // The calendar gives the keyboard back to the text when it is done.
        let taken: Rc<dyn Fn()> = Rc::new(move || {
            open.set(false);
            if let Some(handle) = focus {
                mara_ui::focus(handle);
            }
        });
        let picking = entry.clone();
        let shared_names = names.clone();
        let mut panel = popover(open, move |_| {
            let picked = picking.clone();
            // Choosing the day that is chosen clears unfinished typing, too.
            let chosen = picking.clone();
            let close = taken.clone();
            let done: Rc<dyn Fn()> = Rc::new(move || {
                chosen.show(chosen.value.get_untracked());
                close();
            });
            let mut view = calendar(value)
                .first_weekday(first)
                .names(shared_names.clone())
                .autofocus()
                .popup(picking.limits.clone(), done)
                .on_change(move |day| picked.notify(Some(day)));
            if let Some(today) = today {
                view = view.today(today);
            }
            match &calendar_view {
                Some(adjust) => adjust(view),
                None => view,
            }
        })
        .placement(Placement::BottomEnd)
        .label(names.open.clone());
        if let Some(view) = popup_view {
            panel = panel.popup_view(move |content| view(content));
        }

        let input = column()
            .grow(1.0)
            .min_width(0.0)
            .margin_left(6.0)
            .child(
                text(order.placeholder(separator))
                    .absolute()
                    .text_wrap(false)
                    .color_rx(token(theme, |t| t.colors.text_muted))
                    .pointer_events(false)
                    .visible_rx(move || entry.text.with(String::is_empty)),
            )
            .child(input);
        let button = match &button_view {
            Some(view) => view(state),
            None => column()
                .size_rx(token(theme, |t| t.control.md - 8.0))
                .shrink(0.0)
                .center()
                .cursor(CursorIcon::Pointer)
                .radius_rx(token(theme, |t| t.radius.sm + 1.0))
                .color_rx(token(theme, |t| t.colors.text_secondary))
                .transition(motion(theme, STATE_PROPS))
                .hover(move |s| s.bg_rx(token(theme, |t| t.colors.hover)))
                .active(move |s| s.bg_rx(token(theme, |t| t.colors.active)))
                .child(glyph(icons::CALENDAR, 14.0)),
        };
        let button = button
            .role(mara_ui::Role::Button)
            // Like a number field's buttons; Alt+Down is the key for it.
            .focusable(false)
            .aria_label(names.open.clone())
            // The focus stays in the text, and no text gets selected.
            // Taken at the press, so that the calendar returns it here and
            // is not robbed of it by the click that opens it.
            .on_pointer_down(move |e| {
                e.prevent_default();
                e.stop_propagation();
                if let Some(handle) = focus {
                    e.focus(handle);
                }
            })
            .on_click(move || open.update(|o| *o = !*o));
        root.child(input).child(button).child(panel)
    }
}
