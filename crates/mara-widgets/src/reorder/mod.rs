//! Dragging rows of a list to another place, with a preview that follows the
//! pointer, a marker where the row would land, scrolling at the edges, and the
//! same by finger and by keyboard.

mod gaps;
mod view;

use crate::theme::{Theme, use_theme};
use mara_reactive::{Reactive, Scope, Signal, TimerHandle, untrack};
use mara_types::{Point, Rect};
use mara_ui::{BoundsRef, Element, FocusExt, FocusHandle, IntoElement, ScrollExt, ScrollHandle};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::time::Duration;

/// How close to the top or bottom edge a drag starts to scroll.
const EDGE: f32 = 36.0;
/// The furthest one step of edge scrolling goes, right at the edge.
const SPEED: f32 = 12.0;
const TICK: Duration = Duration::from_millis(16);
/// Movement that turns a mouse press into a drag.
const SLOP: f32 = 5.0;
/// A finger moves this much before a held row is dragged rather than asked
/// about.
const TOUCH_SLOP: f32 = 8.0;
/// Further than this beside the list, letting go changes nothing.
const AWAY: f32 = 96.0;

/// A row has been moved: it now belongs right before `before`, or at the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move<K> {
    /// The row that was moved.
    pub key: K,
    /// The row it now sits above, or `None` for the end of the list.
    pub before: Option<K>,
}

type Preview = Rc<dyn Fn(Scope) -> Element>;
type CanDrag<K> = Box<dyn Fn(&K) -> bool>;
type Accepts<K> = Box<dyn Fn(&K, Option<&K>) -> bool>;
type OnMove<K> = Box<dyn FnMut(Move<K>)>;

struct Row<K> {
    id: u64,
    key: K,
    bounds: BoundsRef,
    preview: Preview,
    /// Takes the keyboard for the row's own control.
    focus: FocusHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Mouse,
    /// A finger or pen holding a row. It becomes a drag once it moves.
    Touch {
        moved: bool,
    },
    Keyboard,
}

/// A row on its way. Only what stays the same while it is dragged.
#[derive(Clone)]
struct Lifted<K> {
    key: K,
    /// The size of the row when it was picked up, which bounds the preview.
    size: (f32, f32),
    preview: Preview,
}

/// Where the row would land.
#[derive(Clone, Debug, PartialEq)]
struct Mark<K> {
    before: Option<K>,
    /// The middle of the line, in window pixels.
    y: f32,
    x: f32,
    width: f32,
}

struct Press<K> {
    at: Point,
    key: K,
}

struct State<K> {
    order: Box<dyn Fn() -> Vec<K>>,
    scope: Scope,
    theme: Signal<Theme>,
    rows: RefCell<Vec<Row<K>>>,
    next_row: Cell<u64>,
    can_drag: RefCell<CanDrag<K>>,
    accepts: RefCell<Accepts<K>>,
    on_move: RefCell<OnMove<K>>,
    area: BoundsRef,
    scroll: ScrollHandle,
    /// The list itself holds the keyboard while a row is being moved by keys.
    keys: FocusHandle,
    press: RefCell<Option<Press<K>>>,
    mode: Cell<Option<Mode>>,
    lifted: Signal<Option<Lifted<K>>>,
    pointer: Signal<Point>,
    mark: Signal<Option<Mark<K>>>,
    /// Set after a keyboard move, so that the moved row takes the keyboard back.
    refocus: Signal<Option<K>>,
    ticking: Cell<Option<TimerHandle>>,
}

/// Lets the rows of a list be dragged into another order. Put each row in with
/// [`item`](Self::item) and the list itself in with [`area`](Self::area).
///
/// Drag with the mouse; with a finger, hold a row and move it (holding and
/// letting go opens the row's context menu as before); with the keyboard,
/// Ctrl+Shift+Space picks a row up, the arrows move the marker, Enter puts it down and
/// Escape leaves it where it was, and Ctrl+Alt+Up and Down move a row by one
/// place at once.
///
/// The list is not changed for you: `on_move` says what was asked and the app
/// changes its data. The keys must be unique in `order`, which names every row
/// of the list from top to bottom, also the ones that cannot be moved.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_widgets::{Move, Reorder};
///
/// fn row_view(cx: Scope, reorder: &Reorder<u32>, item: Signal<u32>) -> Element {
///     let key = item.get_untracked();
///     reorder.item(cx, key, text(format!("Task {key}")), move |_| text(format!("Task {key}")))
/// }
///
/// fn tasks(cx: Scope) -> Element {
///     let order = cx.signal(vec![1_u32, 2, 3]);
///     let reorder = Reorder::new(cx, order).on_move(move |Move { key, before }| {
///         order.update(|list| {
///             list.retain(|&k| k != key);
///             let at = before.and_then(|b| list.iter().position(|&k| k == b));
///             list.insert(at.unwrap_or(list.len()), key);
///         });
///     });
///     let rows = reorder.clone();
///     let list = virtual_list(order, 32.0, |&k| k, move |cx, item| row_view(cx, &rows, item));
///     reorder.area(list.grow(1.0).min_height(0.0)).grow(1.0).min_height(0.0)
/// }
/// ```
pub struct Reorder<K>(Rc<State<K>>);

impl<K> Clone for Reorder<K> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<K> std::fmt::Debug for Reorder<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reorder").finish_non_exhaustive()
    }
}

impl<K: Clone + Eq + Hash + 'static> Reorder<K> {
    /// A reorder for a list whose rows are, from top to bottom, `order`.
    pub fn new(cx: Scope, order: impl Reactive<Vec<K>>) -> Self {
        let reorder = Self(Rc::new(State {
            order: Box::new(move || order.get()),
            scope: cx,
            theme: use_theme(),
            rows: RefCell::default(),
            next_row: Cell::new(0),
            can_drag: RefCell::new(Box::new(|_| true)),
            accepts: RefCell::new(Box::new(|_, _| true)),
            on_move: RefCell::new(Box::new(|_| {})),
            area: BoundsRef::default(),
            scroll: cx.scroll_handle(),
            keys: cx.focus_handle(),
            press: RefCell::default(),
            mode: Cell::new(None),
            lifted: cx.signal(None),
            pointer: cx.signal(Point::ZERO),
            mark: cx.signal(None),
            refocus: cx.signal(None),
            ticking: Cell::new(None),
        }));
        let running = reorder.clone();
        cx.on_cleanup(move || running.stop_ticking());
        reorder
    }

    /// Which rows may be picked up. All, unless said otherwise.
    pub fn can_drag(self, can: impl Fn(&K) -> bool + 'static) -> Self {
        *self.0.can_drag.borrow_mut() = Box::new(can);
        self
    }

    /// Whether the row `moved` may land before `before` (`None`: at the end).
    /// The marker only goes where this says yes.
    pub fn accepts(self, accepts: impl Fn(&K, Option<&K>) -> bool + 'static) -> Self {
        *self.0.accepts.borrow_mut() = Box::new(accepts);
        self
    }

    /// Runs when a row was put somewhere new.
    pub fn on_move<R>(self, mut run: impl FnMut(Move<K>) -> R + 'static) -> Self {
        *self.0.on_move.borrow_mut() = Box::new(move |m| {
            run(m);
        });
        self
    }

    /// Whether a row is being moved at the moment. Reactive.
    pub fn is_dragging(&self) -> bool {
        self.0.lifted.with(Option::is_some)
    }

    /// The list's scroll handle, which the reorder attaches to the list it wraps.
    pub fn scroll_handle(&self) -> ScrollHandle {
        self.0.scroll
    }

    /// One row. `row` is what the list shows; `preview` draws the small card
    /// that travels with the pointer while it is dragged, no wider than the row.
    /// Build the preview from values that outlive the row, since a long drag can
    /// scroll the row itself out of the list.
    pub fn item<E: IntoElement + 'static>(
        &self,
        cx: Scope,
        key: K,
        row: impl IntoElement,
        preview: impl Fn(Scope) -> E + 'static,
    ) -> Element {
        let bounds = BoundsRef::default();
        let focus = cx.focus_handle();
        let id = self.0.next_row.get();
        self.0.next_row.set(id + 1);
        self.0.rows.borrow_mut().push(Row {
            id,
            key: key.clone(),
            bounds: bounds.clone(),
            preview: Rc::new(move |cx| preview(cx).into_element()),
            focus,
        });
        let state = Rc::downgrade(&self.0);
        cx.on_cleanup(move || {
            if let Some(state) = state.upgrade() {
                state.rows.borrow_mut().retain(|r| r.id != id);
            }
        });
        self.row_element(cx, key, row.into_element(), &bounds, focus)
    }

    /// The row whose border box holds `at`, if it shows in the list.
    fn row_at(&self, at: Point) -> Option<(K, Rect)> {
        if !self.0.area.get()?.contains(at) {
            return None;
        }
        self.0.rows.borrow().iter().find_map(|row| {
            let rect = row.bounds.get()?;
            rect.contains(at).then(|| (row.key.clone(), rect))
        })
    }

    fn draggable_at(&self, at: Point) -> Option<(K, Rect)> {
        let (key, rect) = self.row_at(at)?;
        (self.0.can_drag.borrow())(&key).then_some((key, rect))
    }

    fn rect_of(&self, key: &K) -> Option<(Rect, Preview)> {
        self.0
            .rows
            .borrow()
            .iter()
            .filter(|r| r.key == *key)
            .find_map(|r| Some((r.bounds.get()?, Rc::clone(&r.preview))))
    }

    /// Picks `key` up, taken at `at`.
    fn lift(&self, key: &K, at: Point, mode: Mode) -> bool {
        let Some((rect, preview)) = self.rect_of(key) else {
            return false;
        };
        self.0.mode.set(Some(mode));
        self.0.pointer.set(at);
        self.0.lifted.set(Some(Lifted {
            key: key.clone(),
            size: (rect.width, rect.height),
            preview,
        }));
        let ticking = self.clone();
        self.stop_ticking();
        self.0
            .ticking
            .set(Some(self.0.scope.interval(TICK, move || ticking.tick())));
        match mode {
            // The marker starts where the row is.
            Mode::Keyboard => self.mark_current(key),
            _ => self.follow(at),
        }
        true
    }

    fn lifted_key(&self) -> Option<K> {
        self.0
            .lifted
            .with_untracked(|l| l.as_ref().map(|l| l.key.clone()))
    }

    fn set_mark(&self, mark: Option<Mark<K>>) {
        if self.0.mark.with_untracked(|m| *m != mark) {
            self.0.mark.set(mark);
        }
    }

    /// Moves the marker to the allowed gap nearest the pointer.
    fn follow(&self, pointer: Point) {
        let Some(key) = self.lifted_key() else { return };
        let Some(area) = self.0.area.get() else {
            return;
        };
        let beside = (area.x - pointer.x).max(pointer.x - area.right()).max(0.0);
        if beside > AWAY {
            self.set_mark(None);
            return;
        }
        let y = pointer.y.clamp(area.y, area.bottom());
        let mark = self
            .gaps(&key)
            .into_iter()
            .filter(|gap| gap.y >= area.y - 1.0 && gap.y <= area.bottom() + 1.0)
            .min_by(|a, b| (a.y - y).abs().total_cmp(&(b.y - y).abs()));
        self.set_mark(mark);
    }

    /// Marks the place the row is at now, which changes nothing.
    fn mark_current(&self, key: &K) {
        let order = untrack(|| (self.0.order)());
        let next = order.iter().skip_while(|k| *k != key).nth(1).cloned();
        let gaps = self.gaps(key);
        let mark = gaps
            .iter()
            .find(|g| g.before.as_ref() == Some(key))
            .or_else(|| gaps.iter().find(|g| g.before == next))
            .cloned();
        self.set_mark(mark);
    }

    /// Keyboard: the marker goes to the next allowed gap above or below.
    fn step_mark(&self, down: bool) {
        let Some(key) = self.lifted_key() else { return };
        let Some(y) = self.0.mark.with_untracked(|m| m.as_ref().map(|m| m.y)) else {
            self.mark_current(&key);
            return;
        };
        let next = gaps::next(&self.gaps(&key), y, down);
        if let Some(next) = next {
            self.set_mark(Some(next));
        }
    }

    /// Ctrl+Alt+arrow: the row moves one allowed place at once.
    fn step_row(&self, key: &K, down: bool) {
        let Some((rect, _)) = self.rect_of(key) else {
            return;
        };
        let order = untrack(|| (self.0.order)());
        let next = order.iter().skip_while(|k| *k != key).nth(1);
        let gaps: Vec<_> = self
            .gaps(key)
            .into_iter()
            .filter(|g| g.before.as_ref() != Some(key) && g.before.as_ref() != next)
            .collect();
        let from = if down { rect.bottom() } else { rect.y };
        if let Some(gap) = gaps::next(&gaps, from, down) {
            self.commit(key.clone(), gap.before);
        }
    }

    fn commit(&self, key: K, before: Option<K>) {
        (self.0.on_move.borrow_mut())(Move { key, before });
    }

    /// Puts the row down where the marker is, and ends the drag.
    fn drop_here(&self) {
        let key = self.lifted_key();
        let mark = self.0.mark.get_untracked();
        self.end();
        let (Some(key), Some(mark)) = (key, mark) else {
            return;
        };
        let order = untrack(|| (self.0.order)());
        let next = order.iter().skip_while(|k| **k != key).nth(1);
        if mark.before.as_ref() != Some(&key) && mark.before.as_ref() != next {
            self.commit(key, mark.before);
        }
    }

    /// Ends a drag without moving anything.
    fn end(&self) {
        self.0.press.borrow_mut().take();
        self.0.mode.set(None);
        if self.0.lifted.with_untracked(Option::is_some) {
            self.0.lifted.set(None);
        }
        self.set_mark(None);
        self.stop_ticking();
    }

    fn stop_ticking(&self) {
        if let Some(timer) = self.0.ticking.take() {
            timer.cancel();
        }
    }

    /// Scrolls while the drag is near an edge, and keeps the marker on a gap as
    /// the rows move under it.
    fn tick(&self) {
        let (Some(mode), Some(area)) = (self.0.mode.get(), self.0.area.get()) else {
            return;
        };
        let pointer = self.0.pointer.get_untracked();
        let beside = (area.x - pointer.x).max(pointer.x - area.right()).max(0.0);
        let y = match mode {
            Mode::Keyboard => self.0.mark.with_untracked(|m| m.as_ref().map(|m| m.y)),
            Mode::Mouse | Mode::Touch { moved: true } if beside <= AWAY => Some(pointer.y),
            _ => None,
        };
        let Some(y) = y else { return };
        let push = |depth: f32| (depth / EDGE).clamp(0.0, 1.0) * SPEED;
        let by = push(y - (area.bottom() - EDGE)) - push(area.y + EDGE - y);
        if by != 0.0 {
            let info = self.0.scroll.info();
            let to = (info.offset.y + by).clamp(0.0, info.max.y);
            if (to - info.offset.y).abs() > 0.01 {
                self.0.scroll.jump_to(Point::new(info.offset.x, to));
            }
        }
        match mode {
            Mode::Keyboard => self.refresh_mark(),
            _ => self.follow(pointer),
        }
    }

    /// The same gap, where it has been scrolled to.
    fn refresh_mark(&self) {
        let (Some(key), Some(mark)) = (self.lifted_key(), self.0.mark.get_untracked()) else {
            return;
        };
        if let Some(gap) = self
            .gaps(&key)
            .into_iter()
            .find(|g| g.before == mark.before)
        {
            self.set_mark(Some(gap));
        }
    }

    /// Where each mounted row is, by its key.
    fn places(&self) -> HashMap<K, Rect> {
        self.0
            .rows
            .borrow()
            .iter()
            .filter_map(|r| Some((r.key.clone(), r.bounds.get()?)))
            .collect()
    }

    fn gaps(&self, moved: &K) -> Vec<Mark<K>> {
        let order = untrack(|| (self.0.order)());
        let accepts = self.0.accepts.borrow();
        gaps::between(&order, &self.places(), |before| accepts(moved, before))
    }
}
