//! A panel of anything beside the element it is declared in.

use crate::part::{Part, part};
use crate::surface::surface;
use crate::theme::use_theme;
use mara_reactive::{Scope, Signal};
use mara_types::SharedStr;
use mara_ui::{Element, IntoElement, Overlay, Placement, Role, Styled, column, overlay};
use std::rc::Rc;

type View = Rc<dyn Fn(Scope) -> Element>;
type Restyle = Rc<dyn Fn(Element) -> Element>;

/// A popover. Built by [`popover`].
pub struct Popover {
    open: Signal<bool>,
    view: View,
    options: Overlay,
    name: Option<SharedStr>,
    panel: Option<Restyle>,
    popup: Option<Part<Element>>,
}

impl std::fmt::Debug for Popover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popover").finish_non_exhaustive()
    }
}

/// Shows `view` on a raised panel while `open` is true. Declare it as a child
/// of the element it belongs to. Pressing outside or Escape closes it.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_widgets::{button, popover};
///
/// fn share(cx: Scope) -> Element {
///     let open = cx.signal(false);
///     row().child(
///         button("Share")
///             .on_click(move || open.update(|o| *o = !*o))
///             .into_element()
///             .child(popover(open, |_| text("Anyone with the link"))),
///     )
/// }
/// ```
pub fn popover<E: IntoElement + 'static>(
    open: Signal<bool>,
    view: impl Fn(Scope) -> E + 'static,
) -> Popover {
    Popover {
        open,
        view: Rc::new(move |cx| view(cx).into_element()),
        options: Overlay::popover()
            .placement(Placement::BottomStart)
            .gap(6.0),
        name: None,
        panel: None,
        popup: None,
    }
}

impl Popover {
    pub fn placement(mut self, placement: Placement) -> Self {
        self.options = self.options.placement(placement);
        self
    }

    /// At least as wide as the element it belongs to.
    pub fn match_width(mut self) -> Self {
        self.options = self.options.match_anchor_width(true);
        self
    }

    /// What assistive technology calls the panel.
    pub fn label(mut self, name: impl Into<SharedStr>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Replaces the panel. The view gets the element holding the content and
    /// must place it inside what it returns; the popover gives that its role
    /// and name. It is outside the themed part of the window, so set its text
    /// color and font. [`panel`](Self::panel) restyles only the themed one.
    pub fn popup_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.popup = Some(part(view));
        self
    }

    /// Restyles the panel, such as its padding or width.
    pub fn panel(mut self, style: impl Fn(Element) -> Element + 'static) -> Self {
        self.panel = Some(Rc::new(style));
        self
    }
}

impl IntoElement for Popover {
    fn into_element(self) -> Element {
        let Popover {
            open,
            view,
            options,
            name,
            panel,
            popup,
        } = self;
        overlay(open, options, move |cx| {
            if let Some(popup) = &popup {
                let content = column().gap(8.0).child(view(cx));
                let mut base = popup(content).role(Role::Dialog);
                if let Some(name) = name.clone() {
                    base = base.aria_label(name);
                }
                return base;
            }
            let theme = use_theme();
            let mut base = surface(column(), theme)
                .padding(12.0)
                .gap(8.0)
                .role(Role::Dialog);
            if let Some(name) = name.clone() {
                base = base.aria_label(name);
            }
            if let Some(style) = &panel {
                base = style(base);
            }
            base.child(view(cx))
        })
    }
}
