//! The rows: what a row is made of, selecting, and the keyboard.

use super::column::Column;
use super::{Grid, Label, Looks, PAD, SelectMode, TableRow, view};
use crate::cursor::{Cursor, KeyAt, RowKeys, Run};
use crate::style::token;
use crate::theme::{Theme, use_theme};
use mara_reactive::{Scope, Signal, memo, untrack};
use mara_types::{Key, Point, PointerButton, SharedStr};
use mara_ui::{
    AccessDetail, Align, Element, Event, Interactive, ListSignal, NodeRef, Overflow, OverlayExt,
    PointerType, Role, Styled, column, each, row, virtual_list,
};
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

/// What all rows share.
struct Rows<T, K> {
    body: Body<T, K>,
    columns: Rc<Vec<Column<T>>>,
    looks: Rc<Looks>,
    pick: Cursor<K>,
    theme: Signal<Theme>,
}

/// The table's rows by position, for the keyboard.
struct Keys<T: 'static, K> {
    rows: ListSignal<T>,
    key: Rc<dyn Fn(&T) -> K>,
}

impl<T: 'static, K> RowKeys<K> for Keys<T, K> {
    fn with_keys(&self, with: &mut dyn FnMut(usize, &KeyAt<'_, K>)) {
        self.rows.with_untracked(|rows| {
            with(rows.len(), &|i| rows.get(i).map(|item| (self.key)(item)));
        });
    }
}

impl<T: Clone + 'static, K: Clone + Hash + Eq + 'static> Rows<T, K> {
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
        self.pick
            .index_of(key, guess.max(0.0) as usize)
            .unwrap_or(0)
    }

    fn press(&self, e: &mut Event, key: &K) {
        if matches!(
            e.button(),
            Some(PointerButton::Primary | PointerButton::Secondary)
        ) {
            let index = self.pointed(e, key);
            self.pick.press(e, index, key);
        }
    }

    fn keys(&self, e: &mut Event) {
        let Some(event) = e.key() else {
            return;
        };
        let by = match crate::style::reading_key(&event.key, e.is_rtl()) {
            Key::ArrowLeft => -40.0,
            Key::ArrowRight => 40.0,
            _ => return self.pick.keys(e),
        };
        if event.modifiers.alt || event.modifiers.super_key {
            return;
        }
        self.body.grid.scroll.scroll_by(Point::new(by, 0.0));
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
    let pick = &rows.pick;
    let (selection, cursor, focused) = (pick.selection, pick.cursor, pick.focused);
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
            .in_rtl(|s| s.translate_rx(move || (-across.get(), 0.0)))
            .child(segment(true))
    });
    let place = cx.node_ref();
    let reported = rows.pick.reported;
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
        .on_double_click(move || activating.pick.activate(activated.clone()));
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
    let source = Keys {
        rows: items,
        key: key.clone(),
    };
    let pick = Cursor::new(
        cx,
        source,
        body.mode,
        body.selection,
        scroll,
        height,
        body.on_activate.clone(),
    );
    let (focused, reported, list) = (pick.focused, pick.reported, pick.list);
    let rows = Rc::new(Rows {
        body,
        columns,
        looks,
        pick,
        theme: use_theme(),
    });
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
    .focus_handle(list)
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
