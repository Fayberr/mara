//! The themed look of a tree's rows, open buttons, guides and waiting row.

use super::{DropPlace, TreeRow};
use crate::display::spinner;
use crate::icons;
use crate::style::{glyph, symbol, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::Color;
use mara_ui::{
    Align, BorderColors, Element, Interactive, IntoElement, Styled, column, row, show, text,
};

/// The row around the indent, the open button and the item. `indent` is where
/// the item's own column starts, for the line that shows where a drop goes.
pub(super) fn line(theme: Signal<Theme>, state: TreeRow, indent: f32, parts: Element) -> Element {
    let into = move || state.drop_place() == Some(DropPlace::Into);
    row()
        .bg_rx(move || {
            let (selected, hovered, into) = (state.selected(), state.hovered(), into());
            theme.with(|t| {
                if selected {
                    t.colors.accent_subtle
                } else if into {
                    t.colors.active
                } else if hovered {
                    t.colors.hover
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .radius_rx(token(theme, |t| t.radius.sm))
        .border_width(1.0)
        .border_color_rx(move || {
            let lit = into() || state.active();
            theme.with(|t| {
                BorderColors(
                    [if lit {
                        t.colors.focus_ring
                    } else {
                        Color::TRANSPARENT
                    }; 4],
                )
            })
        })
        .opacity_rx(move || if state.dragged() { 0.5 } else { 1.0 })
        // The border takes no room from the parts.
        .child(parts.margin(-1.0))
        .child(mark(theme, state, indent, DropPlace::Before))
        .child(mark(theme, state, indent, DropPlace::After))
}

/// The line between two rows where a dragged node would land.
fn mark(theme: Signal<Theme>, state: TreeRow, indent: f32, place: DropPlace) -> Element {
    show(
        move || state.drop_place() == Some(place),
        move |_| {
            let line = column()
                .absolute()
                .start_rx(move || indent * state.depth() as f32 + 4.0)
                .end(0.0)
                .border_top_rx(move || (2.0, theme.with(|t| t.colors.focus_ring)));
            if place == DropPlace::Before {
                line.top(-1.0)
            } else {
                line.bottom(-1.0)
            }
        },
    )
}

/// The arrow that points right when closed and down when open.
pub(super) fn toggle(theme: Signal<Theme>, state: TreeRow) -> Element {
    column()
        .size_rx(symbol(theme, 16.0))
        .center()
        .color_rx(token(theme, |t| t.colors.text_secondary))
        .rotate_rx(move || if state.open() { 0.0 } else { -90.0 })
        .in_rtl(|s| s.rotate_rx(move || if state.open() { 0.0 } else { 90.0 }))
        .child(glyph(icons::CHEVRON_DOWN, 12.0))
}

/// The line down one level of indent.
pub(super) fn guide(theme: Signal<Theme>) -> Element {
    column()
        .absolute()
        .top(0.0)
        .bottom(0.0)
        .start_rx(token(theme, |t| t.symbol(16.0) / 2.0 - 1.0))
        .border_start_rx(move || (1.0, theme.with(|t| t.colors.border)))
}

pub(super) fn waiting(theme: Signal<Theme>) -> Element {
    row()
        .align(Align::Center)
        .gap(4.0)
        .color_rx(token(theme, |t| t.colors.text_muted))
        .child(
            column()
                .size_rx(symbol(theme, 16.0))
                .center()
                .shrink(0.0)
                .child(spinner().size(12.0).into_element()),
        )
        .child(text("Loading").text_wrap(false))
}

pub(super) fn empty(theme: Signal<Theme>) -> Element {
    text("Nothing here")
        .padding((8.0, 10.0))
        .color_rx(token(theme, |t| t.colors.text_muted))
}
