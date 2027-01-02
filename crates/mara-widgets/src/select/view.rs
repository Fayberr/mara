//! The themed look of each select part.

use super::SelectOption;
use crate::icons;
use crate::style::{glyph, interactive, symbol, token};
use crate::surface::surface;
use crate::theme::Theme;
use mara_reactive::{Memo, Signal};
use mara_types::{Color, SharedStr};
use mara_ui::{Align, Element, Interactive, Styled, column, row, text, text_rx};

pub(super) fn button(theme: Signal<Theme>) -> Element {
    interactive(
        row()
            .gap(8.0)
            .align(Align::Center)
            .padding_x(10.0)
            .min_width(160.0)
            .border_width(1.0)
            .height_rx(token(theme, |t| t.control.md))
            .radius_rx(token(theme, |t| t.radius.md))
            .bg_rx(token(theme, |t| t.colors.control))
            .border_color_rx(token(theme, |t| t.colors.border_strong))
            .color_rx(token(theme, |t| t.colors.text))
            .hover(move |s| s.bg_rx(token(theme, |t| t.colors.control_hover))),
        theme,
    )
}

pub(super) fn button_contents(
    root: Element,
    theme: Signal<Theme>,
    label: Memo<Option<SharedStr>>,
    placeholder: SharedStr,
) -> Element {
    root.child(
        text_rx(move || label.get().unwrap_or_else(|| placeholder.clone()))
            .grow(1.0)
            .max_lines(1)
            .ellipsis(true)
            .color_rx(move || {
                let empty = label.with(Option::is_none);
                theme.with(|t| {
                    if empty {
                        t.colors.text_muted
                    } else {
                        t.colors.text
                    }
                })
            }),
    )
    .child(glyph(icons::CHEVRON_DOWN, 14.0).color_rx(token(theme, |t| t.colors.text_muted)))
}

pub(super) fn option(theme: Signal<Theme>, state: SelectOption) -> Element {
    let highlight = state.clone();
    let label = state.label.clone();
    row()
        .align(Align::Center)
        .gap(8.0)
        .padding_x(8.0)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
        .bg_rx(move || {
            let on = highlight.highlighted();
            theme.with(|t| {
                if on {
                    t.colors.active
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .child(
            column()
                .size_rx(symbol(theme, 16.0))
                .shrink(0.0)
                .color_rx(token(theme, |t| t.colors.accent_text))
                .child(
                    glyph(icons::CHECK, 16.0)
                        .opacity_rx(move || if state.selected() { 1.0 } else { 0.0 }),
                ),
        )
        .child(text(label).grow(1.0).max_lines(1).ellipsis(true))
}

pub(super) fn empty(theme: Signal<Theme>) -> Element {
    text("No matches")
        .padding((6.0, 10.0))
        .color_rx(token(theme, |t| t.colors.text_muted))
}

pub(super) fn popup(theme: Signal<Theme>, options: Element) -> Element {
    surface(column(), theme).padding(4.0).child(options)
}
