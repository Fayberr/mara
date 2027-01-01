//! The hex field and the number fields of a picker.

use super::model::{byte, hex as write_hex, read_hex};
use super::{ColorFieldState, ColorNames, Looks, Picker, Pipette};
use crate::button::{ButtonVariant, icon_button};
use crate::field::{edit_on, framed};
use crate::icons;
use crate::number::{Steppers, number_field};
use crate::theme::Theme;
use mara_reactive::{Scope, Signal, untrack};
use mara_types::{Color, Key, SharedStr};
use mara_ui::{Element, Interactive, IntoElement, Styled, column, row, text};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The field for the hex form. Like a number field it takes an entry when it
/// is finished, and gives the old color back for one that is none.
pub(super) fn hex(
    picker: &Rc<Picker>,
    theme: Signal<Theme>,
    names: &ColorNames,
    looks: &Looks,
) -> Element {
    let cx = Scope::current().expect("color_picker requires an active scope");
    let value = picker.value;
    let alpha = picker.alpha;
    let shown = move || write_hex(value.get(), alpha);
    let text = cx.signal(untrack(shown));
    let written = cx.memo(shown);
    cx.effect(move || {
        let now = written.get();
        untrack(|| {
            if text.with(|t| *t != now) {
                text.set(now);
            }
        });
    });
    let invalid = cx.memo(move || {
        text.with(|t| {
            let digits = t.trim().trim_start_matches('#');
            digits.len() > 8 || !digits.bytes().all(|b| b.is_ascii_hexdigit())
        })
    });
    let taking = picker.clone();
    let commit = Rc::new(move || {
        let now = value.get_untracked();
        let old = write_hex(now, taking.alpha);
        // Text nobody touched changes nothing, so a finer color is not rounded.
        if text.with_untracked(|t| *t == old) {
            return;
        }
        let typed = text.with_untracked(|t| read_hex(t, now.a, taking.alpha));
        if let Some(color) = typed {
            taking.set_color(color);
        }
        text.set(write_hex(value.get_untracked(), taking.alpha));
    });
    let bad: Box<dyn Fn() -> bool> = Box::new(move || invalid.get());
    let root = match &looks.field {
        Some(view) => {
            let focused = cx.signal(false);
            let wrong = cx.signal(false);
            cx.effect(move || {
                wrong.set(invalid.get());
            });
            view(ColorFieldState {
                label: names.hex.clone(),
                focused,
                invalid: wrong,
            })
            .on_focus(move || focused.set(true))
            .on_blur(move || focused.set(false))
        }
        None => {
            let root = column()
                .justify(mara_ui::Justify::Center)
                .min_width(0.0)
                .padding_x(9.0)
                .height_rx(move || theme.with(|t| t.control.md));
            framed(root, theme, Rc::new(RefCell::new(Some(bad))))
        }
    };
    let submit = commit.clone();
    let (root, input, _) = edit_on(root, text, move || submit());
    let restore = picker.clone();
    root.aria_label(names.hex.clone())
        .aria_value_rx(move || SharedStr::from(text.get()))
        .on_blur(move || commit())
        .on_key_down(move |e| {
            if e.key().is_some_and(|k| k.key == Key::Escape) {
                let old = write_hex(value.get_untracked(), restore.alpha);
                if text.with_untracked(|t| *t != old) {
                    text.set(old);
                    e.prevent_default();
                    e.stop_propagation();
                }
            }
        })
        .child(input)
}

/// The button that takes a color from the screen, or wherever the app looks for one.
pub(super) fn pipette(picker: &Rc<Picker>, pipette: Pipette) -> Element {
    let cx = Scope::current().expect("color_picker requires an active scope");
    let Pipette { name, pick } = pipette;
    let busy = Rc::new(Cell::new(false));
    let picker = picker.clone();
    let hint = name.clone();
    icon_button(icons::PIPETTE, name)
        .variant(ButtonVariant::Secondary)
        // It keeps the keyboard focus meanwhile, so it is not disabled.
        .on_click(move || {
            if busy.replace(true) {
                return;
            }
            let (picked, picker, busy) = (pick(), picker.clone(), busy.clone());
            cx.spawn(async move {
                let color = picked.await;
                busy.set(false);
                if let Some(color) = color {
                    picker.set_color(color.with_alpha(picker.value.get_untracked().a));
                }
            });
        })
        .into_element()
        .tooltip(crate::tooltip(hint))
}

/// Red, green and blue from 0 to 255, and alpha in percent.
pub(super) fn channels(picker: &Rc<Picker>, names: &ColorNames, looks: &Looks) -> Element {
    let cx = Scope::current().expect("color_picker requires an active scope");
    type Read = fn(Color) -> f64;
    type Write = fn(Color, f32) -> Color;
    let channels: [(&str, SharedStr, f64, Read, Write); 4] = [
        (
            "R",
            names.red.clone(),
            255.0,
            |c| f64::from(byte(c.r)),
            |c, n| Color { r: n / 255.0, ..c },
        ),
        (
            "G",
            names.green.clone(),
            255.0,
            |c| f64::from(byte(c.g)),
            |c, n| Color { g: n / 255.0, ..c },
        ),
        (
            "B",
            names.blue.clone(),
            255.0,
            |c| f64::from(byte(c.b)),
            |c, n| Color { b: n / 255.0, ..c },
        ),
        (
            "A",
            names.alpha.clone(),
            100.0,
            |c| f64::from((c.a.clamp(0.0, 1.0) * 100.0).round()),
            |c, n| c.with_alpha(n / 100.0),
        ),
    ];
    let count = if picker.alpha { 4 } else { 3 };
    let value = picker.value;
    let fields = channels
        .into_iter()
        .take(count)
        .map(|(letter, name, most, read, write)| {
            let number = cx.signal(untrack(|| read(value.get())));
            let seen = cx.memo(move || read(value.get()).to_bits());
            cx.effect(move || {
                let now = f64::from_bits(seen.get());
                untrack(|| {
                    if number.get() != now {
                        number.set(now);
                    }
                });
            });
            let taking = picker.clone();
            let mut field = number_field(number);
            if let Some(view) = &looks.field {
                let label = name.clone();
                field = field.frame_view(|state| {
                    view(ColorFieldState {
                        label,
                        focused: state.focused_signal(),
                        invalid: state.invalid_signal(),
                    })
                });
            }
            let field = field
                .range(0.0, most)
                .precision(0)
                .steppers(Steppers::Hidden)
                .prefix(text(letter))
                .on_change(move |n| {
                    let now = taking.value.get_untracked();
                    taking.set_color(write(now, n as f32));
                })
                .aria_label(name)
                .min_width(0.0)
                .into_element();
            column().grow(1.0).basis(0.0).min_width(0.0).child(field)
        });
    row().gap(6.0).children(fields.collect::<Vec<_>>())
}
