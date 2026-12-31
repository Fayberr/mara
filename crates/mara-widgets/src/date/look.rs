//! The themed look of a calendar.

use super::calendar::{DayState, NavState, SLOT};
use crate::icons;
use crate::style::{STATE_PROPS, glyph, motion, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::{Color, Corners, CursorIcon, SharedStr};
use mara_ui::{Align, Element, Interactive, Styled, column, row, text, text_rx, weight};

/// The side of the square a day is drawn in.
pub(super) const PILL: f32 = 30.0;

/// Ends with an accent pill start under its center. Muted ends use the same
/// background as the band, painted in one layer so there is no seam.
fn band(theme: Signal<Theme>, state: DayState) -> Element {
    let edge = move |end: bool| {
        if !end {
            0.0
        } else if accent_end(state) {
            SLOT / 2.0
        } else {
            (SLOT - PILL) / 2.0
        }
    };
    let solid_end = move || state.selected() && !accent_end(state);
    let point = move || solid_end() && !state.range_start() && !state.range_end();
    row()
        .absolute()
        .top(0.0)
        .bottom(0.0)
        .left_rx(move || edge(state.range_start() || point()))
        .right_rx(move || edge(state.range_end() || point()))
        .radius_rx(move || {
            let radius = theme.with(|t| t.radius.md);
            let left = if solid_end() && (state.range_start() || point()) {
                radius
            } else {
                0.0
            };
            let right = if solid_end() && (state.range_end() || point()) {
                radius
            } else {
                0.0
            };
            Corners::new(left, right, right, left)
        })
        .bg_rx(token(theme, |t| t.colors.accent_subtle))
        .visible_rx(move || state.in_range() || state.range_start() || state.range_end() || point())
        .pointer_events(false)
}

fn accent_end(state: DayState) -> bool {
    state.selected() && (!state.ranged || state.available() || state.anchor())
}

pub(super) fn day(theme: Signal<Theme>, state: DayState) -> Element {
    let (s, label) = (state, state);
    let available = move || {
        if state.in_range() {
            state.day_allowed()
        } else {
            state.available()
        }
    };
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
                let (selected, available) = (accent_end(state), available());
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
                if available() || state.selected() {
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
        .cursor_rx({
            move || {
                if state.day_allowed() {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                }
            }
        })
        .child(state.ranged.then(|| band(theme, state)))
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
