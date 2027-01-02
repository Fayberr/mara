//! Lists that mount only the rows in view.

mod heights;
mod layout;
mod tree;
mod view;

pub(crate) use heights::{HeightEdit, Heights};
pub(crate) use tree::{VirtualState, VirtualUpdate};
pub use view::{RowAlign, RowsInView};
pub(crate) use view::{Seek, ViewHook, ViewReport, Window, hook};

use crate::element::{Element, IntoElement, Kind};
use crate::list::{Change, ListSource, affected};
use crate::tree::{MountCx, NodeUpdate, Sink, Slot};
use mara_reactive::{Reactive, Scope, Signal, with_owner};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};
use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::{BuildHasher, Hash};
use std::ops::Range;
use std::rc::Rc;

/// What the tree asks of the data behind a list.
pub(crate) trait Rows {
    /// Makes the fragment's children be the rows of `range`.
    fn mount(&mut self, range: Range<usize>) -> Vec<Scope>;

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

enum Undo<K> {
    Insert(usize),
    Remove(usize, u64, Option<K>),
    /// The key was taken from an item whose key may change.
    Take(usize, u64, K),
}

impl<K> Undo<K> {
    /// The key that is no longer in the list, and the row it stood for.
    fn taken(&self) -> Option<(&K, u64)> {
        match self {
            Self::Insert(_) => None,
            Self::Remove(_, id, key) => Some((key.as_ref()?, *id)),
            Self::Take(_, id, key) => Some((key, *id)),
        }
    }
}

fn hash_of(key: &impl Hash) -> u64 {
    FxBuildHasher.hash_one(key)
}

struct Source<T, K> {
    data: Rc<ListSource<T>>,
    snapshot: Option<Vec<T>>,
    /// The key and row id of each item.
    keys: Vec<Option<K>>,
    /// The hashes of all keys, if no two are the same. Such keys can follow edits without
    /// comparing the rest of the list. Two keys with one hash count as repeated, which
    /// costs time and nothing else.
    unique: Option<FxHashSet<u64>>,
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
    fn reset(&mut self, gone: &mut Vec<Scope>) {
        gone.extend(self.mounted.drain().map(|(_, row)| row.scope));
        self.keys.clear();
        self.ids.clear();
        self.fresh.clear();
    }

    /// Gives every item an id, keeping those of items that were there before.
    ///
    /// Most changes add or remove at one place, so the unchanged head and tail
    /// are matched by comparing alone and only what is between is looked up.
    fn compare(&mut self, items: &[T], key: &dyn Fn(&T) -> K, gone: &mut Vec<Scope>) -> bool {
        // Nothing to compare with: none of them is news.
        let first = self.ids.is_empty();
        let old_keys = std::mem::take(&mut self.keys);
        let keys: Vec<Option<K>> = items.iter().map(|item| Some(key(item))).collect();
        let old_ids = std::mem::take(&mut self.ids);
        let most = keys.len().min(old_keys.len());
        let head = (0..most)
            .take_while(|&i| keys[i] == old_keys[i])
            .count();
        let tail = (0..most - head)
            .take_while(|&i| {
                keys[keys.len() - 1 - i] == old_keys[old_keys.len() - 1 - i]
            })
            .count();

        // Repeated keys are matched in order.
        let mut between: FxHashMap<&K, VecDeque<u64>> = FxHashMap::default();
        for i in head..old_keys.len() - tail {
            if let Some(key) = &old_keys[i] {
                between.entry(key).or_default().push_back(old_ids[i]);
            }
        }
        let mut ids = Vec::with_capacity(keys.len());
        ids.extend_from_slice(&old_ids[..head]);
        self.fresh.clear();
        for key in keys[head..keys.len() - tail].iter().flatten() {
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
                gone.push(row.scope);
            }
        }
        for (&id, item) in ids.iter().zip(items) {
            self.update_row(id, item);
        }
        self.unique = self
            .data
            .logs_changes()
            .then(|| keys.iter().flatten().map(hash_of).collect::<FxHashSet<_>>())
            .filter(|unique| unique.len() == keys.len());
        self.keys = keys;
        let reordered = old_ids != ids;
        self.ids = ids;
        reordered
    }

    fn update_row(&self, id: u64, item: &T) {
        if let Some(row) = self.mounted.get(&id)
            && row.value.with_untracked(|value| value != item)
        {
            row.value.set(item.clone());
        }
    }

    /// Check new keys against the old ones before assigning any row identities.
    /// On a duplicate, put the original order back and use the full matcher.
    fn replay(
        &mut self,
        items: &[T],
        changes: &[Change],
        key: &dyn Fn(&T) -> K,
        gone: &mut Vec<Scope>,
    ) -> Option<Vec<HeightEdit>> {
        if changes.is_empty() {
            return Some(Vec::new());
        }
        if let [Change::Update(at)] = changes
            && self.keys[*at] == Some(key(&items[*at]))
        {
            self.update_row(self.ids[*at], &items[*at]);
            return Some(Vec::new());
        }
        let unique = self.unique.as_mut()?;
        let first = self.ids.is_empty();
        let mut edits = Vec::new();
        let mut undo = Vec::new();
        for &change in changes {
            match change {
                Change::Insert(index) => {
                    self.ids.insert(index, 0);
                    self.keys.insert(index, None);
                    undo.push(Undo::Insert(index));
                    edits.push(HeightEdit::Insert(index));
                }
                Change::Remove(index) => {
                    let id = self.ids.remove(index);
                    let key = self.keys.remove(index);
                    undo.push(Undo::Remove(index, id, key));
                    edits.push(HeightEdit::Remove(index));
                }
                Change::Update(_) => {}
            }
        }
        let dirty = affected(changes);
        for &index in &dirty {
            if let Some(key) = self.keys[index].take() {
                undo.push(Undo::Take(index, self.ids[index], key));
            }
        }
        let mut taken: FxHashMap<&K, u64> = undo.iter().filter_map(Undo::taken).collect();
        let pending: FxHashMap<K, usize> = dirty
            .iter()
            .map(|&index| (key(&items[index]), index))
            .collect();
        let hashes: FxHashSet<u64> = pending.keys().map(hash_of).collect();
        if hashes.len() != dirty.len()
            || pending
                .keys()
                .any(|key| unique.contains(&hash_of(key)) && !taken.contains_key(key))
        {
            for edit in undo.into_iter().rev() {
                match edit {
                    Undo::Insert(index) => {
                        self.ids.remove(index);
                        self.keys.remove(index);
                    }
                    Undo::Remove(index, id, key) => {
                        self.ids.insert(index, id);
                        self.keys.insert(index, key);
                    }
                    Undo::Take(index, _, key) => self.keys[index] = Some(key),
                }
            }
            return None;
        }
        for key in taken.keys() {
            unique.remove(&hash_of(key));
        }
        for (key, index) in pending {
            let id = taken.remove(&key).unwrap_or_else(|| {
                self.next += 1;
                if !first {
                    self.fresh.insert(self.next);
                }
                self.next
            });
            if self.ids[index] != id {
                edits.push(HeightEdit::Set(index, id));
            }
            self.ids[index] = id;
            unique.insert(hash_of(&key));
            self.keys[index] = Some(key);
            if let Some(row) = self.mounted.get(&id)
                && row.value.with_untracked(|value| value != &items[index])
            {
                row.value.set(items[index].clone());
            }
        }
        for id in taken.into_values() {
            if let Some(row) = self.mounted.remove(&id) {
                gone.push(row.scope);
            }
            edits.push(HeightEdit::Forget(id));
        }
        Some(edits)
    }

    /// The scope, item signal and view of a new row.
    fn row(&self, index: usize) -> Option<(Scope, Signal<T>, Probe)> {
        let item = match &self.snapshot {
            Some(items) => items.get(index).cloned(),
            None => self.data.item(index),
        }?;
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
        self.keys.get(index)?.as_ref().map(|key| key as &dyn Any)
    }

    fn probe(&mut self, index: usize) -> Option<(Scope, Probe)> {
        self.row(index).map(|(scope, _, build)| (scope, build))
    }

    fn mount(&mut self, range: Range<usize>) -> Vec<Scope> {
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
        self.fresh.clear();
        self.sink.send(NodeUpdate::Slots(slots));
        old.into_values().map(|row| row.scope).collect()
    }
}

/// A scrolling list that only mounts the rows in view, for any number of items.
///
/// Rows may have different heights: `estimated_height` is used until a row has
/// been measured. Items are matched by `key`, and the rows on screen stay where
/// they are when items are added or removed above them. State inside a row is
/// lost when it scrolls far out of view, so keep what matters in the items.
///
/// With `overflow_x(Overflow::Scroll)` it also scrolls sideways: each row then
/// has its own width, as far as the widest mounted one.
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
    let data = Rc::new(ListSource::new(items));
    let reset: Rc<RefCell<Option<ResetCheck>>> = Rc::default();
    let check = reset.clone();
    let mut rows = Element::new(Kind::Fragment);
    rows.inits.push(Box::new(move |cx: &MountCx| {
        let sink = cx.sink();
        let owner = cx.scope;
        let source = Rc::new(RefCell::new(Source::<T, K> {
            data: data.clone(),
            snapshot: None,
            keys: Vec::new(),
            unique: None,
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
        let mut seen = None;
        owner.effect(move || {
            // Read before the items, so that both changing at once is one run.
            let reset = check.borrow_mut().as_mut().is_some_and(|check| check());
            let mut gone = Vec::new();
            data.read(&mut seen, |items, changes| {
                let mut source = source.borrow_mut();
                let edits = if reset {
                    source.reset(&mut gone);
                    sink.send(NodeUpdate::Virtual(VirtualUpdate::Reset));
                    None
                } else {
                    changes.and_then(|changes| source.replay(&items, changes, &key, &mut gone))
                };
                match edits {
                    Some(edits) if edits.is_empty() => {}
                    Some(edits) => sink.send(NodeUpdate::Virtual(VirtualUpdate::Edit(edits))),
                    None => {
                        if source.compare(&items, &key, &mut gone) {
                            sink.send(NodeUpdate::Virtual(VirtualUpdate::Rows(source.ids.clone())));
                        }
                    }
                }
                if let std::borrow::Cow::Owned(items) = items {
                    source.snapshot = Some(items);
                }
            });
            // A cleanup can write the same list, just as a row view can.
            for scope in gone {
                scope.dispose();
            }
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
