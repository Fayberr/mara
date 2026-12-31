//! The themed look of a calendar.

use super::calendar::{DayState, NavState};
use crate::icons;
use crate::style::{STATE_PROPS, glyph, motion, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::{Color, CursorIcon, SharedStr};
use mara_ui::{
    Align, Background, Element, Interactive, Styled, column, linear_gradient, row, text, text_rx,
    weight,
};

/// The side of the square a day is drawn in.
pub(super) const PILL: f32 = 30.0;

/// The band behind a range: whole, or the half toward the other end.
fn band(theme: &Theme, state: (bool, bool, bool)) -> Background {
    let (between, starts, ends) = state;
    let tint = theme.colors.accent_subtle;
    let none = tint.with_alpha(0.0);
    if between {
        tint.into()
    } else if starts {
        linear_gradient(90.0, [(0.5, none), (0.5, tint)]).into()
    } else if ends {
        linear_gradient(90.0, [(0.5, tint), (0.5, none)]).into()
    } else {
        Color::TRANSPARENT.into()
    }
}

fn accent_end(state: DayState) -> bool {
    state.selected() && (!state.ranged || state.available() || state.anchor())
}

pub(super) fn day(theme: Signal<Theme>, state: DayState) -> Element {
    let (s, label) = (state, state);
    let banded = state;
    let pill = column()
        .size(PILL)
        .shrink(0.0)
        .center()
        .radius_rx(token(theme, |t| t.radius.md))
        .bg_rx(move || {
            let (selected, hovered) = (accent_end(s), s.hovered() && s.available());
            theme.with(|t| match (selected, hovered) {
                (true, true) => t.colors.accent_hover,
                (true, false) => t.colors.accent,
                (false, true) => t.colors.hover,
                (false, false) if s.selected() => t.colors.accent_subtle,
                (false, false) => Color::TRANSPARENT,
            })
        })
        .border_width(1.0)
        .border_color_rx({
            move || {
                let marked = state.today() && !state.selected();
                theme.with(|t| {
                    mara_ui::BorderColors(
                        [if marked {
                            t.colors.accent_text
                        } else {
                            Color::TRANSPARENT
                        }; 4],
                    )
                })
            }
        })
        .shadow_rx({
            move || {
                if state.focused() {
                    theme.with(|t| t.focus_ring(t.colors.focus_ring)).into()
                } else {
                    mara_ui::Shadows::default()
                }
            }
        })
        .color_rx({
            move || {
                let (selected, available) = (accent_end(state), state.available());
                let today = state.today();
                theme.with(|t| {
                    if selected {
                        t.colors.on_accent
                    } else if !available {
                        t.colors.text_muted
                    } else if today {
                        t.colors.accent_text
                    } else {
                        t.colors.text
                    }
                })
            }
        })
        .opacity_rx({
            move || {
                if state.available() || state.selected() {
                    1.0
                } else {
                    0.45
                }
            }
        })
        .child(text_rx(move || label.date().day()).text_wrap(false));
    row()
        .height(PILL)
        .align(Align::Center)
        .justify(mara_ui::Justify::Center)
        .bg_rx(move || {
            let shape = (banded.in_range(), banded.range_start(), banded.range_end());
            theme.with(|t| band(t, shape))
        })
        .cursor_rx({
            move || {
                if state.available() {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                }
            }
        })
        .child(pill)
}

pub(super) fn weekday(theme: Signal<Theme>, short: SharedStr) -> Element {
    column()
        .height(24.0)
        .center()
        .font_size_rx(token(theme, |t| t.text.caption))
        .font_weight(weight::SEMIBOLD)
        .color_rx(token(theme, |t| t.colors.text_muted))
        .child(text(short).text_wrap(false))
}

pub(super) fn title(theme: Signal<Theme>, title: impl Fn() -> String + 'static) -> Element {
    text_rx(title)
        .text_wrap(false)
        .font_weight(weight::SEMIBOLD)
        .color_rx(token(theme, |t| t.colors.text))
}

pub(super) fn nav(theme: Signal<Theme>, state: NavState) -> Element {
    let icon = if state.forward() {
        icons::CHEVRON_RIGHT
    } else {
        icons::CHEVRON_LEFT
    };
    column()
        .size(28.0)
        .shrink(0.0)
        .center()
        .cursor(CursorIcon::Pointer)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
        .color_rx(token(theme, |t| t.colors.text_secondary))
        .transition(motion(theme, STATE_PROPS))
        .hover(move |s| s.bg_rx(token(theme, |t| t.colors.hover)))
        .active(move |s| s.bg_rx(token(theme, |t| t.colors.active)))
        .focus_visible(move |s| s.shadow_rx(token(theme, |t| t.focus_ring(t.colors.focus_ring))))
        .disabled_style(|s| s.opacity(0.35).cursor(CursorIcon::Default))
        .child(glyph(icon, 14.0))
}
