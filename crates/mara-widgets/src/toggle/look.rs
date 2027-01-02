//! The themed look of the box of a checkbox, the circle of a radio button and
//! the track and thumb of a switch.

use crate::icons;
use crate::style::{STATE_PROPS, focus_ring, glyph, motion, symbol, token};
use crate::theme::{Theme, contrast};
use mara_reactive::Signal;
use mara_types::Color;
use mara_ui::{Ease, Element, Interactive, Prop, Shadow, Styled, Transition, column, stack};
use std::rc::Rc;

/// A check or dash that fades and grows in. It stays mounted, so a box that
/// starts checked does not animate when the view appears.
fn mark(theme: Signal<Theme>, icon: &str, shown: impl Fn() -> bool + 'static) -> Element {
    let shown = Rc::new(shown);
    let also = shown.clone();
    glyph(icon, 14.0)
        .transition(motion(theme, [Prop::Opacity, Prop::Transform]))
        .opacity_rx(move || if shown() { 1.0 } else { 0.0 })
        .scale_rx(move || if also() { 1.0 } else { 0.6 })
}

pub(super) fn check_box(
    theme: Signal<Theme>,
    checked: Signal<bool>,
    mixed: Rc<dyn Fn() -> bool>,
) -> Element {
    let (m1, m2, m4, m5, m6) = (
        mixed.clone(),
        mixed.clone(),
        mixed.clone(),
        mixed.clone(),
        mixed,
    );
    let on = move || m1() || checked.get();
    let on2 = move || m2() || checked.get();
    let on3 = move || m5() || checked.get();
    let square = stack()
        .size_rx(symbol(theme, 16.0))
        .shrink(0.0)
        .center()
        .radius_rx(token(theme, |t| t.symbol(t.radius.sm + 1.0)))
        .border_width(1.0)
        .bg_rx(move || {
            let on = on();
            theme.with(|t| {
                if on {
                    t.colors.accent
                } else {
                    t.colors.surface
                }
            })
        })
        .border_color_rx(move || {
            let on = on2();
            theme.with(|t| {
                if on {
                    t.colors.accent
                } else {
                    t.colors.border_control
                }
            })
        })
        .shadow_rx(move || {
            let on = on3();
            theme.with(|t| {
                let color = if on {
                    Color::TRANSPARENT
                } else {
                    t.colors.shadow
                };
                Shadow::new(0.0, 1.0, 1.0, color)
            })
        })
        .color_rx(token(theme, |t| t.colors.on_accent))
        .transition(motion(theme, STATE_PROPS))
        .hover(move |s| s.border_color_rx(token(theme, |t| t.colors.accent)))
        .child(mark(theme, icons::CHECK, move || !m4() && checked.get()))
        .child(mark(theme, icons::MINUS, move || m6()));
    focus_ring(square, theme)
}

pub(super) fn circle(theme: Signal<Theme>, selected: Signal<usize>, index: usize) -> Element {
    let is_on = move || selected.get() == index;
    let ring = symbol(theme, 5.0);
    let circle = column()
        .size_rx(symbol(theme, 16.0))
        .shrink(0.0)
        .rounded_full()
        .transition(motion(theme, STATE_PROPS))
        // A thick accent border leaves the white dot in the middle.
        .border_width_rx(move || if is_on() { ring() } else { 1.0 })
        .bg_rx(move || {
            let on = is_on();
            theme.with(|t| {
                if on {
                    t.colors.on_accent
                } else {
                    t.colors.surface
                }
            })
        })
        .border_color_rx(move || {
            let on = is_on();
            theme.with(|t| {
                if on {
                    t.colors.accent
                } else {
                    t.colors.border_control
                }
            })
        })
        .shadow_rx(move || {
            let on = is_on();
            theme.with(|t| {
                let color = if on {
                    Color::TRANSPARENT
                } else {
                    t.colors.shadow
                };
                Shadow::new(0.0, 1.0, 1.0, color)
            })
        });
    focus_ring(circle, theme)
}

/// The thumb of a switch, and the room around it. It travels its own width.
const THUMB: f32 = 14.0;
const GAP: f32 = 2.0;

pub(super) fn thumb(theme: Signal<Theme>, on: Signal<bool>) -> Element {
    let (gap, size) = (symbol(theme, GAP), symbol(theme, THUMB));
    column()
        .absolute()
        .top_rx(gap)
        .size_rx(size)
        .rounded_full()
        .start_rx(move || if on.get() { gap() + size() } else { gap() })
        .transition(Transition::new(
            [Prop::Inset],
            theme.with_untracked(|t| t.motion.normal),
            Ease::OUT,
        ))
        .bg_rx(move || {
            let on = on.get();
            theme.with(|t| {
                let c = &t.colors;
                // A knob in the color of a very pale track would be gone.
                if on && contrast(c.knob, c.accent) < 2.0 {
                    c.on_accent
                } else {
                    c.knob
                }
            })
        })
        .shadow(Shadow::new(0.0, 1.0, 2.5, Color::rgba8(0, 0, 0, 70)))
}

pub(super) fn track(theme: Signal<Theme>, on: Signal<bool>) -> Element {
    let (gap, size) = (symbol(theme, GAP), symbol(theme, THUMB));
    let track = column()
        .width_rx(move || 2.0 * (gap() + size()))
        .height_rx(move || 2.0 * gap() + size())
        .shrink(0.0)
        .rounded_full()
        .transition(motion(theme, STATE_PROPS))
        .bg_rx(move || {
            let on = on.get();
            theme.with(|t| {
                if on {
                    t.colors.accent
                } else {
                    t.colors.border_control
                }
            })
        });
    focus_ring(track, theme)
}
