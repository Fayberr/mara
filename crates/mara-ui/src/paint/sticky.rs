//! Painting sticky elements: the same boxes as everything else, moved by more
//! or fewer whole device pixels than the content around them.

use super::geom::{snap_rect, snap_widths};
use super::{Place, Walker};
use crate::sticky::{Sticky, content_box, margins, offset};
use crate::tree::{NodeId, NodeKind};
use mara_types::{Insets, Point, Rect};

/// The view of a scroll container whose border box is `outer` before scrolling,
/// which `shift` device pixels of scrolling have moved: inside the border, as
/// painting snaps it.
pub(super) fn view(outer: Rect, border: Insets, shift: Point, scale: f32) -> Rect {
    snap_rect(outer, scale)
        .translate(Point::new(-shift.x, -shift.y))
        .inset(snap_widths(border, scale))
}

/// A sticky element put aside, with where it goes.
pub(super) struct Held {
    id: NodeId,
    place: Place,
    view: Rect,
}

/// What sticking does to one element.
pub(super) struct Stuck {
    /// Replaces the shift of its place.
    pub shift: Point,
    pub travel: Travel,
}

/// How much further than it is now, in logical pixels, an element can be moved
/// by scrolling. What it reaches is remembered for every position, so that the
/// ancestors can be culled without knowing where it is.
#[derive(Clone, Copy)]
pub(super) struct Travel {
    least: Point,
    most: Point,
}

impl Travel {
    pub fn widen(self, area: Rect) -> Rect {
        Rect::from_ltrb(
            area.x + self.least.x,
            area.y + self.least.y,
            area.right() + self.most.x,
            area.bottom() + self.most.y,
        )
    }
}

impl Walker<'_> {
    /// Where `id` is held, if it is sticky and has something to stick to. All of
    /// it is worked out in device pixels on the grid painting uses, so a held
    /// edge keeps its pixel while the content scrolls and meets the edge of the
    /// view and of its parent without a gap.
    pub(super) fn stick(&self, id: NodeId, place: &Place) -> Option<Stuck> {
        let view = self.view?;
        let node = self.tree.nodes.get(id)?;
        let Sticky(insets) = node.computed.paint.sticky()?;
        let parent = self.tree.box_parent(id)?;
        // A row of a virtual list is as far as it goes: it is not there once
        // the list has scrolled far from it.
        if matches!(parent.kind, NodeKind::VirtualList(_)) {
            return None;
        }
        let s = self.scale;
        let layout = node.layout;
        let rect = self.snap(
            Rect::new(
                place.origin.x + layout.location.x,
                place.origin.y + layout.location.y,
                layout.size.width,
                layout.size.height,
            ),
            place.shift,
        );
        let within = self.snap(
            content_box(parent, place.origin).inset(margins(node)),
            place.shift,
        );
        // Rounded down, so that elements stacked by their heights cannot part.
        let insets = Sticky(insets.map(|inset| inset.map(|v| (v * s + 1.0 / 64.0).floor())));
        let by = offset(rect, within, view, insets);
        let least = Point::new(
            (within.x - rect.x).min(0.0) - by.x,
            (within.y - rect.y).min(0.0) - by.y,
        );
        let most = Point::new(
            (within.right() - rect.right()).max(0.0) - by.x,
            (within.bottom() - rect.bottom()).max(0.0) - by.y,
        );
        Some(Stuck {
            shift: Point::new(place.shift.x - by.x, place.shift.y - by.y),
            travel: Travel {
                least: Point::new(least.x / s, least.y / s),
                most: Point::new(most.x / s, most.y / s),
            },
        })
    }

    /// Puts a sticky element aside, to be painted after what scrolls beneath it.
    /// Returns what it may reach, if that is known without painting it.
    pub(super) fn hold(&mut self, id: NodeId, place: &Place) -> Option<Option<Rect>> {
        let stuck = self.stick(id, place)?;
        let view = self.view?;
        self.held.push(Held {
            id,
            place: *place,
            view,
        });
        let node = self.tree.nodes.get(id)?;
        let s = self.scale;
        let at = Point::new(
            place.origin.x + node.layout.location.x - stuck.shift.x / s,
            place.origin.y + node.layout.location.y - stuck.shift.y / s,
        );
        Some(
            node.reach
                .map(|area| stuck.travel.widen(area.translate(at))),
        )
    }

    /// Paints the elements put aside since there were `mark` of them.
    pub(super) fn paint_held(&mut self, mark: usize) {
        if self.held.len() <= mark {
            return;
        }
        let view = self.view;
        for held in self.held.split_off(mark) {
            self.view = Some(held.view);
            self.node_stuck(held.id, held.place);
        }
        self.view = view;
    }

    /// Paints a node that was set aside, held where it sticks if it does. It is
    /// a stacking context, so nothing in it is raised past it.
    pub(super) fn node_stuck(&mut self, id: NodeId, mut place: Place) {
        if let Some(stuck) = self.stick(id, &place) {
            place.shift = stuck.shift;
        }
        self.node(id, &place, &mut Vec::new(), &mut Vec::new(), false);
    }
}
