//! Making a selection with the pointer: press, drag, Shift+click, word and line
//! clicks, and scrolling while dragging past an edge.

use super::spot::Caret;
use super::{Selection, Unit};
use crate::anim::Motion;
use crate::tree::{NodeId, NodeKind};
use crate::ui::Ui;
use mara_types::{Point, PointerEvent, PointerId};
use std::time::Instant;

/// Movement that turns a press into a drag.
const SLOP: f32 = 4.0;
/// This close to an edge of a scroll container, dragging scrolls it.
const EDGE: f32 = 24.0;
/// Scroll speed in pixels per second for each pixel past the edge zone's start.
const SPEED: f32 = 15.0;
const MAX_SPEED: f32 = 2000.0;

pub(crate) struct Drag {
    pointer: PointerId,
    origin: Point,
    at: Point,
    moved: bool,
    /// Takes over once the pointer moves: a press on something clickable must
    /// not drop the selection by itself.
    pending: Option<Selection>,
    /// The node pressed on and everything above it, outermost first: the
    /// scroll containers among them follow the drag. Kept because the pressed
    /// row of a virtual list is unmounted once it has scrolled away.
    path: Vec<NodeId>,
    /// Set while scrolling at an edge.
    scrolled: Option<Instant>,
    /// Scrolling reached the end; wait for the pointer to move.
    stuck: bool,
}

impl Drag {
    pub(super) fn moved(&self) -> bool {
        self.moved
    }
}

/// A position found under the pointer, and whether it leans on the character
/// before it.
struct Found {
    node: NodeId,
    offset: usize,
    upstream: bool,
}

impl Ui {
    /// A primary press no handler claimed, or a tap or long press of a finger.
    pub(crate) fn select_press(&mut self, pointer: &PointerEvent, target: NodeId, count: u32) {
        let Some(region) = self.tree.selection_region(target) else {
            // Menus and buttons act on the selection; other places drop it.
            if self.overlay_of(target).is_none() && !self.clickable(target) {
                self.clear_selection();
            }
            return;
        };
        let spot = self.tree.spot_of(region);
        let Some(found) = self.position_at(region, pointer.position) else {
            return;
        };
        let unit = match count {
            0 | 1 => Unit::Char,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let around = self.unit_around(&found, unit);
        let extend = pointer.modifiers.shift;
        let selection = match &self.selection.current {
            Some(old) if extend && old.region == spot => {
                let mut selection = old.clone();
                selection.range = self.span(&old.base, &around);
                selection
            }
            _ => Selection {
                region: spot,
                unit,
                base: around.clone(),
                range: around,
            },
        };
        let mut pending = None;
        if unit == Unit::Char && !extend && self.clickable(target) {
            pending = Some(selection);
        } else {
            self.selection.current = Some(selection);
            self.refresh_selection();
        }
        self.selection.drag = Some(Drag {
            pointer: pointer.id,
            origin: pointer.position,
            at: pointer.position,
            moved: false,
            pending,
            path: self.tree.path_to(target),
            scrolled: None,
            stuck: false,
        });
    }

    /// The pointer moved. Returns whether it is selecting.
    pub(crate) fn select_move(&mut self, pointer: PointerId, at: Point) -> bool {
        let Some(drag) = &mut self.selection.drag else {
            return false;
        };
        if drag.pointer != pointer {
            return false;
        }
        drag.at = at;
        drag.stuck = false;
        if !drag.moved {
            if (at.x - drag.origin.x).abs() <= SLOP && (at.y - drag.origin.y).abs() <= SLOP {
                return false;
            }
            drag.moved = true;
            if let Some(selection) = drag.pending.take() {
                self.selection.current = Some(selection);
            }
            // A drag is not a click.
            self.input.press = None;
            self.release_active();
        }
        self.extend_selection();
        true
    }

    pub(crate) fn select_release(&mut self, pointer: Option<PointerId>) {
        if self
            .selection
            .drag
            .as_ref()
            .is_some_and(|d| pointer.is_none_or(|p| p == d.pointer))
        {
            self.selection.drag = None;
        }
    }

    /// Moves the free end of the selection to the pointer. Returns whether it
    /// changed.
    pub(crate) fn extend_selection(&mut self) -> bool {
        let Some(at) = self.selection.drag.as_ref().map(|d| d.at) else {
            return false;
        };
        let Some(selection) = &self.selection.current else {
            return false;
        };
        let (unit, base) = (selection.unit, selection.base.clone());
        let Some(region) = self.tree.resolve(&selection.region) else {
            return false;
        };
        let Some(found) = self.position_at(region, at) else {
            return false;
        };
        let around = self.unit_around(&found, unit);
        let range = self.span(&base, &around);
        match &mut self.selection.current {
            Some(selection) if selection.range != range => {
                selection.range = range;
                self.refresh_selection();
                true
            }
            _ => false,
        }
    }

    /// From the start of whichever comes first to the end of the other.
    fn span(&self, base: &[Caret; 2], head: &[Caret; 2]) -> [Caret; 2] {
        if self.tree.caret_key(&head[0]) < self.tree.caret_key(&base[0]) {
            [head[0].clone(), base[1].clone()]
        } else {
            [base[0].clone(), head[1].clone()]
        }
    }

    fn unit_around(&self, found: &Found, unit: Unit) -> [Caret; 2] {
        let spot = self.tree.spot_of(found.node);
        let range = self.tree.nodes.get(found.node).and_then(|node| {
            let NodeKind::Text(text) = &node.kind else {
                return None;
            };
            if node.computed.meta.copy_text.is_some() {
                return None;
            }
            let text = &text.content.text;
            let mut index = found.offset.min(text.len());
            // The right half of a letter is still that letter.
            if found.upstream && index > 0 {
                index = text.floor_char_boundary(index - 1);
            }
            let index = text.floor_char_boundary(index);
            match unit {
                Unit::Char => None,
                Unit::Word => Some(mara_text::word_at(text, index)),
                Unit::Line => {
                    let start = text[..index].rfind('\n').map_or(0, |i| i + 1);
                    let end = text[index..].find('\n').map_or(text.len(), |i| index + i);
                    Some(start..end)
                }
            }
        });
        let offsets = match range {
            Some(range) => [range.start, range.end],
            // Something copied as a whole is one word and one line.
            None if unit != Unit::Char => [0, 1],
            None => [found.offset, found.offset],
        };
        offsets.map(|offset| Caret {
            spot: spot.clone(),
            offset,
        })
    }

    /// The position in `region` closest to `point`: first by line, then along it.
    fn position_at(&self, region: NodeId, point: Point) -> Option<Found> {
        let mut best: Option<((f32, f32), NodeId, Point)> = None;
        for item in &self.display.items {
            if item.part.is_some() || !self.selectable_piece(item.node, region) {
                continue;
            }
            let Some(local) = item.inverse.transform_point(point) else {
                continue;
            };
            let rect = item.shape.rect;
            let away = (
                (rect.y - local.y).max(local.y - rect.bottom()).max(0.0),
                (rect.x - local.x).max(local.x - rect.right()).max(0.0),
            );
            // Later items are on top, so ties go to them.
            if best.is_none_or(|(d, ..)| away <= d) {
                let inside = Point::new(local.x - rect.x, local.y - rect.y);
                best = Some((away, item.node, inside));
            }
        }
        let (_, id, inside) = best?;
        let node = self.tree.nodes.get(id)?;
        let text = match &node.kind {
            NodeKind::Text(text) if node.computed.meta.copy_text.is_none() => text,
            _ => {
                let size = node.layout.size;
                let after =
                    inside.y > size.height || (inside.y >= 0.0 && inside.x > size.width * 0.5);
                return Some(Found {
                    node: id,
                    offset: usize::from(after),
                    upstream: false,
                });
            }
        };
        let layout = text.shown()?;
        let l = node.layout;
        let at = Point::new(
            inside.x - l.border.left - l.padding.left,
            inside.y - l.border.top - l.padding.top,
        );
        let (offset, upstream) = if at.y < 0.0 {
            (0, false)
        } else if at.y >= layout.size().height {
            (text.content.text.len(), true)
        } else {
            let position = layout.hit_test(at);
            let upstream = position.affinity == mara_text::Affinity::Upstream;
            (position.index, upstream)
        };
        Some(Found {
            node: id,
            offset,
            upstream,
        })
    }

    /// Whether `id` is something a drag in `region` can end on: selectable text
    /// or an element with copy text, not inside another such element.
    fn selectable_piece(&self, id: NodeId, region: NodeId) -> bool {
        let Some(node) = self.tree.nodes.get(id) else {
            return false;
        };
        let whole = node.computed.meta.copy_text.is_some();
        if !node.inherited.selectable || !(whole || matches!(node.kind, NodeKind::Text(_))) {
            return false;
        }
        let mut next = Some(id);
        while let Some((at, node)) = next.and_then(|i| self.tree.nodes.get(i).map(|n| (i, n))) {
            if at != id && node.computed.meta.copy_text.is_some() && node.inherited.selectable {
                return false;
            }
            if at == region {
                return true;
            }
            next = node.parent;
        }
        false
    }

    /// The nearest scroll container around the pressed node that the pointer is
    /// past the edge of, and how far.
    fn past_edge(&self) -> Option<(NodeId, Point)> {
        let drag = self.selection.drag.as_ref().filter(|d| d.moved)?;
        for &id in drag.path.iter().rev() {
            let Some(node) = self.tree.nodes.get(id) else {
                continue;
            };
            let max = node.scroll_max;
            if max.x <= 0.0 && max.y <= 0.0 {
                continue;
            }
            let item = self
                .display
                .items
                .iter()
                .find(|i| i.node == id && i.part.is_none())?;
            let local = item.inverse.transform_point(drag.at)?;
            let rect = item.shape.rect;
            let past = |at: f32, start: f32, end: f32| {
                (at - (start + EDGE)).min(0.0) + (at - (end - EDGE)).max(0.0)
            };
            let x = if max.x > 0.0 {
                past(local.x, rect.x, rect.right())
            } else {
                0.0
            };
            let y = if max.y > 0.0 {
                past(local.y, rect.y, rect.bottom())
            } else {
                0.0
            };
            return (x != 0.0 || y != 0.0).then_some((id, Point::new(x, y)));
        }
        None
    }

    /// Scrolls while the pointer is held past an edge.
    pub(crate) fn select_autoscroll(&mut self, now: Instant) {
        let Some((container, past)) = self.past_edge() else {
            if let Some(drag) = &mut self.selection.drag {
                drag.scrolled = None;
            }
            return;
        };
        let Some(drag) = &self.selection.drag else {
            return;
        };
        let elapsed = drag.scrolled.map_or(1.0 / 60.0, |at| {
            now.saturating_duration_since(at).as_secs_f32().min(0.1)
        });
        let step = |past: f32| (past * SPEED).clamp(-MAX_SPEED, MAX_SPEED) * elapsed;
        let delta = Point::new(step(past.x), step(past.y));
        let moved = self.chain_scroll(container, delta, false);
        if let Some(drag) = &mut self.selection.drag {
            drag.scrolled = Some(now);
            drag.stuck = !moved;
        }
    }

    pub(crate) fn selection_motion(&self) -> Motion {
        match self.past_edge() {
            Some(_) if self.selection.drag.as_ref().is_some_and(|d| !d.stuck) => Motion::Moving,
            _ => Motion::Still,
        }
    }
}
