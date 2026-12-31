//! The themed look of a table's rows, headers, resize handles and empty state.

use super::{SortDirection, TableGrip, TableHeader, TableRow};
use crate::icons;
use crate::style::{glyph, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::Color;
use mara_ui::{
    Align, Element, Interactive, Justify, Shadow, Styled, column, row, show, text, weight,
};

pub(super) fn line(theme: Signal<Theme>, state: TableRow, cells: Element) -> Element {
    row()
        .bg_rx(move || {
            let (selected, hovered) = (state.selected(), state.hovered());
            theme.with(|t| {
                if selected {
                    t.colors.accent_subtle
                } else if hovered {
                    t.colors.hover
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        // Lines above and below only, so that a row in two parts has no seam.
        .border_width((1.0, 0.0))
        .border_color_rx(move || {
            let active = state.active();
            theme.with(|t| {
                let (top, bottom) = if active {
                    (t.colors.focus_ring, t.colors.focus_ring)
                } else {
                    (Color::TRANSPARENT, t.colors.border)
                };
                // Top, right, bottom, left.
                mara_ui::BorderColors([top, top, bottom, bottom])
            })
        })
        .shadow_rx(edge(theme, state.frozen(), 1.0))
        .in_rtl(|s| s.shadow_rx(edge(theme, state.frozen(), -1.0)))
        .child(cells.margin_y(-1.0))
}

/// The line between frozen columns and the ones scrolling beneath them. A
/// shadow, so that it takes no room.
fn edge(theme: Signal<Theme>, frozen: bool, x: f32) -> impl Fn() -> Vec<Shadow> {
    move || {
        if frozen {
            theme.with(|t| vec![Shadow::new(x, 0.0, 0.0, t.colors.border_strong)])
        } else {
            Vec::new()
        }
    }
}

pub(super) fn bar(theme: Signal<Theme>, frozen: bool, titles: Element) -> Element {
    row()
        .bg_rx(token(theme, |t| t.colors.sunken))
        .color_rx(token(theme, |t| t.colors.text_secondary))
        .shadow_rx(edge(theme, frozen, 1.0))
        .in_rtl(|s| s.shadow_rx(edge(theme, frozen, -1.0)))
        .child(titles)
}

pub(super) fn header(theme: Signal<Theme>, state: TableHeader) -> Element {
    let sorted = state.clone();
    let direction = state.clone();
    let lit = state.clone();
    row()
        .align(Align::Center)
        .gap(4.0)
        .min_width(0.0)
        .font_weight(weight::MEDIUM)
        .color_rx(move || {
            let strong = lit.sort().is_some() || lit.active() || lit.dragging();
            theme.with(|t| {
                if strong {
                    t.colors.text
                } else {
                    t.colors.text_secondary
                }
            })
        })
        .child(text(state.title()).min_width(0.0))
        .child(show(
            move || sorted.sort().is_some(),
            move |_| {
                let direction = direction.clone();
                column()
                    .shrink(0.0)
                    .rotate_rx(move || {
                        if direction.sort() == Some(SortDirection::Ascending) {
                            180.0
                        } else {
                            0.0
                        }
                    })
                    .child(glyph(icons::CHEVRON_DOWN, 12.0))
            },
        ))
        .child(show(
            move || state.active(),
            move |_| {
                // A line under the focused title, inside the header's clip.
                column()
                    .absolute()
                    .left(0.0)
                    .right(0.0)
                    .bottom(-6.0)
                    .height(2.0)
                    .bg_rx(token(theme, |t| t.colors.focus_ring))
            },
        ))
}

pub(super) fn grip(theme: Signal<Theme>, state: TableGrip) -> Element {
    row().justify(Justify::End).padding((6.0, 0.0)).child(
        // A border, which is whole pixels wide at every scale.
        column().border_end_rx(move || {
            let (dragging, hovered) = (state.dragging(), state.hovered());
            let lined = state.at_frozen_edge();
            let color = theme.with(|t| {
                if dragging {
                    t.colors.accent
                } else if hovered {
                    t.colors.border_control
                } else if lined {
                    Color::TRANSPARENT
                } else {
                    t.colors.border
                }
            });
            (if dragging || hovered { 2.0 } else { 1.0 }, color)
        }),
    )
}

pub(super) fn empty(theme: Signal<Theme>) -> Element {
    text("No rows")
        .padding((8.0, 10.0))
        .color_rx(token(theme, |t| t.colors.text_muted))
}
