//! Elements whose children change over time.
//!
//! Each one is a fragment: it has no box, and its children take part in the
//! parent's layout. All decisions and scope disposal happen inside the effect,
//! so that bindings of content that is going away never run again.

use crate::element::{Element, IntoElement, Kind};
use crate::tree::{MountCx, NodeUpdate, Slot};
use mara_reactive::{Reactive, Scope, with_owner};
use std::rc::Rc;

pub(super) fn fragment(start: impl FnOnce(&MountCx) + 'static) -> Element {
    let mut element = Element::new(Kind::Fragment);
    element.inits.push(Box::new(start));
    element
}

/// Builds `view` in a new slot; it runs with the slot's scope as owner.
fn branch<E: IntoElement + 'static>(
    id: u64,
    identity: u64,
    scope: Scope,
    view: Rc<dyn Fn(Scope) -> E>,
) -> Slot {
    Slot::new(id, identity, scope, move || {
        with_owner(scope, || view(scope).into_element())
    })
}

/// Shows `view` while `condition` is true. Its state is dropped when hidden.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// let cx = Scope::new_root();
/// let open = cx.signal(false);
/// let panel = column()
///     .child(row().on_click(move || open.update(|o| *o = !*o)).child("Details"))
///     .child(show(open, |_| text("Now you see me")));
/// ```
pub fn show<E: IntoElement + 'static>(
    condition: impl Reactive<bool>,
    view: impl Fn(Scope) -> E + 'static,
) -> Element {
    switch(
        condition,
        Some(Rc::new(view)),
        None::<Rc<dyn Fn(Scope) -> E>>,
    )
}

/// Like [`show`], with a second view for when `condition` is false.
pub fn show_else<A: IntoElement + 'static, B: IntoElement + 'static>(
    condition: impl Reactive<bool>,
    view: impl Fn(Scope) -> A + 'static,
    otherwise: impl Fn(Scope) -> B + 'static,
) -> Element {
    switch(condition, Some(Rc::new(view)), Some(Rc::new(otherwise)))
}

fn switch<A: IntoElement + 'static, B: IntoElement + 'static>(
    condition: impl Reactive<bool>,
    view: Option<Rc<dyn Fn(Scope) -> A>>,
    otherwise: Option<Rc<dyn Fn(Scope) -> B>>,
) -> Element {
    fragment(move |cx: &MountCx| {
        let sink = cx.sink();
        let owner = cx.scope;
        let mut current: Option<(bool, Option<Scope>)> = None;
        let mut id = 0;
        owner.effect(move || {
            let on = condition.get();
            if current.is_some_and(|(was, _)| was == on) {
                return;
            }
            if let Some((_, Some(scope))) = current.take() {
                scope.dispose();
            }
            // Each build is its own child; the branch says what it replaces.
            id += 1;
            let identity = u64::from(on);
            let scope = owner.child_scope();
            let slot = if on {
                view.as_ref()
                    .map(|v| branch(id, identity, scope, v.clone()))
            } else {
                otherwise
                    .as_ref()
                    .map(|v| branch(id, identity, scope, v.clone()))
            };
            if slot.is_none() {
                scope.dispose();
            }
            current = Some((on, slot.is_some().then_some(scope)));
            sink.send(NodeUpdate::Slots(slot.into_iter().collect()));
        });
    })
}

/// Rebuilds its content whenever a signal read inside `view` changes. State
/// inside is lost on each rebuild, so prefer [`show`], [`each`] and the `_rx`
/// setters where they fit.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// let cx = Scope::new_root();
/// let tab = cx.signal(0);
/// let body = dynamic(move |_| match tab.get() {
///     0 => text("Home"),
///     _ => column().child("Settings").child("About"),
/// });
/// ```
pub fn dynamic<E: IntoElement + 'static>(view: impl Fn(Scope) -> E + 'static) -> Element {
    fragment(move |cx: &MountCx| {
        let sink = cx.sink();
        let owner = cx.scope;
        let mut current: Option<Scope> = None;
        let mut id = 0;
        owner.effect(move || {
            if let Some(scope) = current.take() {
                scope.dispose();
            }
            let scope = owner.child_scope();
            current = Some(scope);
            id += 1;
            let element = view(scope).into_element();
            // Rebuilt content is new content, so the identity never repeats.
            sink.send(NodeUpdate::Slots(vec![Slot::new(
                id,
                id,
                scope,
                move || element,
            )]));
        });
    })
}
