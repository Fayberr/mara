//! The behaviour of the area, the sliders and the swatches.

use super::model::{Hsv, hex};
use super::{ColorNames, Looks, Picker, PickerPart, SwatchState, ThumbState, TrackState, look};
use crate::theme::Theme;
use mara_reactive::{Scope, Signal};
use mara_types::{Color, Key, PointerButton, SharedStr};
use mara_ui::{
    AccessDetail, Element, Event, FocusExt, Interactive, Role, Styled, TouchAction, column, pct,
    row,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// The side of the box a thumb is centered in.
const THUMB: f32 = 16.0;

pub(super) struct Parts<'a> {
    pub picker: &'a Rc<Picker>,
    pub theme: Signal<Theme>,
    pub names: &'a ColorNames,
    pub looks: &'a Looks,
}

/// Where a track's thumb is, as fractions of its width and height.
fn place(picker: &Picker, part: PickerPart) -> (f32, f32) {
    let hsv = picker.hsv.get();
    match part {
        PickerPart::Area => (hsv.s, 1.0 - hsv.v),
        PickerPart::Hue => (hsv.h / 360.0, 0.5),
        PickerPart::Alpha => (picker.value.get().a.clamp(0.0, 1.0), 0.5),
    }
}

/// Moves a track's thumb to fractions of its width and height.
fn move_to(picker: &Picker, part: PickerPart, x: f32, y: f32) {
    let hsv = picker.hsv.get_untracked();
    match part {
        PickerPart::Area => picker.set_hsv(Hsv {
            s: x,
            v: 1.0 - y,
            ..hsv
        }),
        PickerPart::Hue => picker.set_hsv(Hsv {
            h: x * 360.0,
            ..hsv
        }),
        PickerPart::Alpha => picker.set_alpha(x),
    }
}

/// Whole steps, so that the keys land on round numbers.
fn stepped(value: f32, step: f32, steps: f32, most: f32) -> f32 {
    ((value / step).round() * step + steps * step).clamp(0.0, most)
}

fn key(picker: &Picker, part: PickerPart, e: &mut Event) {
    let Some(event) = e.key() else {
        return;
    };
    let m = event.modifiers;
    if m.control || m.alt || m.super_key {
        return;
    }
    let one = if m.shift { 10.0 } else { 1.0 };
    // Steps to the right and up, and whether to an end.
    let (dx, dy) =
        match crate::style::reading_key(&event.key, e.is_rtl() && part != PickerPart::Area) {
            Key::ArrowRight => (one, 0.0),
            Key::ArrowLeft => (-one, 0.0),
            Key::ArrowUp => (0.0, one),
            Key::ArrowDown => (0.0, -one),
            Key::PageUp => (0.0, 10.0),
            Key::PageDown => (0.0, -10.0),
            Key::Home => (-1000.0, 0.0),
            Key::End => (1000.0, 0.0),
            _ => return,
        };
    e.prevent_default();
    e.stop_propagation();
    let hsv = picker.hsv.get_untracked();
    match part {
        PickerPart::Area => picker.set_hsv(Hsv {
            s: if dx == 0.0 {
                hsv.s
            } else {
                stepped(hsv.s, 0.01, dx, 1.0)
            },
            v: if dy == 0.0 {
                hsv.v
            } else {
                stepped(hsv.v, 0.01, dy, 1.0)
            },
            ..hsv
        }),
        // A slider takes Up as Right.
        PickerPart::Hue => picker.set_hsv(Hsv {
            h: stepped(hsv.h, 1.0, dx + dy, 360.0),
            ..hsv
        }),
        PickerPart::Alpha => {
            let alpha = picker.value.get_untracked().a;
            picker.set_alpha(stepped(alpha, 0.01, dx + dy, 1.0));
        }
    }
}

fn percent(fraction: f32) -> i32 {
    (fraction * 100.0).round() as i32
}

impl Parts<'_> {
    pub fn track(&self, part: PickerPart) -> Element {
        let cx = Scope::current().expect("color_picker requires an active scope");
        let picker = self.picker;
        let value = picker.value;
        let hsv = picker.hsv;
        let under = cx.memo(move || match part {
            PickerPart::Area => hsv.get().pure(),
            PickerPart::Hue | PickerPart::Alpha => value.get().with_alpha(1.0),
        });
        let thumb_color = cx.memo(move || match part {
            PickerPart::Hue => hsv.get().pure(),
            _ => value.get().with_alpha(1.0),
        });
        let focused = cx.signal(false);
        // Set by the pointer, so that a drag leaves no ring behind.
        let pointed = cx.signal(false);
        let state = TrackState { part, color: under };
        let element = match &self.looks.track {
            Some(view) => view(state),
            None => look::track(self.theme, state),
        };
        let thumb = ThumbState {
            part,
            color: thumb_color,
            ring: cx.memo(move || focused.get() && !pointed.get()),
        };
        let thumb = match &self.looks.thumb {
            Some(view) => view(thumb),
            None => look::thumb(self.theme, thumb),
        };
        let (across, down) = (picker.clone(), picker.clone());
        // A point at the value, with the thumb's middle on it.
        let x = move || pct(place(&across, part).0 * 100.0);
        let anchor = column().absolute().size(0.0);
        let anchor = if part == PickerPart::Area {
            anchor.left_rx(x)
        } else {
            anchor.start_rx(x)
        };
        let anchor = anchor
            .top_rx(move || pct(place(&down, part).1 * 100.0))
            .pointer_events(false)
            .child(
                column()
                    .absolute()
                    .left(-THUMB / 2.0)
                    .top(-THUMB / 2.0)
                    .size(THUMB)
                    .center()
                    .child(thumb),
            );
        let focus = cx.focus_handle();
        let dragging = Rc::new(Cell::new(false));
        let at = {
            let picker = picker.clone();
            move |e: &Event| {
                let size = e.size();
                if size.width > 0.0 && size.height > 0.0 {
                    let p = e.local_position();
                    let x = (p.x / size.width).clamp(0.0, 1.0);
                    let x = if e.is_rtl() && part != PickerPart::Area {
                        1.0 - x
                    } else {
                        x
                    };
                    let y = (p.y / size.height).clamp(0.0, 1.0);
                    move_to(&picker, part, x, y);
                }
            }
        };
        let (pressed, moved, released, cancelled) = (
            dragging.clone(),
            dragging.clone(),
            dragging.clone(),
            dragging,
        );
        let (press_at, move_at) = (at.clone(), at);
        let keys = picker.clone();
        let name = match part {
            PickerPart::Area => self.names.area.clone(),
            PickerPart::Hue => self.names.hue.clone(),
            PickerPart::Alpha => self.names.alpha.clone(),
        };
        let (spoken, ranged) = (picker.clone(), picker.clone());
        let words = (self.names.saturation.clone(), self.names.brightness.clone());
        element
            .role(Role::Slider)
            .aria_label(name)
            .aria_value_rx(move || {
                SharedStr::from(match part {
                    PickerPart::Area => {
                        let hsv = spoken.hsv.get();
                        let (s, v) = (percent(hsv.s), percent(hsv.v));
                        format!("{} {s}%, {} {v}%", words.0, words.1)
                    }
                    PickerPart::Hue => format!("{}", spoken.hsv.get().h.round()),
                    PickerPart::Alpha => format!("{}%", percent(spoken.value.get().a)),
                })
            })
            .aria_detail_rx(move || {
                let mut detail = AccessDetail::default();
                let now = match part {
                    PickerPart::Area => None,
                    PickerPart::Hue => Some((360.0, ranged.hsv.get().h.round())),
                    PickerPart::Alpha => Some((100.0, percent(ranged.value.get().a) as f32)),
                };
                if let Some((max, now)) = now {
                    detail.min = Some(0.0);
                    detail.max = Some(max);
                    detail.now = Some(f64::from(now));
                }
                Arc::new(detail)
            })
            .focusable(true)
            .focus_handle(focus)
            .cursor(mara_types::CursorIcon::Crosshair)
            // Sideways and up and down both move the thumb.
            .touch_action(TouchAction::None)
            .on_focus(move || focused.set(true))
            .on_blur(move || {
                focused.set(false);
                pointed.set(false);
            })
            .on_key_down(move |e| {
                pointed.set(false);
                key(&keys, part, e);
            })
            .on_pointer_down(move |e| {
                if e.button() != Some(PointerButton::Primary) {
                    return;
                }
                e.prevent_default();
                e.stop_propagation();
                e.capture_pointer();
                pointed.set(true);
                e.focus(focus);
                pressed.set(true);
                press_at(e);
            })
            .on_pointer_move(move |e| {
                if moved.get() {
                    move_at(e);
                }
            })
            .on_pointer_up(move |_| released.set(false))
            .on_pointer_cancel(move |_| cancelled.set(false))
            .child(anchor)
    }
}

/// The app's colors, one Tab stop between them.
pub(super) fn swatches(
    picker: &Rc<Picker>,
    theme: Signal<Theme>,
    names: &ColorNames,
    looks: &Looks,
    colors: Vec<Color>,
) -> Element {
    let cx = Scope::current().expect("color_picker requires an active scope");
    let count = colors.len();
    let handles: Rc<Vec<_>> = Rc::new((0..count).map(|_| cx.focus_handle()).collect());
    // The one Tab stops at: the chosen one until the arrows go elsewhere.
    let value = picker.value;
    let start = colors
        .iter()
        .position(|&c| c == value.get_untracked())
        .unwrap_or(0);
    let stop = cx.signal(start);
    let elements: Vec<Element> = colors
        .into_iter()
        .enumerate()
        .map(|(index, color)| {
            let focused = cx.signal(false);
            let selected = cx.memo(move || value.get() == color);
            let state = SwatchState {
                color,
                selected,
                focused,
            };
            let element = match &looks.swatch {
                Some(view) => view(state),
                None => look::swatch(theme, state),
            };
            let (chosen, handles) = (picker.clone(), handles.clone());
            element
                .role(Role::Radio)
                .aria_label(hex(color, true))
                .aria_selected_rx(move || selected.get())
                .focusable(true)
                .focus_handle(handles[index])
                .tab_stop_rx(move || stop.get() == index)
                .on_focus(move || {
                    focused.set(true);
                    stop.set(index);
                })
                .on_blur(move || focused.set(false))
                .on_click(move || chosen.set_color(color))
                .on_key_down(move |e| {
                    let Some(key) = e.key().map(|k| k.key.clone()) else {
                        return;
                    };
                    let to = match crate::style::reading_key(&key, e.is_rtl()) {
                        Key::ArrowRight | Key::ArrowDown => (index + 1) % count,
                        Key::ArrowLeft | Key::ArrowUp => (index + count - 1) % count,
                        Key::Home => 0,
                        Key::End => count - 1,
                        _ => return,
                    };
                    e.prevent_default();
                    e.stop_propagation();
                    e.focus(handles[to]);
                })
        })
        .collect();
    row()
        .wrap(true)
        .gap(8.0)
        .role(Role::RadioGroup)
        .aria_label(names.swatches.clone())
        .children(elements)
}
