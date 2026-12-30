//! The themed look of a number field's box and step buttons.

use super::StepButton;
use crate::icons;
use crate::style::{STATE_PROPS, glyph, motion, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::CursorIcon;
use mara_ui::{Align, Element, Interactive, Styled, column, row};

/// What brings the value to the text field's inset of 9 pixels, beyond the
/// padding that fits the buttons.
pub(super) const INSET: f32 = 6.0;

/// The layout of the box; its paint is the text field's.
pub(super) fn frame(theme: Signal<Theme>) -> Element {
    row()
        .align(Align::Center)
        .gap(6.0)
        // As much room beside the buttons as above and below them.
        .padding_x(3.0)
        .min_width(120.0)
        .height_rx(token(theme, |t| t.control.md))
}

pub(super) fn button(theme: Signal<Theme>, state: StepButton) -> Element {
    let icon = if state.increases() {
        icons::PLUS
    } else {
        icons::MINUS
    };
    column()
        .size_rx(token(theme, |t| t.control.md - 8.0))
        .shrink(0.0)
        .center()
        .cursor(CursorIcon::Pointer)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
        .color_rx(token(theme, |t| t.colors.text_secondary))
        .transition(motion(theme, STATE_PROPS))
        .hover(move |s| s.bg_rx(token(theme, |t| t.colors.hover)))
        .active(move |s| s.bg_rx(token(theme, |t| t.colors.active)))
        .disabled_style(|s| s.opacity(0.4).cursor(CursorIcon::Default))
        .child(glyph(icon, 12.0))
}
