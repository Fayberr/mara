//! Elements whose children change over time.
//!
//! Each one is a fragment: it has no box, and its children take part in the
//! parent's layout. All decisions and scope disposal happen inside the effect,
//! so that bindings of content that is going away never run again.

use crate::element::{Element, IntoElement, Kind};
use crate::tree::{MountCx, NodeUpdate, Slot, SlotIdentity};
use mara_reactive::{Reactive, Scope, Signal, untrack, with_owner};
use rustc_hash::FxHashMap;
use std::hash::Hash;
use std::rc::Rc;

fn fragment(start: impl FnOnce(&MountCx) + 'static) -> Element {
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

struct Entry<T> {
    id: u64,
    scope: Scope,
    value: Signal<T>,
}

/// A list that follows `items`. Each item is matched by its `key`: when the
/// list changes, matching items keep their elements and state and only get a
/// new value through their signal.
///
/// ```
/// use mara_reactive::{Scope, Signal};
/// use mara_ui::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// struct Todo { id: u32, title: String }
///
/// fn todo_row(_cx: Scope, todo: Signal<Todo>) -> Element {
///     row().child(text_rx(move || todo.get().title))
/// }
///
/// let cx = Scope::new_root();
/// let todos = cx.signal(vec![Todo { id: 1, title: "Water plants".into() }]);
/// let list = column().child(each(todos, |t| t.id, todo_row));
/// ```
pub fn each<T, K, E>(
    items: impl Reactive<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
    view: impl Fn(Scope, Signal<T>) -> E + 'static,
) -> Element
where
    T: Clone + PartialEq + 'static,
    K: Hash + Eq + 'static,
    E: IntoElement + 'static,
{
    let view = Rc::new(view);
    fragment(move |cx: &MountCx| {
        let sink = cx.sink();
        let owner = cx.scope;
        // Keyed by key and occurrence, so repeated keys still get their own item.
        let mut entries: FxHashMap<Rc<(K, usize)>, Entry<T>> = FxHashMap::default();
        let mut order: Vec<u64> = Vec::new();
        let mut next_id = 0;
        let mut first = true;
        owner.effect(move || {
            let list = items.get();
            untrack(|| {
                let mut old = std::mem::take(&mut entries);
                let mut seen: FxHashMap<K, usize> = FxHashMap::default();
                let mut slots = Vec::with_capacity(list.len());
                let mut new_order = Vec::with_capacity(list.len());
                for item in list {
                    let count = seen.entry(key(&item)).or_default();
                    let full_key = (key(&item), *count);
                    *count += 1;
                    let (full_key, entry) = match old.remove_entry(&full_key) {
                        Some((full_key, entry)) => {
                            if entry.value.with_untracked(|v| v != &item) {
                                entry.value.set(item);
                            }
                            slots.push(Slot::keep(entry.id));
                            (full_key, entry)
                        }
                        None => {
                            next_id += 1;
                            let scope = owner.child_scope();
                            let value = scope.signal(item);
                            let view = view.clone();
                            let full_key = Rc::new(full_key);
                            let identity = SlotIdentity::keyed(full_key.clone());
                            slots.push(Slot::new(next_id, identity, scope, move || {
                                with_owner(scope, || view(scope, value).into_element())
                            }));
                            (
                                full_key,
                                Entry {
                                    id: next_id,
                                    scope,
                                    value,
                                },
                            )
                        }
                    };
                    new_order.push(entry.id);
                    entries.insert(full_key, entry);
                }
                // Dispose now, before effects of removed rows get to run.
                for (_, entry) in old {
                    entry.scope.dispose();
                }
                if first || new_order != order {
                    first = false;
                    order = new_order;
                    sink.send(NodeUpdate::Slots(slots));
                }
            });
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
