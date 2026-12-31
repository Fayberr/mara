//! The header: sorting, resizing and moving columns, and the keys for all three.

use super::column::{Column, moved, slot};
use super::{Grid, Looks, PAD, Run, SortDirection, Sorting, TableGrip, TableHeader, view};
use crate::style::token;
use crate::theme::{Theme, use_theme};
use mara_reactive::{Scope, Signal, memo, signal, untrack};
use mara_types::{CursorIcon, Key, PointerButton, SharedStr};
use mara_ui::{
    AccessDetail, AccessSort, Align, Element, Event, FocusExt, FocusHandle, Interactive, Overflow,
    Role, Styled, TouchAction, column, each, row,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// How far a header has to be dragged before the column comes along.
const SLOP: f32 = 5.0;
/// How far a key moves the edge of a column.
const STEP: f32 = 10.0;
const GRIP: f32 = 8.0;

/// What the header works on besides the columns.
pub(super) struct Head {
    pub grid: Rc<Grid>,
    pub sorting: Sorting,
    pub on_sort: Run<(usize, SortDirection)>,
    pub height: f32,
}

/// What the cells of one header share.
struct Cells<T> {
    head: Head,
    columns: Rc<Vec<Column<T>>>,
    looks: Rc<Looks>,
    handles: Vec<FocusHandle>,
    /// The column whose header Tab reaches.
    current: Signal<usize>,
    /// A column whose header is being built again while it has the focus.
    refocus: Cell<Option<usize>>,
    theme: Signal<Theme>,
}

impl<T> Cells<T> {
    fn sort(&self, column: usize) {
        if !self.columns.get(column).is_some_and(|c| c.sortable) {
            return;
        }
        let next = match self.head.sorting.get_untracked() {
            Some((at, SortDirection::Ascending)) if at == column => SortDirection::Descending,
            _ => SortDirection::Ascending,
        };
        self.head.sorting.set(Some((column, next)));
        if let Some(run) = self.head.on_sort.borrow_mut().as_mut() {
            run((column, next));
        }
    }

    fn place(&self, column: usize, to: usize) {
        let grid = &self.head.grid;
        let order = untrack(|| grid.columns.with(|c| c.order.clone()));
        let next = moved(&order, column, to);
        if next != order {
            grid.order.set(next);
        }
    }

    fn keys(&self, column: usize, e: &mut Event) {
        let Some(event) = e.key() else {
            return;
        };
        let m = event.modifiers;
        let step: isize = match crate::style::reading_key(&event.key, e.is_rtl()) {
            Key::ArrowLeft => -1,
            Key::ArrowRight => 1,
            _ => return,
        };
        if m.alt || m.super_key {
            return;
        }
        let grid = &self.head.grid;
        let order = untrack(|| grid.columns.with(|c| c.order.clone()));
        let Some(at) = order.iter().position(|&c| c == column) else {
            return;
        };
        let next = at.saturating_add_signed(step).min(order.len() - 1);
        if m.control {
            // Crossing the frozen edge builds the header anew in the other part.
            if (at < grid.frozen) != (next < grid.frozen) {
                self.refocus.set(Some(column));
            }
            self.place(column, next);
            grid.reveal(column);
        } else if m.shift {
            if self.columns.get(column).is_some_and(|c| c.resizable) {
                let width = untrack(|| grid.width_of(column));
                grid.resize(column, width + step as f32 * STEP);
            }
        } else if let Some(&target) = order.get(next)
            && let Some(&handle) = self.handles.get(target)
        {
            self.current.set(target);
            e.focus(handle);
            grid.reveal(target);
        }
        e.prevent_default();
        e.stop_propagation();
    }
}

/// The pointer's place in the columns' own coordinates, which start at the
/// first column wherever the table is scrolled.
fn across<T>(cells: &Cells<T>, e: &Event) -> f32 {
    let grid = &cells.head.grid;
    let bounds = grid.bounds.get().unwrap_or(mara_types::Rect::ZERO);
    let x = if e.is_rtl() {
        bounds.right() - e.position().x
    } else {
        e.position().x - bounds.x
    };
    if x < untrack(|| grid.held_width()) {
        x
    } else {
        x + untrack(|| grid.across.get())
    }
}

fn handle<T: 'static>(cells: &Rc<Cells<T>>, column: usize) -> Element {
    let grid = cells.head.grid.clone();
    let state = TableGrip {
        column,
        at_frozen_edge: memo(move || grid.group(true).last() == Some(&column)),
        dragging: signal(false),
        hovered: signal(false),
    };
    let element = match &cells.looks.grip {
        Some(view) => view(state),
        None => view::grip(cells.theme, state),
    };
    let start: Rc<Cell<Option<(f32, f32)>>> = Rc::default();
    let (down, drag, up, cancel) = (start.clone(), start.clone(), start.clone(), start);
    let (pressing, moving, resetting) = (cells.clone(), cells.clone(), cells.clone());
    element
        .absolute()
        .top(0.0)
        .bottom(0.0)
        .end(0.0)
        .width(GRIP)
        .cursor(CursorIcon::ColResize)
        .focusable(false)
        .touch_action(TouchAction::None)
        .on_pointer_down(move |e| {
            // Not a press on the header, which would sort or move the column.
            e.stop_propagation();
            if e.button() != Some(PointerButton::Primary) {
                return;
            }
            e.prevent_default();
            e.capture_pointer();
            let width = untrack(|| pressing.head.grid.width_of(column));
            down.set(Some((e.position().x, width)));
            state.dragging.set(true);
        })
        .on_pointer_move(move |e| {
            if let Some((x, width)) = drag.get() {
                let delta = e.position().x - x;
                moving
                    .head
                    .grid
                    .resize(column, width + if e.is_rtl() { -delta } else { delta });
            }
        })
        .on_pointer_up(move |_| {
            up.set(None);
            state.dragging.set(false);
        })
        .on_pointer_cancel(move |_| {
            cancel.set(None);
            state.dragging.set(false);
        })
        .on_pointer_enter(move |_| state.hovered.set(true))
        .on_pointer_leave(move |_| state.hovered.set(false))
        .on_double_click(move || resetting.head.grid.refit(column))
        .on_click_event(|e| e.stop_propagation())
}

fn cell<T: 'static>(cells: &Rc<Cells<T>>, column: usize) -> Element {
    let Some(spec) = cells.columns.get(column) else {
        return row();
    };
    let sorting = cells.head.sorting;
    let sort = memo(move || {
        sorting
            .get()
            .and_then(|(at, direction)| (at == column).then_some(direction))
    });
    let state = TableHeader {
        column,
        title: spec.title.clone(),
        sort,
        active: signal(false),
        dragging: signal(false),
    };
    let (active, dragging) = (state.active, state.dragging);
    let shown = match &cells.looks.header {
        Some(view) => view(state),
        None => view::header(cells.theme, state),
    };
    let grid = cells.head.grid.clone();
    let narrow = grid.clone();
    let content = memo(move || narrow.by_content(column));
    let gauged = grid.clone();
    // A content column is measured at its content's own width; any other one
    // cuts its content to the column.
    let inner = mara_ui::column()
        .min_width(0.0)
        .shrink_rx(move || if content.get() { 0.0 } else { 1.0 })
        .child(shown)
        .child(mara_ui::show(content, move |_| {
            gauged.gauge(column).unwrap_or_else(row)
        }));
    let wide = grid.clone();
    let placed = grid.clone();
    // Where the press was; `None` in the flag's place once it became a drag.
    let press: Rc<Cell<Option<f32>>> = Rc::default();
    let dragged = Rc::new(Cell::new(false));
    let (down, drag, up, cancel) = (press.clone(), press.clone(), press.clone(), press);
    let (pressed, sorted) = (dragged.clone(), dragged.clone());
    let (moving, keys, clicks) = (cells.clone(), cells.clone(), cells.clone());
    let current = cells.current;
    let mut element = row()
        .height(cells.head.height)
        .shrink(0.0)
        .width_rx(move || wide.width_of(column))
        .align(Align::Center)
        .justify(spec.justify)
        .padding_x(PAD)
        .text_wrap(false)
        .max_lines(1)
        .ellipsis(true)
        .overflow(Overflow::Hidden)
        .role(Role::ColumnHeader)
        .aria_detail_rx(move || {
            let mut detail = AccessDetail::default();
            detail.row_index = Some(0);
            detail.column_index = Some(placed.position(column));
            detail.sort = sort.get().map(|direction| match direction {
                SortDirection::Ascending => AccessSort::Ascending,
                SortDirection::Descending => AccessSort::Descending,
            });
            Arc::new(detail)
        })
        .aria_label(spec.title.clone())
        .aria_value_rx(move || {
            SharedStr::from_static(match sort.get() {
                Some(SortDirection::Ascending) => "sorted ascending",
                Some(SortDirection::Descending) => "sorted descending",
                None => "",
            })
        })
        .focusable_rx(move || current.get() == column)
        .touch_action(TouchAction::PanY)
        .cursor(if spec.sortable {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        })
        .on_focus(move || {
            active.set(true);
            current.set(column);
        })
        .on_blur(move || active.set(false))
        .on_pointer_down(move |e| {
            if e.button() != Some(PointerButton::Primary) {
                return;
            }
            pressed.set(false);
            down.set(Some(e.position().x));
            e.capture_pointer();
        })
        .on_pointer_move(move |e| {
            let Some(from) = drag.get() else {
                return;
            };
            if !dragged.get() && (e.position().x - from).abs() < SLOP {
                return;
            }
            dragged.set(true);
            dragging.set(true);
            let grid = &moving.head.grid;
            let to = untrack(|| {
                grid.columns
                    .with(|c| slot(&c.order, &c.widths, column, across(&moving, e)))
            });
            moving.place(column, to);
        })
        .on_pointer_up(move |_| {
            up.set(None);
            dragging.set(false);
        })
        .on_pointer_cancel(move |_| {
            cancel.set(None);
            dragging.set(false);
        })
        .on_click_event(move |e| {
            // Keyboard clicks have no button and are never the end of a drag.
            let drag = sorted.replace(false) && e.button().is_some();
            if !drag {
                clicks.sort(column);
            }
        })
        .on_key_down(move |e| keys.keys(column, e));
    if let Some(&focus) = cells.handles.get(column) {
        element = element.focus_handle(focus);
    }
    if cells.refocus.get() == Some(column) {
        cells.refocus.set(None);
        element = element.autofocus();
    }
    let element = element.child(inner);
    if spec.resizable {
        element.child(handle(cells, column))
    } else {
        element
    }
}

pub(super) fn header<T: 'static>(
    head: Head,
    columns: Rc<Vec<Column<T>>>,
    looks: Rc<Looks>,
) -> Element {
    let cx = Scope::current().expect("table requires an active scope");
    let theme = use_theme();
    let grid = head.grid.clone();
    let height = head.height;
    let first = untrack(|| grid.columns.with(|c| c.order.first().copied()));
    let cells = Rc::new(Cells {
        handles: (0..columns.len()).map(|_| cx.focus_handle()).collect(),
        current: cx.signal(first.unwrap_or(0)),
        refocus: Cell::new(None),
        head,
        columns,
        looks,
        theme,
    });
    let group = |frozen: bool| {
        let (grid, cells) = (grid.clone(), cells.clone());
        let looks = cells.looks.clone();
        let titles = row().shrink(0.0).child(each(
            move || grid.group(frozen),
            |&column| column,
            move |_, column: Signal<usize>| cell(&cells, column.get_untracked()),
        ));
        match &looks.bar {
            Some(view) => view(frozen, titles),
            None => view::bar(theme, frozen, titles),
        }
        .height(height)
        .shrink(0.0)
    };
    let across = grid.across;
    // The frozen titles are opaque, over the ones scrolling beneath them.
    let held = (grid.frozen > 0).then(|| {
        column()
            .shrink(0.0)
            .z_index(1)
            .bg_rx(token(theme, |t| t.colors.surface))
            .translate_rx(move || (across.get(), 0.0))
            .in_rtl(|s| s.translate_rx(move || (-across.get(), 0.0)))
            .child(group(true))
    });
    let wide = grid.clone();
    let mut heading = AccessDetail::default();
    heading.row_index = Some(0);
    let strip = row()
        .role(Role::Row)
        .aria_detail(heading)
        .shrink(0.0)
        .width_rx(move || wide.columns.with(|c| c.row))
        .translate_rx(move || (-across.get(), 0.0))
        .in_rtl(|s| s.translate_rx(move || (across.get(), 0.0)))
        .child(held)
        .child(group(false).grow(1.0));
    let scroll = grid.scroll;
    column()
        .height(height)
        .shrink(0.0)
        .align(Align::Start)
        .overflow(Overflow::Hidden)
        // The header is beside the scrolled rows, but the wheel over it should
        // still move them sideways.
        .on_wheel(move |e| {
            let delta = e.delta();
            let x = if delta.x == 0.0 && e.modifiers().shift {
                delta.y
            } else {
                delta.x
            };
            if x != 0.0 {
                scroll.scroll_by(mara_types::Point::new(if e.is_rtl() { x } else { -x }, 0.0));
                e.prevent_default();
            }
        })
        .child(strip)
}
