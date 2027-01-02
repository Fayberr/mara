//! What a tree does: its rows, the keyboard and the pointer.

use super::data::{DropPlace, Shown, TreeData};
use super::drag::Drag;
use super::{Looks, TreeRow, view};
use crate::cursor::{Cursor, KeyAt, RowKeys, Run};
use crate::menu::{TypeAhead, starts_with};
use crate::theme::Theme;
use mara_reactive::{Scope, Signal, untrack};
use mara_types::{Key, PointerButton, SharedStr};
use mara_ui::{
    AccessDetail, Align, BoundsRef, Element, Event, Interactive, ListSignal, OverlayExt,
    PointerType, Role, Styled, column, dynamic, row,
};
use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

/// The room left and right of the rows' content.
const PAD: f32 = 4.0;

pub(super) type CanDrop<K> = Option<Rc<dyn Fn(&K, &K, DropPlace) -> bool>>;

/// What all rows share.
pub(super) struct Body<T, K> {
    pub data: TreeData<T, K>,
    pub name: Rc<dyn Fn(&T) -> String>,
    pub item: Rc<dyn Fn(Scope, Signal<T>) -> Element>,
    pub pick: Cursor<K>,
    pub looks: Looks,
    pub indent: f32,
    pub guides: bool,
    pub on_move: Run<(K, K, DropPlace)>,
    pub can_drop: CanDrop<K>,
    pub typed: RefCell<TypeAhead>,
    pub drag: Drag<K>,
    pub bounds: BoundsRef,
    /// The last press was on an open button, so two of them open and close
    /// rather than activate.
    pub toggled: Cell<bool>,
    pub theme: Signal<Theme>,
}

/// The tree's rows by position, for the keyboard. A waiting row stands for no
/// node.
pub(super) struct Keys<T, K> {
    pub data: TreeData<T, K>,
}

impl<T: Clone + 'static, K: Clone + Hash + Eq + 'static> RowKeys<K> for Keys<T, K> {
    fn with_keys(&self, with: &mut dyn FnMut(usize, &KeyAt<'_, K>)) {
        self.data.shown.with_untracked(|rows| {
            with(rows.len(), &|i| {
                rows.get(i)
                    .filter(|row| !row.waiting)
                    .and_then(|row| self.data.key(row.slot))
            });
        });
    }
}

impl<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static> Body<T, K> {
    fn rows(&self) -> ListSignal<Shown> {
        self.data.shown
    }

    fn row(&self, index: usize) -> Option<Shown> {
        self.rows().with_untracked(|rows| rows.get(index).copied())
    }

    /// The position of the pointer's row, to know it without searching.
    fn pointed(&self, e: &Event, key: &K) -> usize {
        let scroll = untrack(|| self.pick.scroll.info());
        let top = self.bounds.get().map_or(0.0, |r| r.y);
        let guess = (e.position().y - top + scroll.offset.y) / self.pick.height;
        self.pick
            .index_of(key, guess.max(0.0) as usize)
            .unwrap_or(0)
    }

    /// Keeps the cursor on a row when the rows change: on the closed node that
    /// hides it, or where it was.
    pub(super) fn keep_cursor(&self) {
        let Some(key) = untrack(|| self.pick.cursor.get()) else {
            return;
        };
        if self.pick.at().is_some() {
            return;
        }
        let seen = self.pick.last_seen();
        let above = self.data.above(&key);
        let found = above
            .into_iter()
            .rev()
            .find_map(|key| self.pick.index_of(&key, seen).map(|index| (index, key)));
        let count = self.pick.count();
        let near = seen.min(count.saturating_sub(1));
        match found.or_else(|| self.pick.key_at(near).map(|key| (near, key))) {
            Some((index, key)) => self.pick.put(index, key),
            None => {
                self.pick.cursor.set(None);
            }
        }
    }

    /// Jumps to the next row whose name starts with what was typed.
    fn type_to(&self, typed: &str, now: std::time::Instant) {
        let count = self.pick.count();
        let current = self.pick.at();
        let found =
            self.typed
                .borrow_mut()
                .press_with(typed, now, current, count, &mut |index, wanted| {
                    self.row(index)
                        .filter(|row| !row.waiting)
                        .and_then(|row| {
                            self.data
                                .with_item(row.slot, |item| starts_with(&(self.name)(item), wanted))
                        })
                        .unwrap_or(false)
                });
        if let Some(index) = found {
            self.pick.go(index, false, false);
        }
    }

    /// Left closes, or goes to the parent.
    fn left(&self, at: usize) {
        let Some(row) = self.row(at) else {
            return;
        };
        let Some(key) = self.data.key(row.slot) else {
            return;
        };
        if row.open {
            self.data.close(&key);
            self.data.sync();
        } else if let Some(parent) = self.data.above(&key).pop()
            && let Some(index) = self.pick.index_of(&parent, at)
        {
            self.pick.go(index, false, false);
        }
    }

    /// Right opens, or goes to the first child.
    fn right(&self, at: usize) {
        let Some(row) = self.row(at) else {
            return;
        };
        if !row.branch {
        } else if !row.open {
            if let Some(key) = self.data.key(row.slot) {
                self.data.open(&key);
                self.data.sync();
                self.pick.show_row(at);
            }
        } else if self.row(at + 1).is_some_and(|next| !next.waiting) {
            self.pick.go(at + 1, false, false);
        }
    }

    pub(super) fn keys(&self, e: &mut Event) {
        let Some(event) = e.key().cloned() else {
            return;
        };
        self.data.sync();
        if self.dragging() {
            if event.key == Key::Escape {
                self.drag_end(false);
            }
            e.prevent_default();
            e.stop_propagation();
            return;
        }
        let m = event.modifiers;
        if m.alt || m.super_key {
            return;
        }
        let typing = self.typed.borrow().typing(e.time());
        match event.key {
            Key::ArrowLeft | Key::ArrowRight if !m.control && !m.shift => match self.pick.at() {
                Some(at) if (event.key == Key::ArrowLeft) != e.is_rtl() => self.left(at),
                Some(at) => self.right(at),
                None => self.pick.go(0, false, false),
            },
            Key::Space if !typing => return self.pick.keys(e),
            _ => match &event.text {
                Some(text) if !m.control && text.chars().all(|c| !c.is_control()) => {
                    self.type_to(text, e.time());
                }
                _ => return self.pick.keys(e),
            },
        }
        e.prevent_default();
        e.stop_propagation();
    }
}

/// The room before an item: one column for each level, with its guide line.
fn indent<T: 'static, K: 'static>(
    body: &Rc<Body<T, K>>,
    depth: mara_reactive::Memo<u16>,
) -> Element {
    let step = body.indent;
    if !body.guides {
        return column()
            .shrink(0.0)
            .width_rx(move || step * f32::from(depth.get()));
    }
    let drawing = body.clone();
    row()
        .shrink(0.0)
        .align_self(Align::Stretch)
        .child(dynamic(move |_| {
            let levels = (0..depth.get()).map(|_| {
                let line = match &drawing.looks.guide {
                    Some(view) => view(()),
                    None => view::guide(drawing.theme),
                };
                column().width(step).shrink(0.0).child(line)
            });
            row().align_self(Align::Stretch).children(levels)
        }))
}

/// The row that stands for children on their way.
fn waiting<T: 'static, K: 'static>(
    body: &Rc<Body<T, K>>,
    cx: Scope,
    shown: Signal<Shown>,
) -> Element {
    let view = match &body.looks.waiting {
        Some(view) => view(()),
        None => view::waiting(body.theme),
    };
    let depth = cx.memo(move || shown.with(|s| s.depth));
    row()
        .height(body.pick.height)
        .shrink(0.0)
        .align(Align::Center)
        .padding_x(PAD)
        .role(Role::Status)
        .aria_label("Loading")
        .child(indent(body, depth))
        .child(view)
}

pub(super) fn line<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static>(
    body: &Rc<Body<T, K>>,
    cx: Scope,
    shown: Signal<Shown>,
) -> Element {
    // A row keeps its node for as long as it exists.
    let first = shown.get_untracked();
    if first.waiting {
        return waiting(body, cx, shown);
    }
    let data = body.data;
    let (Some(key), Some(start)) = (data.key(first.slot), data.item(first.slot)) else {
        return row().height(body.pick.height).shrink(0.0);
    };
    let item = cx.signal(start);
    cx.effect(move || {
        let slot = shown.with(|s| s.slot);
        if let Some(now) = data.item(slot)
            && item.with_untracked(|old| *old != now)
        {
            item.set(now);
        }
    });
    let pick = &body.pick;
    let (selection, cursor, focused) = (pick.selection, pick.cursor, pick.focused);
    let own = key.clone();
    let selected = cx.memo(move || selection.with(|s| s.contains(&own)));
    let own = key.clone();
    let active = cx.memo(move || focused.get() && cursor.with(|c| c.as_ref() == Some(&own)));
    let (target, dragged_key) = (body.drag.target, body.drag.dragged);
    let own = key.clone();
    let drop = cx.memo(move || {
        target.with(|t| {
            t.as_ref()
                .filter(|(k, _)| *k == own)
                .map(|&(_, place)| place)
        })
    });
    let own = key.clone();
    let dragged = cx.memo(move || dragged_key.with(|k| k.as_ref() == Some(&own)));
    let state = TreeRow {
        shown,
        selected,
        active,
        hovered: cx.signal(false),
        drop,
        dragged,
    };

    let depth = cx.memo(move || shown.with(|s| s.depth));
    let branch = cx.memo(move || shown.with(|s| s.branch));
    let toggling = body.clone();
    let opening = key.clone();
    let looks = body.clone();
    let toggle = column()
        .width_rx(crate::style::symbol(body.theme, 16.0))
        .shrink(0.0)
        .align_self(Align::Stretch)
        .center()
        .child(mara_ui::show(branch, move |_| match &looks.looks.toggle {
            Some(view) => view(state),
            None => view::toggle(looks.theme, state),
        }))
        // Presses here open and close; they choose nothing.
        .on_pointer_down(move |e| {
            if branch.get_untracked() && e.button() == Some(PointerButton::Primary) {
                toggling.toggled.set(true);
                e.focus(toggling.pick.list);
                e.prevent_default();
                e.stop_propagation();
            }
        });
    let clicking = body.clone();
    let toggle = toggle.on_click_event(move |e| {
        if branch.get_untracked() {
            let open = shown.with_untracked(|s| s.open);
            clicking.data.set_open(&opening, !open);
            e.stop_propagation();
        }
    });
    let parts = row()
        .height(body.pick.height)
        .shrink(1.0)
        .grow(1.0)
        .min_width(0.0)
        .align(Align::Center)
        .padding_x(PAD)
        .text_wrap(false)
        .max_lines(1)
        .ellipsis(true)
        .child(indent(body, depth))
        .child(toggle)
        .child(
            column()
                .min_width(0.0)
                .grow(1.0)
                .margin_start(4.0)
                .child((body.item)(cx, item)),
        );
    let element = match &body.looks.row {
        Some(view) => view(state, parts),
        None => view::line(body.theme, state, body.indent, parts),
    };

    let place = cx.node_ref();
    let reported = pick.reported;
    cx.effect(move || {
        if active.get() {
            reported.set(Some(place));
        }
    });
    let (pressing, tapping, activating) = (body.clone(), body.clone(), body.clone());
    let (pressed, tapped, activated) = (key.clone(), key.clone(), key);
    let naming = body.name.clone();
    let hovered = state.hovered;
    element
        .height(body.pick.height)
        .shrink(0.0)
        .role(Role::TreeItem)
        .focusable(false)
        .node_ref(place)
        .aria_label_rx(move || SharedStr::from(item.with(|item| naming(item))))
        .aria_selected_rx(move || selected.get())
        .aria_detail_rx(move || {
            let s = shown.get();
            let mut detail = AccessDetail::default();
            detail.level = Some(usize::from(s.depth) + 1);
            detail.expanded = s.branch.then_some(s.open);
            detail.position = Some(s.position as usize);
            detail.set_size = Some(s.siblings as usize);
            Arc::new(detail)
        })
        .on_pointer_enter(move |_| hovered.set(true))
        .on_pointer_leave(move |_| hovered.set(false))
        // The list keeps the focus, and Shift+click selects no text.
        .on_pointer_down(move |e| {
            pressing.toggled.set(false);
            pressing.drag_press(e, &pressed);
            // A finger may be about to scroll: it selects on the tap.
            if e.pointer_type() == PointerType::Mouse {
                e.prevent_default();
                if matches!(
                    e.button(),
                    Some(PointerButton::Primary | PointerButton::Secondary)
                ) {
                    let index = pressing.pointed(e, &pressed);
                    pressing.pick.press(e, index, &pressed);
                }
            }
        })
        .on_click_event(move |e| {
            if e.pointer_type() != PointerType::Mouse && e.button().is_some() {
                let index = tapping.pointed(e, &tapped);
                tapping.pick.press(e, index, &tapped);
            }
        })
        .on_double_click(move || {
            if activating.toggled.get() {
                return;
            }
            let row = shown.get_untracked();
            if row.branch {
                activating.data.set_open(&activated, !row.open);
            }
            activating.pick.activate(activated.clone());
        })
}
