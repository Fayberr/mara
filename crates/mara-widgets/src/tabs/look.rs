//! The themed look of a tab and of a segment.

use super::TabState;
use crate::style::{STATE_PROPS, focus_ring, lift, motion, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::{Color, CursorIcon};
use mara_ui::{Element, Interactive, Shadow, Styled, column, text, weight};

/// A tab, underlined while open unless an indicator of the app's marks it.
pub(super) fn tab(theme: Signal<Theme>, state: TabState, underline: bool) -> Element {
    let title = state.title();
    let (marked, inked) = (state.clone(), state);
    let tab = column()
        .center()
        .height(32.0)
        .padding_x(10.0)
        .margin_bottom(-1.0)
        .border_bottom(2.0, Color::TRANSPARENT)
        .border_color_rx(move || {
            let open = underline && marked.selected();
            theme.with(|t| {
                if open {
                    t.colors.accent
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .color_rx(move || {
            let open = inked.selected();
            theme.with(|t| {
                if open {
                    t.colors.text
                } else {
                    t.colors.text_secondary
                }
            })
        })
        .font_weight(weight::MEDIUM)
        .radius(3.0)
        .cursor(CursorIcon::Pointer)
        .transition(motion(theme, STATE_PROPS))
        .hover(move |s| s.color_rx(token(theme, |t| t.colors.text)))
        .child(text(title).text_wrap(false));
    focus_ring(tab, theme)
}

/// A segment, raised while on unless an indicator of the app's marks it.
pub(super) fn segment(theme: Signal<Theme>, state: TabState, raise: bool) -> Element {
    let title = state.title();
    let (filled, inked, lifted) = (state.clone(), state.clone(), state);
    let raised = lift(theme);
    let segment = column()
        .center()
        .height_rx(token(theme, |t| t.control.md - 4.0))
        .padding_x(12.0)
        .radius_rx(token(theme, |t| t.radius.md - 1.0))
        .font_weight(weight::MEDIUM)
        .font_size_rx(token(theme, |t| t.text.small))
        .cursor(CursorIcon::Pointer)
        .transition(motion(theme, STATE_PROPS))
        .bg_rx(move || {
            let on = raise && filled.selected();
            theme.with(|t| {
                if on {
                    t.colors.control
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .color_rx(move || {
            let on = inked.selected();
            theme.with(|t| {
                if on {
                    t.colors.text
                } else {
                    t.colors.text_secondary
                }
            })
        })
        .shadow_rx(move || {
            let [near, edge] = raised();
            if raise && lifted.selected() {
                vec![near, edge]
            } else {
                Vec::<Shadow>::new()
            }
        })
        .hover(move |s| s.color_rx(token(theme, |t| t.colors.text)))
        .child(text(title).text_wrap(false));
    focus_ring(segment, theme)
}
