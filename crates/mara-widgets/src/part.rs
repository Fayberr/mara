//! The one pattern behind every control whose look can be replaced.
//!
//! A control owns behaviour: focus, keys, pointer, selection, state and
//! accessibility. What can be seen is made of parts. Each part is a view
//! function `Fn(State) -> element`, set with a method named `<part>_view`, where
//! `State` is a small clonable handle with reactive getters. The control calls
//! the view and attaches its behaviour to exactly the element it returns, so a
//! part may be any element. A ready-made look is nothing but the default view.
//! Sizes the behaviour computes with are builder settings, never read back
//! from the look.

use mara_ui::{Element, IntoElement};
use std::rc::Rc;

/// A part's view function.
pub(crate) type Part<S> = Rc<dyn Fn(S) -> Element>;

/// Keeps a view that returns anything element-like.
pub(crate) fn part<S: 'static, E: IntoElement>(view: impl Fn(S) -> E + 'static) -> Part<S> {
    Rc::new(move |state| view(state).into_element())
}
