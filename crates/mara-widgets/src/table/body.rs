//! The rows: what a row is made of, selecting, and the keyboard.

use super::column::Column;
use super::{Grid, Label, Looks, PAD, Run, SelectMode, TableRow, view};
use crate::style::token;
use crate::theme::{Theme, use_theme};
use mara_reactive::{Scope, Signal, memo, untrack};
use mara_types::{Key, Point, PointerButton, SharedStr};
use mara_ui::{
    AccessDetail, Align, Element, Event, FocusExt, FocusHandle, Interactive, ListSignal, NodeRef,
    Overflow, OverlayExt, PointerType, Role, Styled, column, each, row, virtual_list,
};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

/// What the rows work on besides the columns.
pub(super) struct Body<T, K> {
    pub grid: Rc<Grid>,
    pub rows: ListSignal<T>,
    pub key: Rc<dyn Fn(&T) -> K>,
    pub height: f32,
    pub mode: SelectMode,
    pub selection: Signal<HashSet<K>>,
    pub on_activate: Run<K>,
    pub label: Label<T>,
}

/// Where the keyboard is, and what all rows share.
struct Rows<T, K> {
    body: Body<T, K>,
    columns: Rc<Vec<Column<T>>>,
    looks: Rc<Looks>,
    /// The row the keyboard is on.
    cursor: Signal<Option<K>>,
    /// Its row element, for screen readers.
    reported: Signal<Option<NodeRef>>,
    /// Where the cursor's row was last seen, to find it again at once.
    hint: Cell<usize>,
    /// Where a range starts.
    anchor: RefCell<Option<K>>,
    focused: Signal<bool>,
    list: FocusHandle,
    theme: Signal<Theme>,
}

impl<T: Clone + 'static, K: Clone + Hash + Eq + 'static> Rows<T, K> {
    fn count(&self) -> usize {
        self.body.rows.with_untracked(<[T]>::len)
    }

    fn key_at(&self, index: usize) -> Option<K> {
        self.body
            .rows
            .with_untracked(|rows| rows.get(index).map(|item| (self.body.key)(item)))
    }

    /// Where the row with `key` is now, looking outward from `near`: at once
    /// unless the list was resorted or much was added above it.
    fn index_of(&self, key: &K, near: usize) -> Option<usize> {
        self.body.rows.with_untracked(|rows| {
            let is = |i: usize| {
                rows.get(i)
                    .is_some_and(|item| (self.body.key)(item) == *key)
            };
            let near = near.min(rows.len().saturating_sub(1));
            (0..rows.len()).find_map(|d| {
                let down = near + d;
                if is(down) {
                    return Some(down);
                }
                near.checked_sub(d).filter(|&up| is(up))
            })
        })
    }

    fn select(&self, keys: HashSet<K>) {
        if self.body.selection.with_untracked(|now| *now != keys) {
            self.body.selection.set(keys);
        }
    }

    /// Selects from the anchor to row `index`.
    fn select_range(&self, index: usize) {
        let anchor = self.anchor.borrow().clone();
        let from = anchor
            .and_then(|key| self.index_of(&key, index))
            .unwrap_or(index);
        let (first, last) = (from.min(index), from.max(index));
        let keys = self.body.rows.with_untracked(|rows| {
            rows.iter()
                .skip(first)
                .take(last - first + 1)
                .map(|item| (self.body.key)(item))
                .collect()
        });
        self.select(keys);
    }

    fn put_cursor(&self, index: usize, key: K) {
        self.hint.set(index);
        self.cursor.set(Some(key));
    }

    /// The keyboard goes to row `index`, selecting as its modifiers say.
    fn go(&self, index: usize, extend: bool, keep: bool) {
        let index = index.min(self.count().saturating_sub(1));
        let Some(key) = self.key_at(index) else {
            return;
        };
        // A range with no start yet starts where the keyboard was.
        if extend && self.anchor.borrow().is_none() {
            *self.anchor.borrow_mut() = untrack(|| self.cursor.get());
        }
        self.put_cursor(index, key.clone());
        match self.body.mode {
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

    fn show_row(&self, index: usize) {
        let scroll = self.body.grid.scroll;
        let info = untrack(|| scroll.info());
        let top = index as f32 * self.body.height;
        let bottom = top + self.body.height;
        let y = if top < info.offset.y {
            top
        } else if bottom > info.offset.y + info.viewport.height && info.viewport.height > 0.0 {
            bottom - info.viewport.height
        } else {
            return;
        };
        scroll.jump_to(Point::new(info.offset.x, y));
    }

    fn toggle(&self, key: K) {
        let mut keys = self.body.selection.get_untracked();
        if !keys.remove(&key) {
            keys.insert(key.clone());
        }
        *self.anchor.borrow_mut() = Some(key);
        self.select(keys);
    }

    fn activate(&self, key: K) {
        if let Some(run) = self.body.on_activate.borrow_mut().as_mut() {
            run(key);
        }
    }

    /// The position of the pointer's row, to know it without searching.
    fn pointed(&self, e: &Event, key: &K) -> usize {
        let scroll = untrack(|| self.body.grid.scroll.info());
        let top = self
            .body
            .grid
            .bounds
            .get()
            .map_or(0.0, |r| r.y + r.height - scroll.viewport.height);
        let guess = (e.position().y - top + scroll.offset.y) / self.body.height;
        self.index_of(key, guess.max(0.0) as usize).unwrap_or(0)
    }

    fn press(&self, e: &mut Event, key: &K) {
        let button = e.button();
        let primary = button == Some(PointerButton::Primary);
        if !primary && button != Some(PointerButton::Secondary) {
            return;
        }
        e.focus(self.list);
        let index = self.pointed(e, key);
        self.put_cursor(index, key.clone());
        let selected = self.body.selection.with_untracked(|s| s.contains(key));
        let m = e.modifiers();
        match self.body.mode {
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

    fn keys(&self, e: &mut Event) {
        let Some(event) = e.key() else {
            return;
        };
        let m = event.modifiers;
        if m.alt || m.super_key {
            return;
        }
        let count = self.count();
        // Without a cursor yet, the first move goes to the first row.
        let at = untrack(|| self.cursor.get()).and_then(|key| self.index_of(&key, self.hint.get()));
        let view = untrack(|| self.body.grid.scroll.info()).viewport;
        let page = ((view.height / self.body.height) as usize).max(2) - 1;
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
            Key::ArrowLeft | Key::ArrowRight => {
                let by = if event.key == Key::ArrowLeft {
                    -40.0
                } else {
                    40.0
                };
                self.body.grid.scroll.scroll_by(Point::new(by, 0.0));
                e.prevent_default();
                e.stop_propagation();
                return;
            }
            Key::Space => {
                if let Some(key) = at.and_then(|at| self.key_at(at)) {
                    match self.body.mode {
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
                    && self.body.mode == SelectMode::Multiple =>
            {
                let keys = self
                    .body
                    .rows
                    .with_untracked(|rows| rows.iter().map(|item| (self.body.key)(item)).collect());
                self.select(keys);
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

/// One cell: the app's element, centered in the row and cut to the column.
fn cell<T: Clone + 'static>(
    grid: &Rc<Grid>,
    spec: &Column<T>,
    column: usize,
    cx: Scope,
    item: Signal<T>,
    height: f32,
) -> Element {
    let narrow = grid.clone();
    let content = memo(move || narrow.by_content(column));
    let gauged = grid.clone();
    // A column gives the app's element the width there is, so that text in it
    // can end in an ellipsis.
    let inner = mara_ui::column()
        .min_width(0.0)
        .shrink_rx(move || if content.get() { 0.0 } else { 1.0 })
        .child((spec.cell)(cx, item))
        .child(mara_ui::show(content, move |_| {
            gauged.gauge(column).unwrap_or_else(row)
        }));
    let wide = grid.clone();
    let placed = grid.clone();
    row()
        .role(Role::Cell)
        .aria_detail_rx(move || {
            let mut detail = AccessDetail::default();
            detail.column_index = Some(placed.position(column));
            Arc::new(detail)
        })
        .height(height)
        .shrink(0.0)
        .width_rx(move || wide.width_of(column))
        .align(Align::Center)
        .justify(spec.justify)
        .padding_x(PAD)
        .text_wrap(false)
        .max_lines(1)
        .ellipsis(true)
        .overflow(Overflow::Hidden)
        .child(inner)
}

fn line<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static>(
    rows: &Rc<Rows<T, K>>,
    cx: Scope,
    item: Signal<T>,
) -> Element {
    let body = &rows.body;
    // A row keeps its key for as long as it exists.
    let key = item.with_untracked(|item| (body.key)(item));
    let (selection, cursor, focused) = (body.selection, rows.cursor, rows.focused);
    let own = key.clone();
    let selected = cx.memo(move || selection.with(|s| s.contains(&own)));
    let own = key.clone();
    let active = cx.memo(move || focused.get() && cursor.with(|c| c.as_ref() == Some(&own)));
    let hovered = cx.signal(false);
    let height = body.height;
    let segment = |frozen: bool| {
        let state = TableRow {
            selected,
            active,
            hovered,
            frozen,
        };
        let (grid, columns) = (body.grid.clone(), rows.columns.clone());
        let of = grid.clone();
        let cells = row().child(each(
            move || of.group(frozen),
            |&column| column,
            move |cx, column: Signal<usize>| {
                let column = column.get_untracked();
                match columns.get(column) {
                    Some(spec) => cell(&grid, spec, column, cx, item, height),
                    None => row(),
                }
            },
        ));
        match &rows.looks.row {
            Some(view) => view(state, cells),
            None => view::line(rows.theme, state, cells),
        }
        .height(height)
        .shrink(0.0)
    };
    // The frozen part is opaque, over the cells scrolling beneath it.
    let across = body.grid.across;
    let held = (body.grid.frozen > 0).then(|| {
        column()
            .shrink(0.0)
            .z_index(1)
            .bg_rx(token(rows.theme, |t| t.colors.surface))
            .translate_rx(move || (across.get(), 0.0))
            .child(segment(true))
    });
    let place = cx.node_ref();
    let reported = rows.reported;
    cx.effect(move || {
        if active.get() {
            reported.set(Some(place));
        }
    });
    let wide = body.grid.clone();
    let (pressing, tapping, activating) = (rows.clone(), rows.clone(), rows.clone());
    let (pressed, tapped, activated) = (key.clone(), key.clone(), key);
    let mut element = row()
        .height(height)
        .shrink(0.0)
        .width_rx(move || wide.columns.with(|c| c.row))
        .role(Role::Row)
        .focusable(false)
        .node_ref(place)
        .aria_selected_rx(move || selected.get())
        .on_pointer_enter(move |_| hovered.set(true))
        .on_pointer_leave(move |_| hovered.set(false))
        // The list keeps the focus, and Shift+click selects no text.
        .on_pointer_down(move |e| {
            // A finger may be about to scroll: it selects on the tap.
            if e.pointer_type() == PointerType::Mouse {
                e.prevent_default();
                pressing.press(e, &pressed);
            }
        })
        .on_click_event(move |e| {
            if e.pointer_type() != PointerType::Mouse && e.button().is_some() {
                tapping.press(e, &tapped);
            }
        })
        .on_double_click(move || activating.activate(activated.clone()));
    if let Some(label) = body.label.clone() {
        element = element.aria_label_rx(move || SharedStr::from(item.with(|item| label(item))));
    }
    element.child(held).child(segment(false).grow(1.0))
}

pub(super) fn body<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static>(
    body: Body<T, K>,
    columns: Rc<Vec<Column<T>>>,
    looks: Rc<Looks>,
) -> Element {
    let cx = Scope::current().expect("table requires an active scope");
    let (items, height, scroll) = (body.rows, body.height, body.grid.scroll);
    let key = body.key.clone();
    let rows = Rc::new(Rows {
        body,
        columns,
        looks,
        cursor: cx.signal(None),
        reported: cx.signal(None),
        hint: Cell::new(0),
        anchor: RefCell::new(None),
        focused: cx.signal(false),
        list: cx.focus_handle(),
        theme: use_theme(),
    });
    let (focused, reported) = (rows.focused, rows.reported);
    let (lines, keys) = (rows.clone(), rows.clone());
    virtual_list(
        items,
        height,
        move |item| key(item),
        move |cx, item| line(&lines, cx, item),
    )
    .grow(1.0)
    .min_height(0.0)
    .overflow_x(Overflow::Scroll)
    .scroll_handle(scroll)
    .focus_handle(rows.list)
    .focusable(true)
    // The rows of the table around it; row 0 is the header.
    .role(Role::Group)
    .aria_detail({
        let mut detail = AccessDetail::default();
        detail.row_index = Some(1);
        detail
    })
    .aria_active_descendant_rx(move || {
        focused
            .get()
            .then(|| reported.get().and_then(NodeRef::get))
            .flatten()
    })
    .on_focus(move || focused.set(true))
    .on_blur(move || focused.set(false))
    .on_key_down(move |e| keys.keys(e))
}
