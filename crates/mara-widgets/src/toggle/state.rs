//! What the parts of a checkbox, switch or radio button read.

use crate::watch::Watch;
use mara_reactive::Signal;
use mara_types::SharedStr;
use mara_ui::{Element, IntoElement};
use std::rc::Rc;

/// A view that gets the control's state and builds the row around it.
pub(super) type RowPart = Rc<dyn Fn(ToggleState, Element) -> Element>;

pub(super) fn row_part<E: IntoElement>(
    view: impl Fn(ToggleState, Element) -> E + 'static,
) -> RowPart {
    Rc::new(move |state, control| view(state, control).into_element())
}

#[derive(Clone)]
pub(super) enum On {
    Value(Signal<bool>),
    Option(Signal<usize>, usize),
}

/// The state of a checkbox, a switch or one radio button, for the views of its
/// parts. Reactive.
#[derive(Clone)]
pub struct ToggleState {
    pub(super) on: On,
    pub(super) mixed: Option<Rc<dyn Fn() -> bool>>,
    pub(super) label: Option<SharedStr>,
    pub(super) watch: Option<Watch>,
}

impl std::fmt::Debug for ToggleState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToggleState")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl ToggleState {
    /// Whether it is on; for a radio button, whether it is the chosen one.
    pub fn checked(&self) -> bool {
        match self.on {
            On::Value(on) => on.get(),
            On::Option(selected, index) => selected.get() == index,
        }
    }

    /// Whether a checkbox shows neither, see
    /// [`Checkbox::mixed`](crate::Checkbox::mixed).
    pub fn mixed(&self) -> bool {
        self.mixed.as_ref().is_some_and(|m| m())
    }

    pub fn label(&self) -> Option<SharedStr> {
        self.label.clone()
    }

    /// Which option a radio button is.
    pub fn index(&self) -> Option<usize> {
        match self.on {
            On::Value(_) => None,
            On::Option(_, index) => Some(index),
        }
    }

    /// Whether the pointer is over the control or its label.
    pub fn hovered(&self) -> bool {
        self.watch.is_some_and(Watch::hovered)
    }

    /// Whether it has the keyboard and should show it.
    pub fn focused(&self) -> bool {
        self.watch.is_some_and(Watch::focused)
    }

    pub fn disabled(&self) -> bool {
        self.watch.is_some_and(Watch::disabled)
    }
}
