//! What a finger reaches: controls a little beyond their edges, and what may
//! scroll under it.

use super::TARGET;
use crate::events::EventKind;
use crate::style::TouchAction;
use crate::tree::NodeId;
use crate::ui::Ui;
use mara_types::Point;
use taffy::style::Overflow;

impl Ui {
    /// Whether `node` or anything around it handles `kind`.
    pub(crate) fn listens(&self, node: NodeId, kind: EventKind) -> bool {
        self.tree.path_to(node).iter().any(|&n| {
            self.tree
                .nodes
                .get(n)
                .is_some_and(|n| n.handlers.iter().any(|h| h.kind == kind))
        })
    }

    pub(super) fn can_scroll(&self, id: NodeId) -> bool {
        self.tree.nodes.get(id).is_some_and(|n| {
            let o = n.computed.layout.overflow;
            (o.x == Overflow::Scroll && n.scroll_max.x > 0.0)
                || (o.y == Overflow::Scroll && n.scroll_max.y > 0.0)
        })
    }

    /// The innermost thing around `from` that a drag along x or y would move.
    pub(super) fn pan_target(&self, from: NodeId, horizontal: bool) -> Option<NodeId> {
        self.tree.path_to(from).iter().rev().copied().find(|&id| {
            self.tree.nodes.get(id).is_some_and(|n| {
                let o = n.computed.layout.overflow;
                // One that keeps scrolling to itself takes the drag either way.
                let held = n.computed.paint.scroll().contain;
                let room = if horizontal {
                    o.x == Overflow::Scroll && (held || n.scroll_max.x > 0.0)
                } else {
                    o.y == Overflow::Scroll && (held || n.scroll_max.y > 0.0)
                };
                room || n.handlers.iter().any(|h| h.kind == EventKind::Wheel)
            })
        })
    }

    /// Everything around `node` allows scrolling that way.
    pub(super) fn path_lets_scroll(&self, node: NodeId, horizontal: bool) -> bool {
        self.tree.path_to(node).iter().all(|&n| {
            self.tree
                .nodes
                .get(n)
                .and_then(|n| n.computed.touch_action)
                .is_none_or(|a: TouchAction| a.allows(horizontal))
        })
    }

    /// An element that captured the finger keeps it unless it says which
    /// direction scrolls.
    pub(super) fn captured_lets_scroll(&self, node: NodeId, horizontal: bool) -> bool {
        self.tree
            .nodes
            .get(node)
            .and_then(|n| n.computed.touch_action)
            .is_some_and(|a| a.allows(horizontal))
    }

    /// The control a finger means at `at`: what is right there, or else the
    /// nearest small one within reach of it. Drawing does not change.
    pub(crate) fn touch_hit(&self, at: Point) -> Option<NodeId> {
        let exact = self.display.hit(at);
        let direct = exact.is_some_and(|n| {
            self.pressable(n, false)
                || self
                    .tree
                    .path_to(n)
                    .iter()
                    .any(|&n| self.pressable(n, true))
        });
        if direct {
            return exact;
        }
        let layer = exact.and_then(|n| self.overlay_of(n));
        let mut best: Option<(f32, NodeId)> = None;
        for item in self.display.items.iter().rev() {
            let id = item.node;
            let rect = item.shape.rect;
            if item.part.is_some()
                || (rect.width >= TARGET && rect.height >= TARGET)
                || !self.pressable(id, false)
                || self.overlay_of(id) != layer
            {
                continue;
            }
            let Some(local) = item.inverse.transform_point(at) else {
                continue;
            };
            let (dx, dy) = (
                (rect.x - local.x).max(local.x - rect.right()).max(0.0),
                (rect.y - local.y).max(local.y - rect.bottom()).max(0.0),
            );
            let reach = |size: f32| ((TARGET - size) / 2.0).max(0.0);
            if dx > reach(rect.width) || dy > reach(rect.height) {
                continue;
            }
            let distance = dx.hypot(dy);
            if best.is_some_and(|(d, _)| d <= distance) || !self.in_clips(item.clip, at) {
                continue;
            }
            // Not one that something else covers.
            let shown = item
                .inverse
                .inverse()
                .and_then(|out| out.transform_point(rect.center()))
                .and_then(|centre| self.display.hit(centre))
                .is_some_and(|hit| self.tree.path_to(hit).contains(&id));
            if shown {
                best = Some((distance, id));
            }
        }
        best.map(|(_, id)| id).or(exact)
    }

    fn in_clips(&self, mut clip: Option<u32>, at: Point) -> bool {
        while let Some(c) = clip.and_then(|i| self.display.clips.get(i as usize)) {
            if !c.inverse.transform_point(at).is_some_and(|p| c.contains(p)) {
                return false;
            }
            clip = c.parent;
        }
        true
    }

    /// A control: clickable, a link, focusable, or with `strong` false also
    /// anything that takes pointer downs.
    fn pressable(&self, id: NodeId, strong: bool) -> bool {
        let Some(node) = self.tree.nodes.get(id) else {
            return false;
        };
        let handled = node.handlers.iter().any(|h| {
            matches!(
                h.kind,
                EventKind::Click | EventKind::DoubleClick | EventKind::Link
            ) || !strong && matches!(h.kind, EventKind::PointerDown | EventKind::LongPress)
        });
        (handled || self.focusable(id)) && self.tree.is_usable(id)
    }
}
