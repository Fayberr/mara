//! [`each`]: a keyed list that keeps every row mounted.

use super::control::fragment;
use crate::element::{Element, IntoElement};
use crate::list::{Change, ListSource, affected};
use crate::tree::{MountCx, NodeUpdate, Slot, SlotIdentity};
use mara_reactive::{Reactive, Scope, Signal, with_owner};
use rustc_hash::FxHashMap;
use std::hash::Hash;
use std::rc::Rc;

struct Entry<T> {
    id: u64,
    scope: Scope,
    value: Signal<T>,
}

/// A key and which of the items with that key it is.
type FullKey<K> = Rc<(K, usize)>;

/// What a change asks of the tree and of the runtime.
struct Followed {
    /// The new children, unless they are the same as before.
    slots: Option<Vec<Slot>>,
    /// Rows that are gone, to be disposed once the items are given back.
    gone: Vec<Scope>,
}

struct Rows<T, K> {
    /// Keyed by key and occurrence, so repeated keys still get their own item.
    entries: FxHashMap<FullKey<K>, Entry<T>>,
    /// The id and key of each row, in order.
    order: Vec<(u64, FullKey<K>)>,
    /// Whether some key is there twice. Which row is which then depends on all
    /// rows before it, so every change is compared in full.
    repeated: bool,
    next_id: u64,
    /// Whether the children are to be listed even if they seem unchanged.
    relist: bool,
    owner: Scope,
    view: Rc<dyn Fn(Scope, Signal<T>) -> Element>,
}

impl<T: Clone + PartialEq + 'static, K: Hash + Eq + 'static> Rows<T, K> {
    /// A new row for `item` and its slot.
    fn add(&mut self, full_key: (K, usize), item: T) -> (u64, FullKey<K>, Slot) {
        self.next_id += 1;
        let id = self.next_id;
        let scope = self.owner.child_scope();
        let value = scope.signal(item);
        let view = self.view.clone();
        let full_key = Rc::new(full_key);
        let identity = SlotIdentity::keyed(full_key.clone());
        let slot = Slot::new(id, identity, scope, move || {
            with_owner(scope, || view(scope, value))
        });
        self.entries
            .insert(full_key.clone(), Entry { id, scope, value });
        (id, full_key, slot)
    }

    /// Matches every item against the rows there are.
    fn compare(&mut self, list: &[T], key: &dyn Fn(&T) -> K) -> Followed {
        if !self.relist
            && self.order.len() == list.len()
            && self
                .order
                .iter()
                .zip(list)
                .all(|((_, old), item)| old.0 == key(item))
        {
            for ((_, key), item) in self.order.iter().zip(list) {
                Self::update_entry(&self.entries[key], item);
            }
            return Followed {
                slots: None,
                gone: Vec::new(),
            };
        }
        let mut old = std::mem::take(&mut self.entries);
        let mut seen: FxHashMap<K, usize> = FxHashMap::default();
        let mut slots = Vec::with_capacity(list.len());
        let mut order = Vec::with_capacity(list.len());
        self.entries.reserve(list.len());
        self.repeated = false;
        for item in list {
            let count = seen.entry(key(item)).or_default();
            let full_key = (key(item), *count);
            self.repeated |= *count > 0;
            *count += 1;
            match old.remove_entry(&full_key) {
                Some((full_key, entry)) => {
                    Self::update_entry(&entry, item);
                    slots.push(Slot::keep(entry.id));
                    order.push((entry.id, full_key.clone()));
                    self.entries.insert(full_key, entry);
                }
                None => {
                    let (id, full_key, slot) = self.add(full_key, item.clone());
                    slots.push(slot);
                    order.push((id, full_key));
                }
            }
        }
        let same = !self.relist && order.iter().map(|o| o.0).eq(self.order.iter().map(|o| o.0));
        self.relist = false;
        self.order = order;
        Followed {
            slots: (!same).then_some(slots),
            gone: old.into_values().map(|entry| entry.scope).collect(),
        }
    }

    /// Does to the rows what was done to the list, without looking at the other
    /// items. `None` if it has to be compared after all.
    fn replay(
        &mut self,
        list: &[T],
        changes: &[Change],
        key: &dyn Fn(&T) -> K,
    ) -> Option<Followed> {
        if let [Change::Update(at)] = changes
            && let Some((_, old)) = self.order.get(*at)
            && old.0 == key(&list[*at])
        {
            Self::update_entry(&self.entries[old], &list[*at]);
            return Some(Followed {
                slots: None,
                gone: Vec::new(),
            });
        }
        if self.repeated || self.relist || self.order.is_empty() {
            return None;
        }
        // Rows taken out, which the same key may bring back.
        let mut taken: FxHashMap<FullKey<K>, u64> = FxHashMap::default();
        let mut moved = false;
        // Rows whose item has to be looked at have id 0.
        for &change in changes {
            match change {
                Change::Insert(at) => {
                    let any = self.order.first().map(|o| o.1.clone());
                    let Some(any) = any.filter(|_| at <= self.order.len()) else {
                        return self.give_up();
                    };
                    self.order.insert(at, (0, any));
                    moved = true;
                }
                Change::Remove(at) if at < self.order.len() && self.order.len() > 1 => {
                    let (id, full_key) = self.order.remove(at);
                    if id != 0 {
                        taken.insert(full_key, id);
                    }
                    moved = true;
                }
                Change::Update(at) if at < self.order.len() => {
                    let (id, full_key) = &mut self.order[at];
                    if *id != 0 {
                        taken.insert(full_key.clone(), std::mem::take(id));
                    }
                }
                _ => return self.give_up(),
            }
        }
        if list.len() != self.order.len() {
            return self.give_up();
        }
        // Keys first: nothing may be made before it is sure none is there twice.
        let mut pending: Vec<(usize, (K, usize))> = Vec::new();
        for at in affected(changes) {
            let full_key = (key(&list[at]), 0);
            let there = self.entries.contains_key(&full_key) && !taken.contains_key(&full_key);
            if there || pending.iter().any(|(_, other)| other.0 == full_key.0) {
                return self.give_up();
            }
            pending.push((at, full_key));
        }
        let mut new = FxHashMap::default();
        for (at, full_key) in pending {
            let item = &list[at];
            let old = taken.remove(&full_key).and_then(|_| {
                let (full_key, entry) = self.entries.get_key_value(&full_key)?;
                Self::update_entry(entry, item);
                Some((entry.id, full_key.clone()))
            });
            moved |= old.as_ref().map(|o| o.0) != self.id_before(at, &full_key);
            self.order[at] = old.unwrap_or_else(|| {
                let (id, full_key, slot) = self.add(full_key, item.clone());
                new.insert(id, slot);
                (id, full_key)
            });
        }
        let gone = taken
            .into_keys()
            .filter_map(|full_key| self.entries.remove(&full_key))
            .map(|entry| entry.scope)
            .collect();
        let slots = moved.then(|| {
            self.order
                .iter()
                .map(|&(id, _)| new.remove(&id).unwrap_or_else(|| Slot::keep(id)))
                .collect()
        });
        Some(Followed { slots, gone })
    }

    /// The id that was at `at`, if only the item there changed: the key left
    /// behind at a row to be looked at is the one it had.
    fn id_before(&self, at: usize, full_key: &(K, usize)) -> Option<u64> {
        let had = &self.order.get(at)?.1;
        (had.as_ref() == full_key).then(|| self.entries.get(had).map(|e| e.id))?
    }

    fn update_entry(entry: &Entry<T>, item: &T) {
        if entry.value.with_untracked(|value| value != item) {
            entry.value.set(item.clone());
        }
    }

    fn give_up(&mut self) -> Option<Followed> {
        // The order was partly edited, so it cannot vouch for the tree.
        self.relist = true;
        None
    }
}

/// A list that follows `items`. Each item is matched by its `key`: when the
/// list changes, matching items keep their elements and state and only get a
/// new value through their signal.
///
/// With a [`ListSignal`](crate::ListSignal) the items that did not change are
/// not looked at. A signal of the whole list compares every item instead.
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
    let source = ListSource::new(items);
    fragment(move |cx: &MountCx| {
        let sink = cx.sink();
        let mut rows: Rows<T, K> = Rows {
            entries: FxHashMap::default(),
            order: Vec::new(),
            repeated: false,
            next_id: 0,
            relist: true,
            owner: cx.scope,
            view: Rc::new(move |cx, item| view(cx, item).into_element()),
        };
        let mut seen = None;
        cx.scope.effect(move || {
            let followed = source.read(&mut seen, |list, changes| {
                changes
                    .and_then(|changes| rows.replay(&list, changes, &key))
                    .unwrap_or_else(|| rows.compare(&list, &key))
            });
            // Dispose now, before effects of removed rows get to run.
            for scope in followed.gone {
                scope.dispose();
            }
            if let Some(slots) = followed.slots {
                sink.send(NodeUpdate::Slots(slots));
            }
        });
    })
}
