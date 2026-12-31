//! The look of tooltips. `mara-ui` decides when they show and where.

use crate::style::token;
use crate::surface::floating;
use crate::theme::use_theme;
use mara_reactive::Scope;
use mara_types::{Color, SharedStr};
use mara_ui::{Ease, Element, Interactive, IntoElement, Prop, Styled, Transition, row, text};

fn tip(label: SharedStr, keys: Option<SharedStr>) -> Element {
    let theme = use_theme();
    let fast = theme.with_untracked(|t| t.motion.fast);
    let hint = keys.map(|keys| {
        text(keys).text_wrap(false).color_rx(token(theme, |t| {
            if t.dark {
                t.colors.text_muted
            } else {
                Color::hex(0xb6b7be)
            }
        }))
    });
    row()
        .gap(10.0)
        .padding((5.0, 9.0))
        .max_width(280.0)
        .radius_rx(token(theme, |t| t.radius.md))
        // Dark in both themes, so that it never passes for part of the page.
        .bg_rx(token(theme, |t| {
            if t.dark {
                t.colors.control_active
            } else {
                t.colors.text
            }
        }))
        .color_rx(token(theme, |t| {
            if t.dark { t.colors.text } else { Color::WHITE }
        }))
        .font_family_rx(token(theme, |t| t.font.clone()))
        .font_size_rx(token(theme, |t| t.text.small))
        .shadow_rx(token(theme, floating))
        .transition(Transition::new([Prop::Opacity], fast, Ease::OUT))
        .enter(|s| s.opacity(0.0))
        // A long label wraps into even lines, not a single word left over.
        .child(text(label).wrap_balance())
        .child(hint)
}

/// A tooltip with this text, for
/// [`tooltip`](mara_ui::Interactive::tooltip) on any element or widget.
///
/// ```
/// use mara_ui::Interactive;
/// use mara_widgets::{icon_button, icons, tooltip};
/// let delete = icon_button(icons::TRASH, "Delete").tooltip(tooltip("Delete"));
/// ```
pub fn tooltip(label: impl Into<SharedStr>) -> impl Fn(Scope) -> Element + 'static {
    let label = label.into();
    move |_| tip(label.clone(), None)
}

/// A tooltip that also names the keyboard shortcut.
pub fn tooltip_with_keys(
    label: impl Into<SharedStr>,
    keys: impl Into<SharedStr>,
) -> impl Fn(Scope) -> Element + 'static {
    let (label, keys) = (label.into(), keys.into());
    move |_| tip(label.clone(), Some(keys.clone()))
}

/// What a tooltip says, for a view of the app's own.
#[derive(Clone, Debug)]
pub struct TooltipState {
    label: SharedStr,
    keys: Option<SharedStr>,
}

impl TooltipState {
    pub fn label(&self) -> SharedStr {
        self.label.clone()
    }

    /// The keyboard shortcut, if one was given.
    pub fn keys(&self) -> Option<SharedStr> {
        self.keys.clone()
    }
}

fn own<E: IntoElement>(
    state: TooltipState,
    view: impl Fn(TooltipState) -> E + 'static,
) -> impl Fn(Scope) -> Element + 'static {
    // `mara-ui` decides when and where; the element is all the app's.
    move |_| view(state.clone()).into_element()
}

/// A tooltip that looks as `view` says. It is outside the themed part of the
/// window, so set its text color and font; how it appears is its `enter` and
/// `transition`.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_widgets::{icon_button, icons, tooltip_view};
/// let tip = tooltip_view("Delete", |tip| {
///     row().padding(6.0).bg(Color::BLACK).color(Color::WHITE).child(text(tip.label()))
/// });
/// let delete = icon_button(icons::TRASH, "Delete").tooltip(tip);
/// ```
pub fn tooltip_view<E: IntoElement>(
    label: impl Into<SharedStr>,
    view: impl Fn(TooltipState) -> E + 'static,
) -> impl Fn(Scope) -> Element + 'static {
    let state = TooltipState {
        label: label.into(),
        keys: None,
    };
    own(state, view)
}

/// [`tooltip_view`] for a tooltip that also names the keyboard shortcut.
pub fn tooltip_view_with_keys<E: IntoElement>(
    label: impl Into<SharedStr>,
    keys: impl Into<SharedStr>,
    view: impl Fn(TooltipState) -> E + 'static,
) -> impl Fn(Scope) -> Element + 'static {
    let state = TooltipState {
        label: label.into(),
        keys: Some(keys.into()),
    };
    own(state, view)
}
