//! Lists that mount only the rows in view.

mod heights;
mod layout;
mod tree;
mod view;

pub(crate) use heights::Heights;
pub(crate) use tree::{VirtualState, VirtualUpdate};
pub use view::{RowAlign, RowsInView};
pub(crate) use view::{ViewHook, ViewReport, hook};

use crate::element::{Element, IntoElement, Kind};
use crate::tree::{MountCx, NodeUpdate, Sink, Slot};
use mara_reactive::{Reactive, Scope, Signal, untrack, with_owner};
use rustc_hash::{FxHashMap, FxHashSet};
use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::Hash;
use std::ops::Range;
use std::rc::Rc;

/// What the tree asks of the data behind a list.
pub(crate) trait Rows {
    /// Makes the fragment's children be the rows of `range`.
    fn mount(&mut self, range: Range<usize>);

    /// The view of a row that is not mounted, for reading it: the caller mounts
    /// what the closure returns and disposes the scope afterwards.
    fn probe(&mut self, index: usize) -> Option<(Scope, Probe)>;

    /// The key of an item.
    fn key(&self, index: usize) -> Option<&dyn Any>;
}

pub(crate) type Probe = Box<dyn FnOnce() -> Element>;

struct Mounted<T> {
    scope: Scope,
    value: Signal<T>,
}

type View<T> = Rc<dyn Fn(Scope, Signal<T>) -> Element>;

/// Returns whether the list shows something else than before, see
/// [`Element::reset_on`].
pub(crate) type ResetCheck = Box<dyn FnMut() -> bool>;

/// What a virtual list element carries until it is mounted.
pub(crate) struct VirtualSpec {
    pub estimate: f32,
    pub reset: Rc<RefCell<Option<ResetCheck>>>,
    pub seen: Option<ViewHook>,
}

struct Source<T, K> {
    items: Vec<T>,
    /// The key and row id of each item.
    keys: Vec<K>,
    ids: Vec<u64>,
    next: u64,
    mounted: FxHashMap<u64, Mounted<T>>,
    /// Added by the latest change: these may animate in.
    fresh: FxHashSet<u64>,
    owner: Scope,
    view: View<T>,
    sink: Sink,
}

impl<T: Clone + PartialEq + 'static, K: Hash + Eq + 'static> Source<T, K> {
    /// Forgets every row, so that the next items are all new.
    fn reset(&mut self) {
        for row in std::mem::take(&mut self.mounted).into_values() {
            row.scope.dispose();
        }
        self.keys.clear();
        self.ids.clear();
        self.fresh.clear();
    }

    /// Gives every item an id, keeping those of items that were there before.
    ///
    /// Most changes add or remove at one place, so the unchanged head and tail
    /// are matched by comparing alone and only what is between is looked up.
    fn update(&mut self, items: Vec<T>, key: &dyn Fn(&T) -> K) {
        // Nothing to compare with: none of them is news.
        let first = self.ids.is_empty();
        let keys: Vec<K> = items.iter().map(key).collect();
        let old_keys = std::mem::take(&mut self.keys);
        let old_ids = std::mem::take(&mut self.ids);
        let most = keys.len().min(old_keys.len());
        let head = (0..most).take_while(|&i| keys[i] == old_keys[i]).count();
        let tail = (0..most - head)
            .take_while(|&i| keys[keys.len() - 1 - i] == old_keys[old_keys.len() - 1 - i])
            .count();

        // Repeated keys are matched in order.
        let mut between: FxHashMap<&K, VecDeque<u64>> = FxHashMap::default();
        for i in head..old_keys.len() - tail {
            between
                .entry(&old_keys[i])
                .or_default()
                .push_back(old_ids[i]);
        }
        let mut ids = Vec::with_capacity(keys.len());
        ids.extend_from_slice(&old_ids[..head]);
        self.fresh.clear();
        for key in &keys[head..keys.len() - tail] {
            let id = match between.get_mut(key).and_then(VecDeque::pop_front) {
                Some(id) => id,
                None => {
                    self.next += 1;
                    if !first {
                        self.fresh.insert(self.next);
                    }
                    self.next
                }
            };
            ids.push(id);
        }
        ids.extend_from_slice(&old_ids[old_ids.len() - tail..]);

        // Dispose now, before effects of removed rows get to run.
        for id in between.values().flatten() {
            if let Some(row) = self.mounted.remove(id) {
                row.scope.dispose();
            }
        }
        for (&id, item) in ids.iter().zip(&items) {
            if let Some(row) = self.mounted.get(&id)
                && row.value.with_untracked(|v| v != item)
            {
                row.value.set(item.clone());
            }
        }
        self.items = items;
        self.keys = keys;
        self.ids = ids;
    }
}

impl<T: Clone + PartialEq + 'static, K: Hash + Eq + 'static> Source<T, K> {
    /// The scope, item signal and view of a new row.
    fn row(&self, index: usize) -> Option<(Scope, Signal<T>, Probe)> {
        let item = self.items.get(index)?.clone();
        let scope = self.owner.child_scope();
        let value = scope.signal(item);
        let view = self.view.clone();
        let build = Box::new(move || {
            // One box per row, whatever the view returns.
            crate::views::column().child(with_owner(scope, || view(scope, value)))
        });
        Some((scope, value, build))
    }
}

impl<T: Clone + PartialEq + 'static, K: Hash + Eq + 'static> Rows for Source<T, K> {
    fn key(&self, index: usize) -> Option<&dyn Any> {
        self.keys.get(index).map(|key| key as &dyn Any)
    }

    fn probe(&mut self, index: usize) -> Option<(Scope, Probe)> {
        self.row(index).map(|(scope, _, build)| (scope, build))
    }

    fn mount(&mut self, range: Range<usize>) {
        let range = range.start.min(self.ids.len())..range.end.min(self.ids.len());
        let mut old = std::mem::take(&mut self.mounted);
        let mut slots = Vec::with_capacity(range.len());
        for index in range {
            let id = self.ids[index];
            if let Some(row) = old.remove(&id) {
                slots.push(Slot::keep(id));
                self.mounted.insert(id, row);
                continue;
            }
            let Some((scope, value, build)) = self.row(index) else {
                continue;
            };
            let mut slot = Slot::new(id, id, scope, build);
            if let Some(new) = &mut slot.new {
                new.quiet = !self.fresh.contains(&id);
            }
            slots.push(slot);
            self.mounted.insert(id, Mounted { scope, value });
        }
        for row in old.into_values() {
            row.scope.dispose();
        }
        self.fresh.clear();
        self.sink.send(NodeUpdate::Slots(slots));
    }
}

/// A scrolling list that only mounts the rows in view, for any number of items.
///
/// Rows may have different heights: `estimated_height` is used until a row has
/// been measured. Items are matched by `key`, and the rows on screen stay where
/// they are when items are added or removed above them. State inside a row is
/// lost when it scrolls far out of view, so keep what matters in the items.
///
/// The list needs a bounded height, from `height` or `grow`. `padding` is
/// inside the scrolled content, so rows scroll under the top and bottom of it.
/// Use [`reset_on`](Element::reset_on) when the items start to mean something
/// else, such as another conversation.
///
/// ```
/// use mara_reactive::{Scope, Signal};
/// use mara_ui::prelude::*;
///
/// fn row_view(_cx: Scope, name: Signal<String>) -> Element {
///     row().padding(8.0).child(text_rx(name))
/// }
///
/// fn contacts(cx: Scope) -> Element {
///     let names = cx.signal((0..100_000).map(|i| format!("Contact {i}")).collect::<Vec<_>>());
///     virtual_list(names, 34.0, |name| name.clone(), row_view).grow(1.0)
/// }
/// # let ui = Ui::new(contacts, UiConfig::default());
/// ```
pub fn virtual_list<T, K, E>(
    items: impl Reactive<Vec<T>>,
    estimated_height: f32,
    key: impl Fn(&T) -> K + 'static,
    view: impl Fn(Scope, Signal<T>) -> E + 'static,
) -> Element
where
    T: Clone + PartialEq + 'static,
    K: Hash + Eq + 'static,
    E: IntoElement + 'static,
{
    let reset: Rc<RefCell<Option<ResetCheck>>> = Rc::default();
    let check = reset.clone();
    let mut rows = Element::new(Kind::Fragment);
    rows.inits.push(Box::new(move |cx: &MountCx| {
        let sink = cx.sink();
        let owner = cx.scope;
        let source = Rc::new(RefCell::new(Source::<T, K> {
            items: Vec::new(),
            keys: Vec::new(),
            ids: Vec::new(),
            next: 0,
            mounted: FxHashMap::default(),
            fresh: FxHashSet::default(),
            owner,
            view: Rc::new(move |cx, item| view(cx, item).into_element()),
            sink: sink.clone(),
        }));
        let attached: Rc<RefCell<dyn Rows>> = source.clone();
        sink.send(NodeUpdate::Virtual(VirtualUpdate::Attach(attached)));
        owner.effect(move || {
            // Read before the items, so that both changing at once is one run.
            let reset = check.borrow_mut().as_mut().is_some_and(|check| check());
            let list = items.get();
            untrack(|| {
                let mut source = source.borrow_mut();
                if reset {
                    source.reset();
                    sink.send(NodeUpdate::Virtual(VirtualUpdate::Reset));
                }
                source.update(list, &key);
                let ids = source.ids.clone();
                sink.send(NodeUpdate::Virtual(VirtualUpdate::Rows(ids)));
            });
        });
    }));
    let mut list = Element::new(Kind::VirtualList(Box::new(VirtualSpec {
        estimate: estimated_height,
        reset,
        seen: None,
    })));
    list.children.push(rows);
    list
}
