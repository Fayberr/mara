//! A time picker uses the same virtualized option list as a select.

use super::{Entry, Time};
use crate::field::TextHandle;
use crate::part::{Part, part};
use crate::select::{SelectOption, list, list_of, overlay_options};
use crate::theme::use_theme;
use mara_reactive::Signal;
use mara_types::{Key, SharedStr};
use mara_ui::{BoundsRef, Element, Interactive, Styled};
use std::rc::Rc;

/// A time in the picker. Selection and highlight are reactive.
#[derive(Clone, Debug)]
pub struct TimeOption {
    time: Time,
    option: SelectOption,
}

impl TimeOption {
    /// The time this option would choose.
    pub fn time(&self) -> Time {
        self.time
    }

    /// The formatted time.
    pub fn label(&self) -> SharedStr {
        self.option.label.clone()
    }

    /// Whether this is the current time of the field.
    pub fn selected(&self) -> bool {
        self.option.selected()
    }

    /// Whether this option has the pointer or keyboard highlight.
    pub fn highlighted(&self) -> bool {
        self.option.highlighted()
    }
}

pub(super) fn attach(
    root: Element,
    entry: Rc<Entry>,
    open: Signal<bool>,
    handle: TextHandle,
    popup: Option<Part<Element>>,
    option: Option<Part<TimeOption>>,
) -> Element {
    let rules = entry.rules;
    let first = rules.min.as_seconds();
    let count = ((rules.max.as_seconds() - first) / rules.step + 1) as usize;
    let time_at = move |index: usize| rules.min.turn(i64::from(rules.step) * index as i64);
    let value = entry.value;
    let anchor = BoundsRef::default();
    let root = root.bounds_into(&anchor);
    overlay_options().attach(root, open, move |cx| {
        let options = Rc::new(
            (0..count)
                .map(|i| SharedStr::from(rules.write(time_at(i))))
                .collect(),
        );
        let shown = cx.signal((0..count).collect());
        let chosen = Rc::new(move || {
            let time = value.get()?;
            let offset = time.as_seconds().checked_sub(first)?;
            (rules.allows(time) && offset % rules.step == 0)
                .then_some((offset / rules.step) as usize)
        });
        let Some(list) = list_of(options, shown, chosen) else {
            return mara_ui::column();
        };
        let nearest = value.get_untracked().map_or(0, |time| {
            let offset = u64::from(time.as_seconds().saturating_sub(first));
            let step = u64::from(rules.step);
            ((offset + step / 2) / step) as usize
        });
        list.start_at(nearest.min(count - 1));
        let parts = list::Parts {
            option: option.as_ref().map(|view| {
                let view = view.clone();
                part(move |option: SelectOption| {
                    view(TimeOption {
                        time: time_at(option.index),
                        option,
                    })
                })
            }),
            popup: popup.clone(),
            ..list::Parts::default()
        };
        let picking = entry.clone();
        let choose: Rc<dyn Fn(usize)> = Rc::new(move |i| {
            picking.take(Some(time_at(i)));
            open.set(false);
            handle.focus();
        });
        let keys = list.clone();
        let named = list.clone();
        list::panel(use_theme(), &list, choose.clone(), anchor.get(), &parts)
            .tabular_nums(true)
            .focusable(true)
            .aria_label("Times")
            .aria_value_rx(move || {
                let at = named.highlight.get();
                named.options.get(at).cloned().unwrap_or_default()
            })
            .on_key_down(move |e| {
                let Some(event) = e.key() else { return };
                let m = event.modifiers;
                if m.control || m.alt || m.super_key {
                    return;
                }
                match event.key {
                    Key::ArrowUp => keys.move_by(-1),
                    Key::ArrowDown => keys.move_by(1),
                    Key::PageUp => keys.move_by(1 - list::VISIBLE as isize),
                    Key::PageDown => keys.move_by(list::VISIBLE as isize - 1),
                    Key::Home => keys.highlight_at(0),
                    Key::End => keys.highlight_at(usize::MAX),
                    Key::Enter | Key::Space => {
                        if let Some(i) = keys.current() {
                            choose(i);
                        }
                    }
                    Key::Tab => {
                        open.set(false);
                        return;
                    }
                    _ => return,
                }
                e.prevent_default();
                e.stop_propagation();
            })
    })
}
