//! The nodes of a tree and the rows that are in view of them.

use mara_reactive::{Scope, Signal, untrack};
use mara_ui::{ListExt, ListSignal};
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;

/// No node.
const NONE: u32 = u32::MAX;

/// Where a dragged node goes, seen from the node it is dropped on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropPlace {
    /// As the sibling above it.
    Before,
    /// As its last child.
    Into,
    /// As the sibling below it.
    After,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Children {
    /// The node has the children it has.
    Here,
    /// It has children that nobody asked for yet.
    Later,
    /// They were asked for.
    Coming,
}

pub(super) struct Node<T> {
    /// `None` while the slot is free.
    item: Option<T>,
    parent: u32,
    children: Vec<u32>,
    pending: Children,
    open: bool,
    /// Tells this node apart from whatever had the slot before.
    born: u64,
    /// Raised when the item changes, so that its row is read again.
    revision: u32,
}

/// One row as it is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Shown {
    pub born: u64,
    pub slot: u32,
    /// The row that stands for children on their way, below node `slot`.
    pub waiting: bool,
    pub depth: u16,
    pub open: bool,
    pub branch: bool,
    /// Place among the siblings, from 1, and how many there are.
    pub position: u32,
    pub siblings: u32,
    pub(super) revision: u32,
}

struct Store<T, K> {
    key: Rc<dyn Fn(&T) -> K>,
    nodes: Vec<Node<T>>,
    free: Vec<u32>,
    roots: Vec<u32>,
    slots: HashMap<K, u32>,
    born: u64,
    /// Whether the rows are behind the nodes.
    stale: bool,
}

impl<T, K: Clone + Hash + Eq> Store<T, K> {
    fn slot(&self, key: &K) -> Option<u32> {
        self.slots.get(key).copied()
    }

    fn node(&self, slot: u32) -> Option<&Node<T>> {
        self.nodes.get(slot as usize).filter(|n| n.item.is_some())
    }

    fn node_mut(&mut self, slot: u32) -> Option<&mut Node<T>> {
        self.nodes
            .get_mut(slot as usize)
            .filter(|n| n.item.is_some())
    }

    fn key_of(&self, slot: u32) -> Option<K> {
        self.node(slot)
            .and_then(|n| n.item.as_ref())
            .map(|item| (self.key)(item))
    }

    /// The list `slot` is a child in; `NONE` is the list of roots.
    fn siblings(&mut self, parent: u32) -> Option<&mut Vec<u32>> {
        if parent == NONE {
            Some(&mut self.roots)
        } else {
            self.node_mut(parent).map(|n| &mut n.children)
        }
    }

    /// A new node below `parent`, not yet among its children.
    fn make(&mut self, parent: u32, item: T) -> Option<u32> {
        let key = (self.key)(&item);
        if self.slots.contains_key(&key) {
            return None;
        }
        self.born += 1;
        let node = Node {
            item: Some(item),
            parent,
            children: Vec::new(),
            pending: Children::Here,
            open: false,
            born: self.born,
            revision: 0,
        };
        let slot = match self.free.pop() {
            Some(slot) => {
                self.nodes[slot as usize] = node;
                slot
            }
            None => {
                let slot = u32::try_from(self.nodes.len()).ok()?;
                if slot == NONE {
                    return None;
                }
                self.nodes.push(node);
                slot
            }
        };
        self.slots.insert(key, slot);
        Some(slot)
    }

    /// Adds `items` below `parent` and returns how many could be added: a key
    /// that the tree already has is left out.
    fn add(&mut self, parent: u32, items: impl IntoIterator<Item = T>) -> usize {
        let new: Vec<u32> = items
            .into_iter()
            .filter_map(|item| self.make(parent, item))
            .collect();
        let count = new.len();
        if let Some(list) = self.siblings(parent) {
            list.extend(new);
        }
        self.stale |= count > 0;
        count
    }

    /// Frees `slot` and everything below it. The caller takes it out of its
    /// parent's children.
    fn drop_below(&mut self, slot: u32) {
        let mut stack = vec![slot];
        while let Some(slot) = stack.pop() {
            if let Some(key) = self.key_of(slot) {
                self.slots.remove(&key);
            }
            if let Some(node) = self.node_mut(slot) {
                node.item = None;
                stack.append(&mut node.children);
                self.free.push(slot);
            }
        }
    }

    fn drop_children(&mut self, slot: u32) {
        let children = self
            .node_mut(slot)
            .map(|n| std::mem::take(&mut n.children))
            .unwrap_or_default();
        for child in children {
            self.drop_below(child);
        }
    }

    fn detach(&mut self, slot: u32) {
        let Some(parent) = self.node(slot).map(|n| n.parent) else {
            return;
        };
        if let Some(list) = self.siblings(parent) {
            list.retain(|&other| other != slot);
        }
    }

    /// Whether `slot` is `of` or lies below it.
    fn within(&self, mut slot: u32, of: u32) -> bool {
        while slot != NONE {
            if slot == of {
                return true;
            }
            slot = self.node(slot).map_or(NONE, |n| n.parent);
        }
        false
    }

    /// The rows from the top, and the branches whose children are wanted.
    fn rows(&mut self) -> (Vec<Shown>, Vec<K>) {
        let mut rows = Vec::new();
        let mut wanted = Vec::new();
        // Slot, depth, place and siblings; the last one is shown first.
        let push = |stack: &mut Vec<(u32, u16, u32, u32)>, list: &[u32], depth: u16| {
            let count = u32::try_from(list.len()).unwrap_or(u32::MAX);
            for (at, &slot) in list.iter().enumerate().rev() {
                stack.push((slot, depth, at as u32 + 1, count));
            }
        };
        let mut stack = Vec::new();
        push(&mut stack, &self.roots, 0);
        while let Some((slot, depth, position, siblings)) = stack.pop() {
            let Some(node) = self.nodes.get_mut(slot as usize) else {
                continue;
            };
            let branch = node.pending != Children::Here || !node.children.is_empty();
            let open = node.open && branch;
            rows.push(Shown {
                born: node.born,
                slot,
                waiting: false,
                depth,
                open,
                branch,
                position,
                siblings,
                revision: node.revision,
            });
            if !open {
                continue;
            }
            if node.pending == Children::Here {
                push(&mut stack, &node.children, depth.saturating_add(1));
                continue;
            }
            rows.push(Shown {
                born: node.born,
                slot,
                waiting: true,
                depth: depth.saturating_add(1),
                open: false,
                branch: false,
                position: 1,
                siblings: 1,
                revision: 0,
            });
            if node.pending == Children::Later {
                node.pending = Children::Coming;
                if let Some(item) = &node.item {
                    wanted.push((self.key)(item));
                }
            }
        }
        (rows, wanted)
    }
}

/// The nodes of a [`tree`](crate::tree): items with a key, each a root or the
/// child of another, and which of them are open. Made by [`tree_data`].
///
/// It is a handle, cheap to copy. Changing it updates the tree that shows it;
/// an item whose key is already there is not added again.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::{DropPlace, tree_data};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let files = tree_data(cx, |name: &&str| *name);
/// files.add(None, "src");
/// files.add(Some(&"src"), "main.rs");
/// files.add_later(None, "target");
/// files.open(&"src");
/// assert_eq!(files.children(Some(&"src")), ["main.rs"]);
/// files.move_to(&"main.rs", &"target", DropPlace::Before);
/// assert_eq!(files.children(None), ["src", "main.rs", "target"]);
/// # });
/// ```
pub struct TreeData<T, K> {
    store: Signal<Store<T, K>>,
    pub(super) shown: ListSignal<Shown>,
    /// Raised by every change.
    version: Signal<u64>,
    /// Branches that were opened and wait for their children.
    pub(super) wanted: Signal<Vec<K>>,
}

impl<T, K> Clone for TreeData<T, K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T, K> Copy for TreeData<T, K> {}

impl<T, K> std::fmt::Debug for TreeData<T, K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TreeData").finish_non_exhaustive()
    }
}

/// An empty tree owned by `cx`, whose items are told apart by `key`.
pub fn tree_data<T: Clone + 'static, K: Clone + Hash + Eq + 'static>(
    cx: Scope,
    key: impl Fn(&T) -> K + 'static,
) -> TreeData<T, K> {
    let data = TreeData {
        store: cx.signal(Store {
            key: Rc::new(key) as Rc<dyn Fn(&T) -> K>,
            nodes: Vec::new(),
            free: Vec::new(),
            roots: Vec::new(),
            slots: HashMap::new(),
            born: 0,
            stale: false,
        }),
        shown: cx.list_signal(Vec::new()),
        version: cx.signal(0),
        wanted: cx.signal(Vec::new()),
    };
    let version = data.version;
    cx.effect(move || {
        version.get();
        data.sync();
    });
    data
}

impl<T: Clone + 'static, K: Clone + Hash + Eq + 'static> TreeData<T, K> {
    /// Brings the rows up to date. Changes do this by themselves before the
    /// next frame; the keyboard needs it at once.
    pub(super) fn sync(self) {
        if !self.store.with_untracked(|s| s.stale) {
            return;
        }
        let mut found = None;
        self.store.update(|s| {
            s.stale = false;
            found = Some(s.rows());
        });
        let Some((rows, wanted)) = found else {
            return;
        };
        self.shown.set(rows);
        if !wanted.is_empty() {
            self.wanted.update(|w| w.extend(wanted));
        }
    }

    fn change<R: Default>(self, change: impl FnOnce(&mut Store<T, K>) -> R) -> R {
        let mut out = R::default();
        let mut stale = false;
        self.store.update(|s| {
            out = change(s);
            stale = s.stale;
        });
        if stale {
            self.version.update(|v| *v = v.wrapping_add(1));
        }
        out
    }

    fn read<R>(self, read: impl FnOnce(&Store<T, K>) -> R) -> R {
        self.version.get();
        self.store.with_untracked(read)
    }

    /// Changes the node `key` names; `false` if there is none.
    fn change_node(self, key: &K, change: impl FnOnce(&mut Store<T, K>, u32) -> bool) -> bool {
        self.change(|s| s.slot(key).is_some_and(|slot| change(s, slot)))
    }

    /// Adds `item` as the last child of `parent`, or as the last root. `false`
    /// if the tree has its key already or does not have `parent`.
    pub fn add(self, parent: Option<&K>, item: T) -> bool {
        self.extend(parent, [item]) == 1
    }

    /// Adds many items at once, far cheaper than one by one. Returns how many
    /// were added.
    pub fn extend(self, parent: Option<&K>, items: impl IntoIterator<Item = T>) -> usize {
        self.change(|s| {
            let parent = match parent {
                None => NONE,
                Some(key) => match s.slot(key) {
                    Some(slot) => slot,
                    None => return 0,
                },
            };
            s.add(parent, items)
        })
    }

    /// Like [`add`](Self::add), for a node that has children which are not
    /// loaded yet. When it is first opened the tree shows a waiting row and
    /// calls its `on_load`, which answers with [`load`](Self::load).
    pub fn add_later(self, parent: Option<&K>, item: T) -> bool {
        let key = self.store.with_untracked(|s| (s.key)(&item));
        self.add(parent, item) && self.load_later(&key)
    }

    /// Says that the children of `key` are to be loaded when it is next open,
    /// and forgets those it has.
    pub fn load_later(self, key: &K) -> bool {
        self.change_node(key, |s, slot| {
            s.drop_children(slot);
            if let Some(node) = s.node_mut(slot) {
                node.pending = Children::Later;
                node.open = false;
            }
            s.stale = true;
            true
        })
    }

    /// Gives `key` its children, replacing any it had. An empty list means it
    /// has none.
    pub fn load(self, key: &K, items: impl IntoIterator<Item = T>) -> bool {
        self.change_node(key, |s, slot| {
            s.drop_children(slot);
            if let Some(node) = s.node_mut(slot) {
                node.pending = Children::Here;
            }
            s.add(slot, items);
            s.stale = true;
            true
        })
    }

    /// Takes out a node and everything below it.
    pub fn remove(self, key: &K) -> bool {
        self.change_node(key, |s, slot| {
            s.detach(slot);
            s.drop_below(slot);
            s.stale = true;
            true
        })
    }

    /// Takes out all nodes.
    pub fn clear(self) {
        self.change(|s| {
            s.nodes.clear();
            s.free.clear();
            s.roots.clear();
            s.slots.clear();
            s.stale = true;
        });
    }

    /// Changes an item in place. Its key has to stay the same.
    pub fn update(self, key: &K, change: impl FnOnce(&mut T)) -> bool {
        let mut row = None;
        self.store.update(|s| {
            let Some(node) = s.slot(key).and_then(|slot| s.node_mut(slot)) else {
                return;
            };
            if let Some(item) = node.item.as_mut() {
                change(item);
                node.revision = node.revision.wrapping_add(1);
                row = Some((node.born, node.revision));
            }
        });
        let Some((born, revision)) = row else {
            return false;
        };
        // Only this row is read again.
        let at = self
            .shown
            .with_untracked(|rows| rows.iter().position(|r| r.born == born && !r.waiting));
        if let Some(at) = at {
            self.shown.update_at(at, |r| r.revision = revision);
        }
        self.version.update(|v| *v = v.wrapping_add(1));
        true
    }

    /// Moves a node, with all below it, before, after or into `target`.
    /// `false` if either is missing or `target` lies inside the node.
    pub fn move_to(self, key: &K, target: &K, place: DropPlace) -> bool {
        self.change_node(key, |s, slot| {
            let Some(to) = s.slot(target) else {
                return false;
            };
            if s.within(to, slot) {
                return false;
            }
            let parent = match place {
                DropPlace::Into => to,
                _ => s.node(to).map_or(NONE, |n| n.parent),
            };
            s.detach(slot);
            if let Some(list) = s.siblings(parent) {
                let at = match place {
                    DropPlace::Into => list.len(),
                    DropPlace::Before => list.iter().position(|&o| o == to).unwrap_or(list.len()),
                    DropPlace::After => list
                        .iter()
                        .position(|&o| o == to)
                        .map_or(list.len(), |i| i + 1),
                };
                list.insert(at, slot);
            }
            if let Some(node) = s.node_mut(slot) {
                node.parent = parent;
            }
            s.stale = true;
            true
        })
    }

    /// Opens or closes a node.
    pub fn set_open(self, key: &K, open: bool) -> bool {
        self.change_node(key, |s, slot| {
            let Some(node) = s.node_mut(slot) else {
                return false;
            };
            if node.open != open {
                node.open = open;
                s.stale = true;
            }
            true
        })
    }

    pub fn open(self, key: &K) -> bool {
        self.set_open(key, true)
    }

    pub fn close(self, key: &K) -> bool {
        self.set_open(key, false)
    }

    /// Opens every node above `key`, so that it has a row.
    pub fn reveal(self, key: &K) -> bool {
        self.change_node(key, |s, slot| {
            let mut above = s.node(slot).map_or(NONE, |n| n.parent);
            while above != NONE {
                let Some(node) = s.node_mut(above) else {
                    break;
                };
                let parent = node.parent;
                if !node.open {
                    node.open = true;
                    s.stale = true;
                }
                above = parent;
            }
            true
        })
    }

    /// Whether a node is open. Reactive.
    pub fn is_open(self, key: &K) -> bool {
        self.read(|s| {
            s.slot(key)
                .and_then(|slot| s.node(slot))
                .is_some_and(|n| n.open)
        })
    }

    /// A copy of a node's item. Reactive.
    pub fn get(self, key: &K) -> Option<T> {
        self.read(|s| {
            s.slot(key)
                .and_then(|slot| s.node(slot))
                .and_then(|n| n.item.clone())
        })
    }

    /// The key of the node `key` is a child of; `None` for a root. Reactive.
    pub fn parent(self, key: &K) -> Option<K> {
        self.read(|s| {
            let parent = s.node(s.slot(key)?)?.parent;
            s.key_of(parent)
        })
    }

    /// The keys of a node's loaded children, or of the roots. Reactive.
    pub fn children(self, parent: Option<&K>) -> Vec<K> {
        self.read(|s| {
            let list = match parent {
                None => Some(&s.roots),
                Some(key) => s
                    .slot(key)
                    .and_then(|slot| s.node(slot))
                    .map(|n| &n.children),
            };
            list.into_iter()
                .flatten()
                .filter_map(|&slot| s.key_of(slot))
                .collect()
        })
    }

    /// The number of nodes, shown or not. Reactive.
    pub fn len(self) -> usize {
        self.read(|s| s.slots.len())
    }

    /// Whether there are no nodes. Reactive.
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// The item in `slot`, for the row that shows it.
    pub(super) fn item(self, slot: u32) -> Option<T> {
        self.store
            .with_untracked(|s| s.node(slot).and_then(|n| n.item.clone()))
    }

    pub(super) fn key(self, slot: u32) -> Option<K> {
        self.store.with_untracked(|s| s.key_of(slot))
    }

    /// Reads one item without copying it.
    pub(super) fn with_item<R>(self, slot: u32, read: impl FnOnce(&T) -> R) -> Option<R> {
        self.store
            .with_untracked(|s| s.node(slot).and_then(|n| n.item.as_ref()).map(read))
    }

    /// The keys of the nodes above the one `key` names, the root first.
    pub(super) fn above(self, key: &K) -> Vec<K> {
        self.store.with_untracked(|s| {
            let mut out = Vec::new();
            let mut at = s
                .slot(key)
                .and_then(|slot| s.node(slot))
                .map_or(NONE, |n| n.parent);
            while at != NONE {
                out.extend(s.key_of(at));
                at = s.node(at).map_or(NONE, |n| n.parent);
            }
            out.reverse();
            out
        })
    }

    /// Whether the node `key` is `of` or lies below it.
    pub(super) fn within(self, key: &K, of: &K) -> bool {
        self.store.with_untracked(|s| {
            s.slot(key)
                .zip(s.slot(of))
                .is_some_and(|(a, b)| s.within(a, b))
        })
    }

    /// [`children`](Self::children) without subscribing.
    pub(super) fn children_now(self, parent: Option<&K>) -> Vec<K> {
        untrack(|| self.children(parent))
    }

    /// Whether the node has children to show and is not showing them.
    pub(super) fn closed_branch(self, key: &K) -> bool {
        self.store.with_untracked(|s| {
            s.slot(key)
                .and_then(|slot| s.node(slot))
                .is_some_and(|n| !n.open && (n.pending != Children::Here || !n.children.is_empty()))
        })
    }
}
