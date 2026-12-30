//! The themed look of a divider: one line, thicker and colored while in use.

use super::{SplitAxis, SplitDivider};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_ui::{Element, Styled, column, row};

pub(super) fn divider(theme: Signal<Theme>, state: SplitDivider) -> Element {
    let inset = state.inset();
    let upright = state.axis() == SplitAxis::Row;
    let (wide, tinted) = (state.clone(), state);
    let line = column().grow(1.0).bg_rx(move || {
        let focused = tinted.keyboard_focused();
        let dragging = tinted.dragging();
        let hovered = tinted.hovered();
        theme.with(|t| {
            if focused {
                t.colors.focus_ring
            } else if dragging {
                t.colors.accent
            } else if hovered {
                t.colors.border_control
            } else {
                t.colors.border
            }
        })
    });
    let grip = if upright { row() } else { column() };
    grip.padding_rx(move || {
        // A pixel more on each side while it is held or has the keyboard.
        let strong = wide.dragging() || wide.keyboard_focused();
        let pad = if strong {
            (inset - 1.0).max(0.0)
        } else {
            inset
        };
        if upright { (0.0, pad) } else { (pad, 0.0) }
    })
    .child(line)
}
