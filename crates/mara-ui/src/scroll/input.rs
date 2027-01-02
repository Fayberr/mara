//! Wheel, scrollbar dragging, keyboard scrolling and revealing elements.

use super::Command;
use super::bar::{self, BarPart};
use super::state::Drag;
use crate::sticky::Above;
use crate::tree::NodeId;
use crate::ui::Ui;
use mara_types::{Insets, Key, KeyEvent, Point, PointerId, Rect};
use taffy::style::Overflow;

/// How far an arrow key moves.
const ARROW: f32 = 40.0;

impl Ui {
    fn scrolls(&self, id: NodeId) -> (bool, bool) {
        self.tree.nodes.get(id).map_or((false, false), |n| {
            let o = n.computed.layout.overflow;
            (o.x == Overflow::Scroll, o.y == Overflow::Scroll)
        })
    }

    /// Scrolls the nearest containers that can still move. A positive delta
    /// moves toward the start, as wheel events do.
    pub(crate) fn wheel_scroll(&mut self, target: NodeId, delta: Point, smooth: bool) -> bool {
        // A touchpad, a finger and its momentum can pull content past its end.
        self.chain(target, Point::new(-delta.x, -delta.y), smooth, !smooth)
    }

    /// Moves toward the end for positive values. Each axis goes to the first
    /// container from `target` upward that has room left that way, but not past
    /// one that keeps scrolling to itself.
    pub(crate) fn chain_scroll(&mut self, target: NodeId, delta: Point, smooth: bool) -> bool {
        self.chain(target, delta, smooth, false)
    }

    fn chain(&mut self, target: NodeId, delta: Point, smooth: bool, pulls: bool) -> bool {
        let pulls = pulls && !self.tree.reduced_motion;
        // Only a finger says when it lets go.
        let heard = (pulls && !self.scroll_held()).then(|| (self.clock)());
        // The first containers that can be pulled, across and down.
        let mut elastic = (None, None);
        let (mut x, mut y) = (delta.x, delta.y);
        let mut moved = false;
        let mut next = Some(target);
        while let Some(id) = next {
            let Some(node) = self.tree.nodes.get(id) else {
                break;
            };
            next = node.parent;
            let (least, most) = node.scroll_range();
            let bounces = pulls && node.computed.paint.scroll().bounce;
            if pulls && node.scroller.as_ref().is_some_and(|s| s.pull.is_some()) {
                let rest = self.tree.give_back(id, Point::new(x, y), heard);
                moved |= rest != Point::new(x, y);
                (x, y) = (rest.x, rest.y);
            }
            let Some(node) = self.tree.nodes.get(id) else {
                break;
            };
            // A step goes to an item. What follows a hand settles later.
            let snaps = smooth && node.computed.paint.scroll().snap.is_some();
            let (sx, sy) = self.scrolls(id);
            let contained = node.computed.paint.scroll().contain;
            let at = self.tree.scroll_target(id);
            let mut to = at;
            // What of a step goes past the end.
            let mut over = Point::ZERO;
            let (mut stepped_x, mut stepped_y) = (0.0, 0.0);
            if sx && x != 0.0 {
                let new = (at.x + x).clamp(least.x, most.x);
                if new != at.x {
                    to.x = new;
                    over.x = at.x + x - new;
                    stepped_x = std::mem::take(&mut x);
                }
            }
            if sy && y != 0.0 {
                let new = (at.y + y).clamp(least.y, most.y);
                if new != at.y {
                    to.y = new;
                    over.y = at.y + y - new;
                    stepped_y = std::mem::take(&mut y);
                }
            }
            if to != at && snaps {
                let step = Point::new(stepped_x, stepped_y);
                if self.tree.scroll_snapped(id, to, step, true) {
                    moved = true;
                } else {
                    // No item that way, so the step is for the next container.
                    (x, y) = (x + stepped_x, y + stepped_y);
                }
            } else if to != at {
                moved |= self.tree.scroll_to(id, to, smooth);
            }
            if bounces {
                if over != Point::ZERO {
                    self.tree.pull(id, over, heard);
                }
                if sx && most.x > least.x {
                    elastic.0 = elastic.0.or(Some(id));
                }
                if sy && most.y > least.y {
                    elastic.1 = elastic.1.or(Some(id));
                }
            }
            if contained || next.is_none() {
                // Nobody else gets what is left.
                let held = |axis: bool| axis || next.is_none();
                if let Some(id) = elastic.0.filter(|_| x != 0.0 && held(sx)) {
                    self.tree.pull(id, Point::new(x, 0.0), heard);
                    moved = true;
                }
                if let Some(id) = elastic.1.filter(|_| y != 0.0 && held(sy)) {
                    self.tree.pull(id, Point::new(0.0, y), heard);
                    moved = true;
                }
            }
            if contained {
                x = if sx { 0.0 } else { x };
                y = if sy { 0.0 } else { y };
            }
        }
        moved
    }

    /// Where the pointer is along a container, in its own coordinates.
    fn bar_of(&self, id: NodeId, vertical: bool) -> Option<bar::Bar> {
        bar::bar(self.tree.nodes.get(id)?, vertical, true)
    }

    /// A press on a scrollbar. Returns whether it was one.
    pub(crate) fn scrollbar_press(&mut self, pointer: PointerId, at: Point) -> bool {
        let Some((id, part)) = self.display.part_at(at) else {
            return false;
        };
        let Some(local) = self.display.local(id, at) else {
            return false;
        };
        let vertical = matches!(
            part,
            BarPart::Thumb { vertical: true } | BarPart::Track { vertical: true }
        );
        let Some(bar) = self.bar_of(id, vertical) else {
            return false;
        };
        let along = if vertical { local.y } else { local.x };
        let offset = self.tree.scroll_target(id);
        match part {
            BarPart::Thumb { .. } => {
                let from = if vertical { offset.y } else { offset.x };
                self.tree.scroll_to(id, offset, false);
                if let Some(scroller) = self.tree.scroller(id) {
                    scroller.drag = Some(Drag {
                        vertical,
                        grab: along,
                        from,
                        ratio: bar.ratio,
                    });
                }
                self.dragging = Some((pointer, id));
                self.tree.paint_dirty = true;
            }
            // A page toward the pointer.
            BarPart::Track { .. } => {
                let (start, view) = if vertical {
                    (bar.thumb.y, bar.track.height)
                } else {
                    (bar.thumb.x, bar.track.width)
                };
                let page = if along < start { -view } else { view } * 0.9;
                let to = if vertical {
                    Point::new(offset.x, offset.y + page)
                } else {
                    Point::new(offset.x + page, offset.y)
                };
                let step = Point::new(to.x - offset.x, to.y - offset.y);
                self.tree.scroll_snapped(id, to, step, true);
            }
        }
        true
    }

    /// Follows a held thumb. Returns whether one is held.
    pub(crate) fn scrollbar_drag(&mut self, pointer: PointerId, at: Point) -> bool {
        let Some((_, id)) = self.dragging.filter(|d| d.0 == pointer) else {
            return false;
        };
        let local = self.display.local(id, at);
        let drag = self.tree.scroller(id).and_then(|s| s.drag);
        let (Some(local), Some(drag)) = (local, drag) else {
            self.dragging = None;
            return false;
        };
        let along = if drag.vertical { local.y } else { local.x };
        let new = drag.from + (along - drag.grab) * drag.ratio;
        let current = self.tree.scroll_target(id);
        let to = if drag.vertical {
            Point::new(current.x, new)
        } else {
            Point::new(new, current.y)
        };
        self.tree.scroll_to(id, to, false);
        true
    }

    /// Lets go of a thumb held by `pointer`, or by any with `None`.
    pub(crate) fn scrollbar_release(&mut self, pointer: Option<PointerId>) -> bool {
        let Some((_, id)) = self.dragging.take_if(|d| pointer.is_none_or(|p| d.0 == p)) else {
            return false;
        };
        if let Some(scroller) = self.tree.scroller(id) {
            scroller.drag = None;
            scroller.wake(None);
        }
        self.tree.let_go();
        self.tree.paint_dirty = true;
        true
    }

    /// Shows the bars of containers whose edge the pointer is near.
    pub(crate) fn scrollbar_hover(&mut self, under: Option<NodeId>, at: Option<Point>) {
        let path = under.map_or_else(Vec::new, |n| self.tree.path_to(n));
        let mut over = Vec::new();
        for &id in &path {
            let (sx, sy) = self.scrolls(id);
            if !(sx || sy) {
                continue;
            }
            let Some(local) = at.and_then(|at| self.display.local(id, at)) else {
                continue;
            };
            let within = |bar: Option<bar::Bar>| bar.is_some_and(|b| b.track.contains(local));
            let vertical = sy && within(self.bar_of(id, true));
            let horizontal = sx && within(self.bar_of(id, false));
            if vertical || horizontal {
                over.push((id, vertical, horizontal));
            }
        }
        // Those hovered before but not now, then the ones hovered now.
        let mut changed: Vec<(NodeId, bool, bool)> = self
            .bar_hover
            .iter()
            .filter(|id| !over.iter().any(|o| o.0 == **id))
            .map(|&id| (id, false, false))
            .collect();
        changed.extend(over.iter().copied());
        self.bar_hover = over.iter().map(|o| o.0).collect();
        for (id, vertical, horizontal) in changed {
            let Some(scroller) = self.tree.scroller(id) else {
                continue;
            };
            if (scroller.hover_vertical, scroller.hover_horizontal) == (vertical, horizontal) {
                continue;
            }
            scroller.hover_vertical = vertical;
            scroller.hover_horizontal = horizontal;
            scroller.wake(None);
            self.tree.paint_dirty = true;
        }
    }

    /// The first container that scrolls, in tree order.
    fn first_scroll_container(&self) -> Option<NodeId> {
        // Not behind a dialog that keeps the keyboard.
        let mut stack = self.tab_roots();
        stack.reverse();
        while let Some(id) = stack.pop() {
            let (sx, sy) = self.scrolls(id);
            let can = self
                .tree
                .nodes
                .get(id)
                .is_some_and(|n| n.scroll_max != Point::ZERO);
            if (sx || sy) && can && self.tree.is_present(id) {
                return Some(id);
            }
            if let Some(node) = self.tree.nodes.get(id) {
                stack.extend(node.layout_children.iter().rev());
            }
        }
        None
    }

    /// Arrows, Page Up and Down, Home, End and Space.
    pub(crate) fn scroll_key(&mut self, key: &KeyEvent) -> bool {
        if key.modifiers.control || key.modifiers.alt || key.modifiers.super_key {
            return false;
        }
        // From the focused element, else what the pointer is over, else the
        // main content.
        let Some(from) = self
            .input
            .focus
            .or_else(|| self.input.hover.last().copied())
            .filter(|&n| self.scrolling_ancestor(n).is_some())
            .or_else(|| self.first_scroll_container())
        else {
            return false;
        };
        let Some(container) = self.scrolling_ancestor(from) else {
            return false;
        };
        let page = self
            .tree
            .nodes
            .get(container)
            .map_or(0.0, |n| (n.layout.size.height - ARROW).max(ARROW));
        let far = 1.0e9;
        let delta = match key.key {
            Key::ArrowUp => Point::new(0.0, -ARROW),
            Key::ArrowDown => Point::new(0.0, ARROW),
            Key::ArrowLeft => Point::new(-ARROW, 0.0),
            Key::ArrowRight => Point::new(ARROW, 0.0),
            Key::PageUp => Point::new(0.0, -page),
            Key::PageDown => Point::new(0.0, page),
            Key::Space if key.modifiers.shift => Point::new(0.0, -page),
            Key::Space => Point::new(0.0, page),
            Key::Home => Point::new(0.0, -far),
            Key::End => Point::new(0.0, far),
            _ => return false,
        };
        self.chain_scroll(from, delta, true)
    }

    fn scrolling_ancestor(&self, from: NodeId) -> Option<NodeId> {
        let mut next = Some(from);
        while let Some(id) = next {
            let (sx, sy) = self.scrolls(id);
            let node = self.tree.nodes.get(id)?;
            if (sx || sy) && node.scroll_max != Point::ZERO {
                return Some(id);
            }
            next = node.parent;
        }
        None
    }

    /// Scrolls every container around `id` as little as needed to show it.
    /// With `only`, just that container.
    pub(crate) fn reveal(&mut self, id: NodeId, only: Option<NodeId>, smooth: bool) {
        if let Some(rect) = self.tree.window_rect(id) {
            self.reveal_rect(id, rect, only, smooth);
        }
    }

    /// The same for a part of `id`, given in the window.
    pub(crate) fn reveal_rect(
        &mut self,
        id: NodeId,
        rect: Rect,
        only: Option<NodeId>,
        smooth: bool,
    ) {
        let path = self.tree.path_to(id);
        // What inner containers are about to move the element by.
        let mut shift = Point::ZERO;
        for &container in path.iter().rev().skip(1) {
            let (sx, sy) = self.scrolls(container);
            if !(sx || sy) || only.is_some_and(|o| o != container) {
                continue;
            }
            let Some(around) = self.tree.window_rect(container) else {
                continue;
            };
            let Some(node) = self.tree.nodes.get(container) else {
                continue;
            };
            let view = around.inset(crate::layout::frame(&node.layout));
            let view = self.tree.covered.leaves(view);
            let rect = rect.translate(Point::new(-shift.x, -shift.y));
            let current = node.scroll;
            let mut by = missing(rect, view, (sx, sy));
            let mut view = view;
            if let Some(above) = Above::new(&self.tree, id, container) {
                // What is held, and where, depends on the offset. Each round finds what
                // covers the element at the last one, and what is taken only grows.
                let (whole, mut covered) = (view, Insets::ZERO);
                loop {
                    let to = node.clamp_scroll(Point::new(current.x + by.x, current.y + by.y));
                    let moved = Point::new(to.x - current.x, to.y - current.y);
                    let there = rect.translate(Point::new(-moved.x, -moved.y));
                    let wider = above.cover(there, whole, moved, covered);
                    if wider == covered {
                        break;
                    }
                    covered = wider;
                    view = whole.inset(covered);
                    by = missing(rect, view, (sx, sy));
                }
                if covered != Insets::ZERO {
                    // Painting rounds the offset, which must not put a line of pixels back.
                    let s = self.tree.scale;
                    let on_pixel = |at: f32, by: f32| {
                        let to = (at + by) * s;
                        if by < 0.0 {
                            (to + 1.0 / 64.0).floor() / s - at
                        } else if by > 0.0 {
                            (to - 1.0 / 64.0).ceil() / s - at
                        } else {
                            0.0
                        }
                    };
                    by = Point::new(on_pixel(current.x, by.x), on_pixel(current.y, by.y));
                }
            }
            if by == Point::ZERO {
                continue;
            }
            let to = Point::new(current.x + by.x, current.y + by.y);
            if node.computed.paint.scroll().snap.is_some() {
                // The offsets at which all of the element shows.
                let first = Point::new(current.x + rect.x - view.x, current.y + rect.y - view.y);
                let last = Point::new(
                    current.x + Rect::right(rect) - view.right(),
                    current.y + rect.bottom() - view.bottom(),
                );
                self.tree
                    .reveal_snapped(container, to, [first, last], smooth);
            } else {
                self.tree.scroll_to(container, to, smooth);
            }
            let new = self.tree.scroll_target(container);
            shift = Point::new(shift.x + new.x - current.x, shift.y + new.y - current.y);
        }
    }

    /// Runs what handles asked for, now that sizes are known.
    pub(crate) fn run_scroll_commands(&mut self) -> bool {
        let commands = self.tree.take_commands();
        let any = !commands.is_empty();
        for (id, command) in commands {
            let at = self.tree.scroll_target(id);
            let Some(node) = self.tree.nodes.get(id) else {
                continue;
            };
            // Programs count from the start of the content.
            let max = node.reflect_scroll_x(node.scroll_max);
            // Only going by a distance has a direction to insist on.
            let step = match command {
                Command::By(d) => node.reflect_scroll_x(d),
                _ => Point::ZERO,
            };
            let (to, smooth, to_end) = match command {
                Command::To(p) => (node.reflect_scroll_x(p), true, false),
                Command::Jump(p) => (node.reflect_scroll_x(p), false, false),
                Command::By(_) => (Point::new(at.x + step.x, at.y + step.y), true, false),
                Command::ToStart => (Point::ZERO, true, false),
                Command::JumpToStart => (Point::ZERO, false, false),
                Command::ToEnd => (max, true, true),
                Command::JumpToEnd => (max, false, true),
                Command::ToIndex(index, align) => {
                    self.tree.scroll_to_row(id, index, align);
                    self.tree.snap_to_row(id, index);
                    continue;
                }
                Command::Reveal(element) => {
                    if let Some(element) = element.get() {
                        self.reveal(element, Some(id), true);
                    }
                    continue;
                }
            };
            self.tree.scroll_snapped(id, to, step, smooth);
            if to_end {
                self.tree.seek_end(id);
            }
        }
        any
    }
}

/// How far a container showing `view` has to scroll to show `rect`, along the
/// axes it scrolls.
fn missing(rect: Rect, view: Rect, (sx, sy): (bool, bool)) -> Point {
    let need = |start: f32, end: f32, from: f32, to: f32| {
        let by = if start < from {
            start - from
        } else if end > to {
            // A too large element shows its beginning.
            (end - to).min(start - from)
        } else {
            0.0
        };
        // Float error, as in the sum that holds a sticky element.
        if by.abs() < 0.01 { 0.0 } else { by }
    };
    Point::new(
        if sx {
            need(rect.x, rect.right(), view.x, view.right())
        } else {
            0.0
        },
        if sy {
            need(rect.y, rect.bottom(), view.y, view.bottom())
        } else {
            0.0
        },
    )
}
