//! The themed box around a field's text, apart from how the field behaves.

use super::Flag;
use crate::style::{motion, token};
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_types::CursorIcon;
use mara_ui::{Element, Interactive, Prop, Styled};

/// Draws `root` as a field: a bordered box that shows focus, and a bad value
/// while `invalid` says so.
pub(crate) fn framed(root: Element, theme: Signal<Theme>, invalid: Flag) -> Element {
    let edge = |focused: bool| {
        let invalid = invalid.clone();
        move || {
            let bad = invalid.borrow().as_ref().is_some_and(|f| f());
            theme.with(|t| {
                if bad {
                    t.colors.danger
                } else if focused {
                    t.colors.accent
                } else {
                    t.colors.border_strong
                }
            })
        }
    };
    let (rest, focus) = (edge(false), edge(true));
    let ring = {
        let invalid = invalid.clone();
        move || {
            let bad = invalid.borrow().as_ref().is_some_and(|f| f());
            theme.with(|t| {
                t.focus_ring(if bad {
                    t.colors.danger
                } else {
                    t.colors.focus_ring
                })
            })
        }
    };
    root.border_width(1.0)
        .radius_rx(token(theme, |t| t.radius.md))
        .bg_rx(token(theme, |t| t.colors.surface))
        .color_rx(token(theme, |t| t.colors.text))
        .border_color_rx(rest)
        .transition(motion(theme, [Prop::Border, Prop::Shadow]))
        .focus(move |s| s.border_color_rx(focus).shadow_rx(ring))
        .disabled_style(|s| s.opacity(0.5).cursor(CursorIcon::Default))
}
