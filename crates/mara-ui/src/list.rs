//! [`ListSignal`], a list that says what changed, and how [`each`](crate::each)
//! and [`virtual_list`](crate::virtual_list) read their items.

use mara_reactive::{Memo, Reactive, Scope, Signal, untrack};
use std::any::Any;
use std::borrow::Cow;
use std::fmt;

/// One change to a list, at the index it had at that moment.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Change {
    Insert(usize),
    Remove(usize),
    Update(usize),
}

/// The final indices whose items need reading after a series of edits.
pub(crate) fn affected(changes: &[Change]) -> Vec<usize> {
    let mut dirty = Vec::new();
    for &change in changes {
        match change {
            Change::Insert(index) => {
                for at in &mut dirty {
                    if *at >= index {
                        *at += 1;
                    }
                }
                dirty.push(index);
            }
            Change::Remove(index) => {
                dirty.retain(|&at| at != index);
                for at in &mut dirty {
                    if *at > index {
                        *at -= 1;
                    }
                }
            }
            Change::Update(index) => dirty.push(index),
        }
    }
    dirty.sort_unstable();
    dirty.dedup();
    dirty
}

/// How many changes are remembered for lists that have not caught up.
const KEPT: usize = 128;

/// More changes than this at once are taken as a new list: comparing everything
/// is then cheaper than moving rows one by one.
const REPLAY: usize = 64;

struct State<T> {
    items: Vec<T>,
    /// The changes from number `start` on.
    log: Vec<Change>,
    start: u64,
}

impl<T> State<T> {
    fn note(&mut self, change: Change) {
        if self.log.len() == KEPT {
            self.log.drain(..KEPT / 2);
            self.start += (KEPT / 2) as u64;
        }
        self.log.push(change);
    }

    /// Something changed that was not noted: everyone has to compare.
    fn forget(&mut self) {
        self.start = self.end() + 1;
        self.log.clear();
    }

    fn end(&self) -> u64 {
        self.start + self.log.len() as u64
    }

    fn since(&self, seen: u64) -> Option<&[Change]> {
        let at = usize::try_from(seen.checked_sub(self.start)?).ok()?;
        self.log.get(at..)
    }
}

/// A list in a signal that remembers what changed, so that
/// [`each`](crate::each) and [`virtual_list`](crate::virtual_list) pay for the
/// rows that changed and not for the whole list.
///
/// It implements `Reactive<Vec<T>>`, just like a signal of the whole list. Change it through
/// [`push`](Self::push), [`insert`](Self::insert), [`remove`](Self::remove),
/// [`update_at`](Self::update_at) and [`move_item`](Self::move_item);
/// [`set`](Self::set) and [`update`](Self::update) replace or edit it freely
/// and make the lists compare every item, as a plain signal does.
///
/// ```
/// use mara_reactive::{Scope, Signal};
/// use mara_ui::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// struct Message { id: u64, text: String }
///
/// fn bubble(_cx: Scope, message: Signal<Message>) -> Element {
///     row().child(text_rx(move || message.with(|m| m.text.clone())))
/// }
///
/// let cx = Scope::new_root();
/// let messages = cx.list_signal(vec![Message { id: 1, text: "Hi".into() }]);
/// let chat = virtual_list(messages, 40.0, |m| m.id, bubble);
///
/// messages.push(Message { id: 2, text: "Hello".into() });
/// if let Some(at) = messages.position(|m| m.id == 1) {
///     messages.update_at(at, |m| m.text = "Hi!".into());
/// }
/// assert_eq!(messages.len(), 2);
/// ```
pub struct ListSignal<T> {
    state: Signal<State<T>>,
}

impl<T: 'static> ListSignal<T> {
    /// A list owned by `scope`.
    #[track_caller]
    pub fn new(scope: Scope, items: Vec<T>) -> Self {
        Self {
            state: scope.signal(State {
                items,
                log: Vec::new(),
                start: 0,
            }),
        }
    }

    /// Reads the items. Reactive.
    ///
    /// # Panics
    /// If the list is disposed.
    #[track_caller]
    pub fn with<R>(self, f: impl FnOnce(&[T]) -> R) -> R {
        self.state.with(|state| f(&state.items))
    }

    /// [`with`](Self::with) without subscribing.
    #[track_caller]
    pub fn with_untracked<R>(self, f: impl FnOnce(&[T]) -> R) -> R {
        self.state.with_untracked(|state| f(&state.items))
    }

    /// A copy of the items. Reactive.
    #[track_caller]
    pub fn get(self) -> Vec<T>
    where
        T: Clone,
    {
        self.with(<[T]>::to_vec)
    }

    /// [`get`](Self::get) without subscribing.
    #[track_caller]
    pub fn get_untracked(self) -> Vec<T>
    where
        T: Clone,
    {
        self.with_untracked(<[T]>::to_vec)
    }

    /// The number of items. Reactive.
    #[track_caller]
    pub fn len(self) -> usize {
        self.with(<[T]>::len)
    }

    /// Whether there are no items. Reactive.
    #[track_caller]
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Where the first item matching `found` is, such as the one with an id.
    /// Reactive.
    #[track_caller]
    pub fn position(self, found: impl FnMut(&T) -> bool) -> Option<usize> {
        self.with(|items| items.iter().position(found))
    }

    /// The length without subscribing, so that an effect which changes the
    /// list does not run again for its own change.
    fn length(self) -> Option<usize> {
        untrack(|| self.state.try_with(|state| state.items.len()))
    }

    /// Adds an item at the end. Returns `false` once disposed.
    #[track_caller]
    pub fn push(self, item: T) -> bool {
        self.state.update(|state| {
            state.note(Change::Insert(state.items.len()));
            state.items.push(item);
        })
    }

    /// Adds an item before the one at `index`. Returns `false` and does
    /// nothing if `index` is past the end or the list is disposed.
    #[track_caller]
    pub fn insert(self, index: usize, item: T) -> bool {
        self.length().is_some_and(|len| index <= len)
            && self.state.update(|state| {
                state.note(Change::Insert(index));
                state.items.insert(index, item);
            })
    }

    /// Takes out the item at `index`, if there is one.
    #[track_caller]
    pub fn remove(self, index: usize) -> Option<T> {
        let mut removed = None;
        if self.length().is_some_and(|len| index < len) {
            self.state.update(|state| {
                state.note(Change::Remove(index));
                removed = Some(state.items.remove(index));
            });
        }
        removed
    }

    /// Changes the item at `index`. Returns `false` and does nothing if there
    /// is none.
    #[track_caller]
    pub fn update_at(self, index: usize, change: impl FnOnce(&mut T)) -> bool {
        self.length().is_some_and(|len| index < len)
            && self.state.update(|state| {
                state.note(Change::Update(index));
                if let Some(item) = state.items.get_mut(index) {
                    change(item);
                }
            })
    }

    /// Moves the item at `from` so that it ends up at `to`, keeping its row and
    /// the state in it. Returns `false` if either is past the end.
    #[track_caller]
    pub fn move_item(self, from: usize, to: usize) -> bool {
        let inside = self.length().is_some_and(|len| from < len && to < len);
        if !inside || from == to {
            return inside;
        }
        self.state.update(|state| {
            state.note(Change::Remove(from));
            state.note(Change::Insert(to));
            let item = state.items.remove(from);
            state.items.insert(to, item);
        })
    }

    /// Replaces all items. Returns `false` once disposed.
    #[track_caller]
    pub fn set(self, items: Vec<T>) -> bool {
        self.update(|old| *old = items)
    }

    /// Edits the list in any way, such as sorting it. Every list showing it
    /// then compares all items, so prefer the methods that say what changed.
    #[track_caller]
    pub fn update(self, change: impl FnOnce(&mut Vec<T>)) -> bool {
        self.state.update(|state| {
            // First, so that a panic in `change` leaves no stale log behind.
            state.forget();
            change(&mut state.items);
        })
    }
}

impl<T> Clone for ListSignal<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for ListSignal<T> {}

impl<T> PartialEq for ListSignal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.state == other.state
    }
}

impl<T> Eq for ListSignal<T> {}

impl<T> fmt::Debug for ListSignal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ListSignal").field(&self.state).finish()
    }
}

impl<T: Clone + 'static> Reactive<Vec<T>> for ListSignal<T> {
    #[track_caller]
    fn get(&self) -> Vec<T> {
        (*self).get()
    }
}

/// Constructor for [`ListSignal`] on [`Scope`].
pub trait ListExt {
    /// A list owned by this scope.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    /// let cx = Scope::new_root();
    /// let numbers = cx.list_signal(vec![1, 2, 3]);
    /// numbers.push(4);
    /// assert_eq!(numbers.get(), [1, 2, 3, 4]);
    /// ```
    fn list_signal<T: 'static>(self, items: Vec<T>) -> ListSignal<T>;
}

impl ListExt for Scope {
    #[track_caller]
    fn list_signal<T: 'static>(self, items: Vec<T>) -> ListSignal<T> {
        ListSignal::new(self, items)
    }
}

/// Where a list takes its items from. Signals are lent, not copied.
pub(crate) enum ListSource<T> {
    List(ListSignal<T>),
    Signal(Signal<Vec<T>>),
    Memo(Memo<Vec<T>>),
    Other(Box<dyn Reactive<Vec<T>>>),
}

impl<T: Clone + 'static> ListSource<T> {
    pub fn new(items: impl Reactive<Vec<T>>) -> Self {
        let any: &dyn Any = &items;
        if let Some(&list) = any.downcast_ref::<ListSignal<T>>() {
            Self::List(list)
        } else if let Some(&signal) = any.downcast_ref::<Signal<Vec<T>>>() {
            Self::Signal(signal)
        } else if let Some(&memo) = any.downcast_ref::<Memo<Vec<T>>>() {
            Self::Memo(memo)
        } else {
            Self::Other(Box::new(items))
        }
    }

    pub fn logs_changes(&self) -> bool {
        matches!(self, Self::List(_))
    }

    /// The items of signals can be read on demand; arbitrary reactive
    /// expressions must use the snapshot taken by their effect.
    pub fn item(&self, index: usize) -> Option<T> {
        match self {
            Self::List(list) => list.with_untracked(|items| items.get(index).cloned()),
            Self::Signal(signal) => signal.with_untracked(|items| items.get(index).cloned()),
            Self::Memo(memo) => memo.with_untracked(|items| items.get(index).cloned()),
            Self::Other(_) => None,
        }
    }

    /// Subscribes to the items and calls `f` with them, untracked. A list that
    /// notes its changes also passes those since `seen`, if they say all there
    /// is to know.
    #[track_caller]
    pub fn read<R>(
        &self,
        seen: &mut Option<u64>,
        f: impl FnOnce(Cow<'_, [T]>, Option<&[Change]>) -> R,
    ) -> R {
        match self {
            Self::List(list) => list.state.with(|state| {
                let changes = seen
                    .and_then(|seen| state.since(seen))
                    .filter(|changes| changes.len() <= REPLAY);
                *seen = Some(state.end());
                untrack(|| f(Cow::Borrowed(&state.items), changes))
            }),
            Self::Signal(signal) => signal.with(|items| untrack(|| f(Cow::Borrowed(items), None))),
            Self::Memo(memo) => memo.with(|items| untrack(|| f(Cow::Borrowed(items), None))),
            Self::Other(source) => {
                let items = source.get();
                untrack(|| f(Cow::Owned(items), None))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_that_fell_behind_or_missed_an_edit_compares_everything() {
        let cx = Scope::new_root();
        let list = cx.list_signal(vec![0_u32]);
        let source = ListSource::<u32>::new(list);
        let mut seen = None;
        let mut slow = None;
        let changes =
            |seen: &mut Option<u64>| source.read(seen, |_, changes| changes.map(<[Change]>::len));
        assert_eq!(changes(&mut seen), None, "nothing seen yet");
        assert_eq!(changes(&mut slow), None);
        list.push(1);
        list.remove(0);
        assert_eq!(changes(&mut seen), Some(2));
        assert_eq!(changes(&mut seen), Some(0));
        assert_eq!(changes(&mut slow), Some(2));
        for i in 0..=REPLAY {
            list.push(i as u32);
        }
        assert_eq!(changes(&mut seen), None, "too many to replay");
        for i in 0..KEPT * 2 {
            list.push(i as u32);
        }
        assert_eq!(changes(&mut seen), None, "no longer remembered");
        list.push(1);
        list.update(|items| items.clear());
        assert_eq!(changes(&mut seen), None, "edited freely");
        list.push(1);
        assert_eq!(changes(&mut seen), Some(1));
        cx.dispose();
    }

    #[test]
    fn out_of_range_and_disposed_changes_do_nothing() {
        let cx = Scope::new_root();
        let list = cx.list_signal(vec![1, 2]);
        assert!(!list.insert(3, 0));
        assert_eq!(list.remove(2), None);
        assert!(!list.update_at(2, |_| {}));
        assert!(!list.move_item(0, 2));
        assert_eq!(list.get(), [1, 2]);
        cx.dispose();
        assert!(!list.push(3));
        assert!(!list.insert(0, 3));
        assert_eq!(list.remove(0), None);
        assert!(!list.set(Vec::new()));
    }
}
