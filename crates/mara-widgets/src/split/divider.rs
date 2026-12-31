//! How a divider behaves: dragging, keys, double click and what it tells a
//! screen reader.

use super::SplitAxis;
use super::size::{Limits, Moved, PaneSize, moved, stored};
use crate::part::Part;
use mara_reactive::{Scope, Signal, signal, untrack};
use mara_scene::Scene;
use mara_types::{CursorIcon, Key, PointerButton, Rect, SharedStr, Size};
use mara_ui::{
    AccessDetail, BoundsRef, Element, Event, Interactive, Leaf, LeafCx, Role, Styled, TouchAction,
    column, leaf,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

const STEP: f32 = 10.0;
const PAGE: f32 = 50.0;

/// What the dividers of one split work on.
pub(super) struct Areas {
    pub axis: SplitAxis,
    pub sizes: Signal<Vec<PaneSize>>,
    pub declared: Vec<PaneSize>,
    pub limits: Vec<Limits>,
    pub collapsed: Vec<Option<Signal<bool>>>,
    /// The pane a closed one lends its room to, set by the divider closing it.
    pub heirs: Vec<Cell<Option<usize>>>,
    /// Where each pane was last painted, unrounded, to move dividers from.
    pub bounds: Vec<BoundsRef>,
    /// Each pane's size as last painted, to report.
    pub shown: Vec<Signal<f32>>,
    pub scale: Rc<Cell<f32>>,
}

impl Areas {
    /// The stored size of every pane. Reactive.
    pub fn sizes(&self) -> Vec<PaneSize> {
        self.sizes.with(|stored| {
            self.declared
                .iter()
                .enumerate()
                .map(|(i, &fallback)| stored.get(i).map_or(fallback, |s| s.or(fallback)))
                .collect()
        })
    }

    /// Which panes are closed. Reactive.
    pub fn collapsed(&self) -> Vec<bool> {
        self.collapsed
            .iter()
            .map(|c| c.is_some_and(|c| c.get()))
            .collect()
    }

    pub fn heirs(&self) -> Vec<Option<usize>> {
        self.heirs.iter().map(Cell::get).collect()
    }

    /// Closes pane `index` into the pane across the divider after `at`.
    fn close(&self, index: usize, at: usize) {
        let Some(Some(signal)) = self.collapsed.get(index) else {
            return;
        };
        if signal.get_untracked() {
            return;
        }
        if let Some(heir) = self.heirs.get(index) {
            heir.set(Some(if index == at { at + 1 } else { at }));
        }
        signal.set(true);
    }

    fn open(&self, index: usize) {
        if let Some(Some(signal)) = self.collapsed.get(index)
            && signal.get_untracked()
        {
            signal.set(false);
        }
    }

    /// The panes as they are now, to move a divider from.
    fn now(&self) -> Start {
        let collapsed = untrack(|| self.collapsed());
        let sizes = untrack(|| self.sizes());
        // `None` for a pane that was never on screen, as in a scrolled area.
        let seen: Vec<Option<f32>> = self
            .bounds
            .iter()
            .zip(&self.shown)
            .zip(&collapsed)
            .map(|((bounds, shown), &gone)| match bounds.get() {
                _ if gone => Some(0.0),
                Some(r) => Some(match self.axis {
                    SplitAxis::Row => r.width,
                    SplitAxis::Column => r.height,
                }),
                None => Some(shown.get_untracked()).filter(|&px| px > 0.0),
            })
            .collect();
        // Estimate those from the stored size and the shares that were seen.
        let (mut pixels, mut weights) = (0.0, 0.0);
        for (size, px) in sizes.iter().zip(&seen) {
            if let (PaneSize::Share(w), Some(px)) = (size, px)
                && *px > 0.0
            {
                pixels += px;
                weights += w;
            }
        }
        let unit = if weights > 0.0 { pixels / weights } else { 0.0 };
        let measured = seen
            .iter()
            .zip(&sizes)
            .map(|(px, size)| {
                px.unwrap_or(match *size {
                    PaneSize::Px(px) => px,
                    PaneSize::Share(w) => w * unit,
                })
            })
            .collect();
        Start {
            pointer: 0.0,
            sizes,
            collapsed,
            measured,
        }
    }

    /// Moves the divider after pane `at` by `delta` from where `start` was.
    fn apply(&self, at: usize, start: &Start, delta: f32, may_collapse: bool) {
        let (Some(&first), Some(&second)) = (self.limits.get(at), self.limits.get(at + 1)) else {
            return;
        };
        let Some(to): Option<Moved> = moved(
            start.measured[at],
            start.measured[at + 1],
            delta,
            first,
            second,
            may_collapse,
        ) else {
            return;
        };
        let next = stored(
            &start.sizes,
            &start.collapsed,
            &self.heirs(),
            &start.measured,
            at,
            to,
        );
        for (index, gone) in [(at, to.collapse_before), (at + 1, to.collapse_after)] {
            if gone {
                self.close(index, at);
            } else {
                self.open(index);
            }
        }
        if self.sizes.with_untracked(|now| *now != next) {
            self.sizes.set(next);
        }
    }

    fn restore(&self, start: &Start) {
        for (index, &was) in start.collapsed.iter().enumerate() {
            // A pane closed again goes where it was before.
            if let Some(Some(signal)) = self.collapsed.get(index)
                && signal.get_untracked() != was
            {
                signal.set(was);
            }
        }
        self.sizes.set(start.sizes.clone());
    }

    fn reset(&self) {
        for (index, heir) in self.heirs.iter().enumerate() {
            heir.set(None);
            self.open(index);
        }
        self.sizes.set(self.declared.clone());
    }
}

/// The panes when a move began.
struct Start {
    pointer: f32,
    sizes: Vec<PaneSize>,
    collapsed: Vec<bool>,
    measured: Vec<f32>,
}

/// The state of one divider, for the view that draws it.
#[derive(Clone)]
pub struct SplitDivider {
    index: usize,
    axis: SplitAxis,
    inset: f32,
    dragging: Signal<bool>,
    hovered: Signal<bool>,
    focused: Signal<bool>,
    areas: Rc<Areas>,
}

impl std::fmt::Debug for SplitDivider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SplitDivider")
            .field("index", &self.index)
            .field("axis", &self.axis)
            .finish_non_exhaustive()
    }
}

impl SplitDivider {
    /// 0 for the divider after the first pane.
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn axis(&self) -> SplitAxis {
        self.axis
    }

    /// How far the view's element reaches beyond the divider line on each of
    /// its two long sides. Padding it by this much leaves exactly the line.
    pub fn inset(&self) -> f32 {
        self.inset
    }

    /// Whether the pointer is moving it. Reactive.
    pub fn dragging(&self) -> bool {
        self.dragging.get()
    }

    /// Whether the pointer is over it. Reactive.
    pub fn hovered(&self) -> bool {
        self.hovered.get()
    }

    /// Whether it has the focus and was not given it by a press. Reactive.
    pub fn keyboard_focused(&self) -> bool {
        self.focused.get()
    }

    /// Whether a pane beside it is collapsed. Reactive.
    pub fn collapsed(&self) -> bool {
        let gone = |i: usize| {
            self.areas
                .collapsed
                .get(i)
                .is_some_and(|c| c.is_some_and(|c| c.get()))
        };
        gone(self.index) || gone(self.index + 1)
    }
}

/// Records how large a pane was painted.
pub(super) struct Measure {
    pub axis: SplitAxis,
    pub size: Signal<f32>,
}

impl Leaf for Measure {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, _out: &mut Scene) {
        let physical = match self.axis {
            SplitAxis::Row => rect.width,
            SplitAxis::Column => rect.height,
        };
        let size = physical / cx.scale;
        if self.size.try_with(|&now| (now - size).abs() > 0.01) == Some(true) {
            self.size.set(size);
        }
    }
}

/// The room a divider takes between two panes: a logical pixel, rounded to
/// whole physical ones so that nothing beside it lands between pixels.
struct Hairline(Rc<Cell<f32>>);

impl Leaf for Hairline {
    fn measure(&mut self, cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        self.0.set(cx.scale);
        let side = (cx.scale + 1e-3).floor().max(1.0) / cx.scale;
        Size::new(side, side)
    }

    fn paint(&mut self, _: &mut LeafCx<'_>, _: Rect, _: &mut Scene) {}
}

/// The divider after pane `at`: its room between the panes, and over it the
/// element of `view` with its behaviour.
pub(super) fn slot(
    areas: Rc<Areas>,
    at: usize,
    name: SharedStr,
    grab: f32,
    view: &Part<SplitDivider>,
) -> Element {
    let cx = Scope::current().expect("a split requires an active scope");
    let axis = areas.axis;
    let state = SplitDivider {
        index: at,
        axis,
        inset: (grab - 1.0) / 2.0,
        dragging: signal(false),
        hovered: signal(false),
        focused: signal(false),
        areas: areas.clone(),
    };
    let (dragging, hovered, focused) = (state.dragging, state.hovered, state.focused);
    let reach = -state.inset;
    let row = axis == SplitAxis::Row;
    let start: Rc<RefCell<Option<Start>>> = Rc::default();
    // Whether the focus came from a press, which shows no keyboard highlight.
    let pressed = cx.signal(false);

    // A column split reports the pane below, so that the arrow that moves the
    // divider up also raises the value.
    let reported = if row { at } else { at + 1 };
    let of = areas.clone();
    let value = move || {
        let gone = of
            .collapsed
            .get(reported)
            .is_some_and(|c| c.is_some_and(|c| c.get()));
        if gone {
            SharedStr::from_static("collapsed")
        } else {
            SharedStr::from(format!("{}", of.shown[reported].get().round()))
        }
    };

    // The same position as numbers, with how far it can go.
    let ranged = areas.clone();
    let range = move || {
        let mut detail = AccessDetail::default();
        let other = if row { at + 1 } else { at };
        let size = |i: usize| f64::from(ranged.shown.get(i).map_or(0.0, |s| s.get()).round());
        let limit = |i: usize| ranged.limits.get(i).copied();
        if let (Some(own), Some(beside)) = (limit(reported), limit(other)) {
            let now = size(reported);
            let room = (now + size(other) - f64::from(beside.min)).max(0.0);
            let low = if own.collapsible {
                0.0
            } else {
                f64::from(own.min)
            };
            detail.min = Some(low);
            detail.max = Some(f64::from(own.max).min(room).max(low));
            detail.now = Some(now);
        }
        Arc::new(detail)
    };

    let along = move |e: &Event| {
        if !row {
            e.position().y
        } else if e.is_rtl() {
            -e.position().x
        } else {
            e.position().x
        }
    };
    let (down, drag, up) = (start.clone(), start.clone(), start.clone());
    let (cancel, keys) = (start.clone(), start);
    let (pressing, moving, pressing_keys, reset) =
        (areas.clone(), areas.clone(), areas.clone(), areas);
    let finish = move |slot: &RefCell<Option<Start>>| {
        slot.borrow_mut().take();
        dragging.set(false);
    };

    // Above the other dividers while in use, so that a thicker line is whole.
    let raised = move || {
        if dragging.get() || hovered.get() || focused.get() {
            2
        } else {
            1
        }
    };
    let scale = reset.scale.clone();
    let element = view(state)
        .absolute()
        .top(if row { 0.0 } else { reach })
        .bottom(if row { 0.0 } else { reach })
        .left(if row { reach } else { 0.0 })
        .right(if row { reach } else { 0.0 })
        .role(Role::Separator)
        .focusable(true)
        .cursor(if row {
            CursorIcon::ColResize
        } else {
            CursorIcon::RowResize
        })
        .touch_action(TouchAction::None)
        .aria_label(name)
        .aria_value_rx(value)
        .aria_detail_rx(range)
        .on_pointer_down(move |e| {
            if e.button() != Some(PointerButton::Primary) {
                return;
            }
            e.capture_pointer();
            let mut began = pressing.now();
            began.pointer = along(e);
            *down.borrow_mut() = Some(began);
            pressed.set(true);
            focused.set(false);
            dragging.set(true);
        })
        .on_pointer_move(move |e| {
            if let Some(began) = drag.borrow().as_ref() {
                // Whole physical pixels, so that nothing lands between two.
                let scale = moving.scale.get();
                let delta = ((along(e) - began.pointer) * scale).round() / scale;
                moving.apply(at, began, delta, true);
            }
        })
        .on_pointer_up(move |e| {
            if e.button() == Some(PointerButton::Primary) {
                finish(&up);
            }
        })
        .on_pointer_cancel(move |_| finish(&cancel))
        .on_pointer_enter(move |_| hovered.set(true))
        .on_pointer_leave(move |_| hovered.set(false))
        .on_double_click(move || reset.reset())
        .on_focus(move || {
            if !pressed.get_untracked() {
                focused.set(true);
            }
        })
        .on_blur(move || {
            pressed.set(false);
            focused.set(false);
        })
        .on_key_down(move |e| {
            let Some(event) = e.key() else {
                return;
            };
            let m = event.modifiers;
            if m.control || m.alt || m.super_key {
                return;
            }
            let step = if m.shift { PAGE } else { STEP };
            // Arrows move the divider the way they point. In a row Up and
            // Down also raise and lower the value, as for any slider.
            let delta = match crate::style::reading_key(&event.key, e.is_rtl() && row) {
                Key::ArrowRight if row => step,
                Key::ArrowLeft if row => -step,
                Key::ArrowUp if row => step,
                Key::ArrowDown if row => -step,
                Key::ArrowDown => step,
                Key::ArrowUp => -step,
                Key::PageUp => {
                    if row {
                        PAGE
                    } else {
                        -PAGE
                    }
                }
                Key::PageDown => {
                    if row {
                        -PAGE
                    } else {
                        PAGE
                    }
                }
                Key::Home => -f32::MAX,
                Key::End => f32::MAX,
                Key::Enter | Key::Space => {
                    // The closed one opens; else the first that can closes.
                    let areas = &pressing_keys;
                    let closed = untrack(|| areas.collapsed());
                    let can = |i: &usize| areas.collapsed.get(*i).is_some_and(Option::is_some);
                    let both = [at, at + 1];
                    if let Some(&open) = both.iter().find(|&&i| closed.get(i) == Some(&true)) {
                        areas.open(open);
                    } else if let Some(&shut) = both.iter().find(|&i| can(i)) {
                        areas.close(shut, at);
                    }
                    0.0
                }
                Key::Escape => {
                    let Some(began) = keys.borrow_mut().take() else {
                        return;
                    };
                    dragging.set(false);
                    pressing_keys.restore(&began);
                    0.0
                }
                _ => return,
            };
            e.prevent_default();
            e.stop_propagation();
            pressed.set(false);
            focused.set(true);
            if delta != 0.0 {
                let now = pressing_keys.now();
                // The arrow toward a closed pane opens it again.
                let opens = if delta > 0.0 { at } else { at + 1 };
                if now.collapsed.get(opens) == Some(&true) {
                    pressing_keys.open(opens);
                } else {
                    pressing_keys.apply(at, &now, delta, false);
                }
            }
        });
    column()
        .shrink(0.0)
        .z_index_rx(raised)
        .child(leaf(Hairline(scale), || ()))
        .child(element)
}
