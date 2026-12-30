//! Selection and keyboard for rows of equal height, shared by table and tree:
//! which row the keyboard is on, what is selected, and where a range starts.

use crate::table::SelectMode;
use mara_reactive::{Scope, Signal, untrack};
use mara_types::{Key, Point, PointerButton};
use mara_ui::{Event, FocusExt, FocusHandle, NodeRef, ScrollHandle};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::Hash;
use std::rc::Rc;

/// Names the row at a position, if it stands for something.
pub(crate) type KeyAt<'a, K> = dyn Fn(usize) -> Option<K> + 'a;

/// The rows as they are now, by position.
pub(crate) trait RowKeys<K> {
    /// Calls `with` with the number of rows and a way to name each of them.
    /// Reading is not reactive.
    fn with_keys(&self, with: &mut dyn FnMut(usize, &KeyAt<'_, K>));
}

pub(crate) type Run<A> = Rc<RefCell<Option<Box<dyn FnMut(A)>>>>;

/// Calls the app's callback, if it gave one.
pub(crate) fn run<A>(run: &Run<A>, argument: A) {
    if let Some(run) = run.borrow_mut().as_mut() {
        run(argument);
    }
}

pub(crate) struct Cursor<K> {
    source: Box<dyn RowKeys<K>>,
    pub mode: SelectMode,
    pub selection: Signal<HashSet<K>>,
    /// The row the keyboard is on.
    pub cursor: Signal<Option<K>>,
    /// Its row element, for screen readers.
    pub reported: Signal<Option<NodeRef>>,
    /// Where the cursor's row was last seen, to find it again at once.
    hint: Cell<usize>,
    /// Where a range starts.
    anchor: RefCell<Option<K>>,
    /// Whether the list has the focus.
    pub focused: Signal<bool>,
    pub list: FocusHandle,
    pub scroll: ScrollHandle,
    pub height: f32,
    on_activate: Run<K>,
}

impl<K: Clone + Hash + Eq + 'static> Cursor<K> {
    pub fn new(
        cx: Scope,
        source: impl RowKeys<K> + 'static,
        mode: SelectMode,
        selection: Signal<HashSet<K>>,
        scroll: ScrollHandle,
        height: f32,
        on_activate: Run<K>,
    ) -> Self {
        Self {
            source: Box::new(source),
            mode,
            selection,
            cursor: cx.signal(None),
            reported: cx.signal(None),
            hint: Cell::new(0),
            anchor: RefCell::new(None),
            focused: cx.signal(false),
            list: cx.focus_handle(),
            scroll,
            height,
            on_activate,
        }
    }

    pub fn count(&self) -> usize {
        let mut count = 0;
        self.source.with_keys(&mut |len, _| count = len);
        count
    }

    pub fn key_at(&self, index: usize) -> Option<K> {
        let mut found = None;
        self.source.with_keys(&mut |_, key| found = key(index));
        found
    }

    /// Where the row with `key` is now, looking outward from `near`: at once
    /// unless the list was resorted or much was added above it.
    pub fn index_of(&self, key: &K, near: usize) -> Option<usize> {
        let mut found = None;
        self.source.with_keys(&mut |len, key_at| {
            let is = |i: usize| key_at(i).is_some_and(|other| other == *key);
            let near = near.min(len.saturating_sub(1));
            found = (0..len).find_map(|d| {
                let down = near + d;
                if down < len && is(down) {
                    return Some(down);
                }
                near.checked_sub(d).filter(|&up| is(up))
            });
        });
        found
    }

    /// The row the keyboard is on, if it is still there.
    pub fn at(&self) -> Option<usize> {
        untrack(|| self.cursor.get()).and_then(|key| self.index_of(&key, self.hint.get()))
    }

    pub fn select(&self, keys: HashSet<K>) {
        if self.selection.with_untracked(|now| *now != keys) {
            self.selection.set(keys);
        }
    }

    fn keys_between(&self, first: usize, last: usize) -> HashSet<K> {
        let mut keys = HashSet::new();
        self.source.with_keys(&mut |len, key_at| {
            keys = (first..len.min(last.saturating_add(1)))
                .filter_map(key_at)
                .collect();
        });
        keys
    }

    /// Selects from the anchor to row `index`.
    fn select_range(&self, index: usize) {
        let anchor = self.anchor.borrow().clone();
        let from = anchor
            .and_then(|key| self.index_of(&key, index))
            .unwrap_or(index);
        self.select(self.keys_between(from.min(index), from.max(index)));
    }

    pub fn put(&self, index: usize, key: K) {
        self.hint.set(index);
        self.cursor.set(Some(key));
    }

    /// Where the cursor's row was last, whether or not it is still there.
    pub fn last_seen(&self) -> usize {
        self.hint.get()
    }

    /// The row nearest to `index` that can be chosen, on the way from the
    /// cursor first: not every row stands for something.
    fn choosable(&self, index: usize) -> Option<(usize, K)> {
        let onward = self.at().is_none_or(|at| index >= at);
        let mut found = None;
        self.source.with_keys(&mut |len, key_at| {
            let index = index.min(len.saturating_sub(1));
            let at = |i: usize| key_at(i).map(|key| (i, key));
            let ahead = |mut range: std::ops::Range<usize>| range.find_map(at);
            let behind = |range: std::ops::Range<usize>| range.rev().find_map(at);
            found = if onward {
                ahead(index..len).or_else(|| behind(0..index))
            } else {
                behind(0..len.min(index + 1)).or_else(|| ahead(index..len))
            };
        });
        found
    }

    /// The keyboard goes to row `index`, selecting as its modifiers say.
    pub fn go(&self, index: usize, extend: bool, keep: bool) {
        let Some((index, key)) = self.choosable(index) else {
            return;
        };
        // A range with no start yet starts where the keyboard was.
        if extend && self.anchor.borrow().is_none() {
            *self.anchor.borrow_mut() = untrack(|| self.cursor.get());
        }
        self.put(index, key.clone());
        match self.mode {
            SelectMode::None => {}
            SelectMode::Single => self.select(HashSet::from([key])),
            SelectMode::Multiple if extend => self.select_range(index),
            SelectMode::Multiple if keep => {}
            SelectMode::Multiple => {
                *self.anchor.borrow_mut() = Some(key.clone());
                self.select(HashSet::from([key]));
            }
        }
        self.show_row(index);
    }

    pub fn show_row(&self, index: usize) {
        let info = untrack(|| self.scroll.info());
        let top = index as f32 * self.height;
        let bottom = top + self.height;
        let y = if top < info.offset.y {
            top
        } else if bottom > info.offset.y + info.viewport.height && info.viewport.height > 0.0 {
            bottom - info.viewport.height
        } else {
            return;
        };
        self.scroll.jump_to(Point::new(info.offset.x, y));
    }

    fn toggle(&self, key: K) {
        let mut keys = self.selection.get_untracked();
        if !keys.remove(&key) {
            keys.insert(key.clone());
        }
        *self.anchor.borrow_mut() = Some(key);
        self.select(keys);
    }

    pub fn activate(&self, key: K) {
        run(&self.on_activate, key);
    }

    /// A press on the row at `index`: it takes the keyboard and is selected
    /// as the button and the modifiers say.
    pub fn press(&self, e: &mut Event, index: usize, key: &K) {
        let button = e.button();
        let primary = button == Some(PointerButton::Primary);
        if !primary && button != Some(PointerButton::Secondary) {
            return;
        }
        e.focus(self.list);
        self.put(index, key.clone());
        let selected = self.selection.with_untracked(|s| s.contains(key));
        let m = e.modifiers();
        match self.mode {
            SelectMode::None => {}
            // A menu opened on a selected row is about the whole selection.
            _ if !primary && selected => {}
            SelectMode::Multiple if m.shift => self.select_range(index),
            SelectMode::Multiple if m.control || m.super_key => self.toggle(key.clone()),
            _ => {
                *self.anchor.borrow_mut() = Some(key.clone());
                self.select(HashSet::from([key.clone()]));
            }
        }
    }

    /// The keys every list of rows has: moving, Space, Enter and Ctrl+A.
    /// Takes the event when it was one of them.
    pub fn keys(&self, e: &mut Event) {
        let Some(event) = e.key() else {
            return;
        };
        let m = event.modifiers;
        if m.alt || m.super_key {
            return;
        }
        let count = self.count();
        // Without a cursor yet, the first move goes to the first row.
        let at = self.at();
        let view = untrack(|| self.scroll.info()).viewport;
        let page = ((view.height / self.height) as usize).max(2) - 1;
        let step = |by: isize| match at {
            Some(at) => at.saturating_add_signed(by).min(count.saturating_sub(1)),
            None => 0,
        };
        let target = match event.key {
            Key::ArrowDown => step(1),
            Key::ArrowUp => step(-1),
            Key::PageDown => step(page as isize),
            Key::PageUp => step(-(page as isize)),
            Key::Home => 0,
            Key::End => count.saturating_sub(1),
            Key::Space => {
                if let Some(key) = at.and_then(|at| self.key_at(at)) {
                    match self.mode {
                        SelectMode::None => {}
                        SelectMode::Single => self.select(HashSet::from([key])),
                        SelectMode::Multiple => self.toggle(key),
                    }
                }
                e.prevent_default();
                e.stop_propagation();
                return;
            }
            Key::Enter => {
                if let Some(key) = at.and_then(|at| self.key_at(at)) {
                    self.activate(key);
                    e.prevent_default();
                    e.stop_propagation();
                }
                return;
            }
            Key::Character(ref c)
                if m.control
                    && c.eq_ignore_ascii_case("a")
                    && self.mode == SelectMode::Multiple =>
            {
                self.select(self.keys_between(0, usize::MAX));
                e.prevent_default();
                e.stop_propagation();
                return;
            }
            _ => return,
        };
        self.go(target, m.shift, m.control);
        e.prevent_default();
        e.stop_propagation();
    }
}
