//! A field for editing a time of day, with a list of times behind its button.

mod popup;
mod value;

pub use popup::TimeOption;
pub use value::{Time, TimeFormat};

use crate::field::{TextHandle, TextHandleExt, TextInput, text_input};
use crate::icons;
use crate::part::{Part, part};
use crate::style::picker_button;
use crate::theme::use_theme;
use mara_reactive::{Scope, Signal, signal, untrack};
use mara_types::{Color, Key, SharedStr};
use mara_ui::{
    AccessDetail, Align, Element, Interactive, IntoElement, Role, Shadows, StyleParts, Styled, row,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use value::Rules;

type Changed = RefCell<Option<Box<dyn FnMut(Option<Time>)>>>;

/// Reactive state for the box and button views of a time field.
#[derive(Clone, Copy, Debug)]
pub struct TimeFieldState {
    focused: Signal<bool>,
    invalid: Signal<bool>,
    open: Signal<bool>,
}

impl TimeFieldState {
    /// Whether the text has keyboard focus.
    pub fn focused(&self) -> bool {
        self.focused.get()
    }

    /// Whether typed text is outside the limits or cannot be read as a time.
    pub fn invalid(&self) -> bool {
        self.invalid.get()
    }

    /// Whether the picker is showing.
    pub fn open(&self) -> bool {
        self.open.get()
    }
}

/// A time field. Built by [time_field].
pub struct TimeField {
    value: Signal<Option<Time>>,
    text: Signal<String>,
    input: TextInput,
    frame: Option<Element>,
    rules: Rules,
    state: TimeFieldState,
    button_view: Option<Part<TimeFieldState>>,
    popup_view: Option<Part<Element>>,
    option_view: Option<Part<TimeOption>>,
    changed: Changed,
}

impl std::fmt::Debug for TimeField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimeField")
            .field("format", &self.rules.format)
            .finish_non_exhaustive()
    }
}

/// Edits a wall-clock time. Enter or leaving the text commits it, Escape
/// restores the last value, and Alt+Down opens the picker. An empty field
/// clears the value.
pub fn time_field(value: Signal<Option<Time>>) -> TimeField {
    let text = signal(String::new());
    TimeField {
        value,
        text,
        input: text_input(text)
            .min_width(140.0)
            .padding_right(3.0)
            .gap(6.0)
            .tabular_nums(true),
        frame: None,
        rules: Rules {
            min: Time::MIN,
            max: Time::MAX,
            step: 30 * 60,
            seconds: false,
            format: TimeFormat::default(),
        },
        state: TimeFieldState {
            focused: signal(false),
            invalid: signal(false),
            open: signal(false),
        },
        button_view: None,
        popup_view: None,
        option_view: None,
        changed: Changed::default(),
    }
}

impl TimeField {
    /// Chooses the hour format, 24-hour by default.
    pub fn format(mut self, format: TimeFormat) -> Self {
        self.rules.format = format;
        self
    }

    /// Shows and accepts seconds. A subminute picker step or limit
    /// also enables seconds so every option can be distinguished.
    pub fn seconds(mut self, shown: bool) -> Self {
        self.rules.seconds = shown;
        self
    }

    /// Earliest time the user can choose.
    pub fn min(mut self, time: Time) -> Self {
        self.rules.min = time;
        self
    }

    /// Latest time the user can choose.
    pub fn max(mut self, time: Time) -> Self {
        self.rules.max = time;
        self
    }

    /// The inclusive limits.
    pub fn range(self, min: Time, max: Time) -> Self {
        self.min(min).max(max)
    }

    /// Seconds between picker options, counted from the earliest time.
    /// The default is 30 minutes. Zero leaves the step as it was.
    pub fn step(mut self, seconds: u32) -> Self {
        if seconds > 0 {
            self.rules.step = seconds;
        }
        self
    }

    /// Replaces the box with a container for the editor and button.
    pub fn frame_view<E: IntoElement>(mut self, view: impl FnOnce(TimeFieldState) -> E) -> Self {
        self.frame = Some(view(self.state).into_element());
        self
    }

    /// Replaces the button that opens the picker.
    pub fn button_view<E: IntoElement>(
        mut self,
        view: impl Fn(TimeFieldState) -> E + 'static,
    ) -> Self {
        self.button_view = Some(part(view));
        self
    }

    /// Replaces the panel around the list of times.
    pub fn popup_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.popup_view = Some(part(view));
        self
    }

    /// Replaces the contents of each option. The picker supplies the click,
    /// accessible name and selection state.
    pub fn option_view<E: IntoElement>(mut self, view: impl Fn(TimeOption) -> E + 'static) -> Self {
        self.option_view = Some(part(view));
        self
    }

    /// Runs after the user changes the time.
    pub fn on_change<R>(self, mut run: impl FnMut(Option<Time>) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |time| {
            run(time);
        }));
        self
    }
}

impl Styled for TimeField {
    fn style_parts(&mut self) -> &mut StyleParts {
        match &mut self.frame {
            Some(frame) => frame.style_parts(),
            None => self.input.style_parts(),
        }
    }
}

impl Interactive for TimeField {
    fn element_mut(&mut self) -> &mut Element {
        match &mut self.frame {
            Some(frame) => frame,
            None => self.input.element_mut(),
        }
    }
}

struct Entry {
    rules: Rules,
    value: Signal<Option<Time>>,
    text: Signal<String>,
    changed: Changed,
}

impl Entry {
    fn written(&self, time: Option<Time>) -> String {
        time.map_or_else(String::new, |time| self.rules.write(time))
    }

    fn show(&self, time: Option<Time>) {
        let written = self.written(time);
        if self.text.with_untracked(|text| *text != written) {
            self.text.set(written);
        }
    }

    fn edited(&self) -> bool {
        let written = self.written(self.value.get_untracked());
        self.text.with_untracked(|text| *text != written)
    }

    fn take(&self, time: Option<Time>) {
        let changed = self.value.get_untracked() != time;
        if changed {
            self.value.set(time);
        }
        self.show(time);
        if changed && let Some(run) = self.changed.borrow_mut().as_mut() {
            run(time);
        }
    }

    fn commit(&self) {
        if !self.edited() {
            return;
        }
        let text = self.text.get_untracked();
        if text.trim().is_empty() {
            self.take(None);
        } else if let Some(time) = self
            .rules
            .read(&text)
            .filter(|time| self.rules.allows(*time))
        {
            self.take(Some(time));
        }
    }

    fn turn(&self, handle: TextHandle, steps: i64) {
        let rules = self.rules;
        let text = self.text.get_untracked();
        let selection = untrack(|| handle.selection());
        let part = rules.part(&text, selection.start);
        let value = self.value.get_untracked();
        let current = if self.edited() {
            rules.read(&text).or(value)
        } else {
            value
        };
        let next = current.map_or(rules.min, |time| time.turn(steps * part.unit()));
        self.take(Some(next.clamp(rules.min, rules.max)));
        handle.set_selection(part.span(rules.seconds));
    }
}

impl IntoElement for TimeField {
    fn into_element(self) -> Element {
        let TimeField {
            value,
            text,
            input,
            frame,
            mut rules,
            state,
            button_view,
            popup_view,
            option_view,
            changed,
        } = self;
        let cx = Scope::current().expect("time_field requires an active scope");
        let theme = use_theme();
        let handle = cx.text_handle();
        rules.max = rules.max.max(rules.min);
        rules.seconds |= rules.step % 60 != 0
            || rules.min.second() != 0
            || (rules.max != Time::MAX && rules.max.second() != 0);
        let entry = Rc::new(Entry {
            rules,
            value,
            text,
            changed,
        });
        entry.show(value.get_untracked());
        let shown = entry.clone();
        let seen = Cell::new(value.get_untracked());
        cx.effect(move || {
            let time = value.get();
            if seen.replace(time) != time {
                untrack(|| shown.show(time));
            }
        });
        let checked = entry.clone();
        let invalid = state.invalid;
        cx.effect(move || {
            let written = checked.written(value.get());
            invalid.set(text.with(|s| {
                *s != written
                    && !s.trim().is_empty()
                    && !rules.read(s).is_some_and(|time| rules.allows(time))
            }));
        });

        let open = state.open;
        let button = match button_view {
            Some(view) => view(state),
            None => picker_button(theme, icons::CLOCK),
        };
        let opening = entry.clone();
        let button = button
            .role(Role::Button)
            .focusable(false)
            .aria_label("Open time picker")
            .on_pointer_down(|e| {
                e.prevent_default();
                e.stop_propagation();
            })
            .on_click(move || {
                handle.focus();
                opening.commit();
                open.update(|show| *show = !*show);
            });

        let submit = entry.clone();
        let leaving = entry.clone();
        let keys = entry.clone();
        let wheel = entry.clone();
        let focused = state.focused;
        let travel = Rc::new(Cell::new(0.0));
        let reset = travel.clone();
        let input = input
            .handle(handle)
            .invalid(invalid)
            .placeholder(rules.placeholder())
            .suffix(button)
            .on_submit(move |_| submit.commit())
            .on_focus(move || focused.set(true))
            .on_blur(move || {
                focused.set(false);
                reset.set(0.0);
                leaving.commit();
            })
            .on_key_down_capture(move |e| {
                if open.get_untracked() {
                    return;
                }
                let Some(event) = e.key() else { return };
                let m = event.modifiers;
                if m.control || m.super_key {
                    return;
                }
                match event.key {
                    Key::ArrowDown if m.alt => {
                        keys.commit();
                        open.set(true);
                    }
                    Key::ArrowUp if !m.alt => keys.turn(handle, 1),
                    Key::ArrowDown if !m.alt => keys.turn(handle, -1),
                    Key::Escape if keys.edited() => keys.show(value.get_untracked()),
                    _ => return,
                }
                e.prevent_default();
                e.stop_propagation();
            });
        let input = input
            .into_element()
            .role(Role::SpinButton)
            .aria_value_rx(move || SharedStr::from(text.get()))
            .aria_detail_rx(move || {
                let mut detail = AccessDetail::default();
                detail.min = Some(f64::from(rules.min.as_seconds()));
                detail.max = Some(f64::from(rules.max.as_seconds()));
                detail.now = value.get().map(|time| f64::from(time.as_seconds()));
                detail.expanded = Some(open.get());
                Arc::new(detail)
            })
            .on_wheel(move |e| {
                if !focused.get_untracked() {
                    return;
                }
                let distance = travel.get() + e.delta().y;
                let steps = (distance / 48.0).trunc();
                travel.set(distance - steps * 48.0);
                if steps != 0.0 {
                    wheel.turn(handle, (steps % 86_400.0) as i64);
                }
                e.prevent_default();
            });
        let root = match frame {
            Some(frame) => {
                let editor = input
                    .grow(1.0)
                    .min_width(0.0)
                    .padding(0.0)
                    .border_width(0.0)
                    .bg(Color::TRANSPARENT)
                    .focus(|s| s.shadow(Shadows::default()));
                frame.child(row().align(Align::Center).grow(1.0).child(editor))
            }
            None => input,
        };
        popup::attach(root, entry, state.open, handle, popup_view, option_view)
    }
}
