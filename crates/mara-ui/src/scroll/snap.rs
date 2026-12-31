//! Snapping: a scroll container that comes to rest on its items.
//!
//! Steps (a wheel notch, a key, a page) aim at an item right away. Movements
//! that follow a hand (touchpad, finger, scrollbar) are free and settle once
//! the hand lets go. After a change of layout the container stays on the item
//! it was on.

use crate::tree::{NodeId, NodeKind, Tree};
use crate::virtual_list::{RowAlign, Seek, Window};
use mara_types::Point;
use std::time::{Duration, Instant};
use taffy::style::Overflow;

/// How a scroll container snaps to its items, see
/// [`scroll_snap`](crate::Styled::scroll_snap).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    /// It always rests on an item.
    Always,
    /// It rests on an item where one is near: within a third of the view.
    Near,
}

/// Which part of an item meets the same part of the view, see
/// [`snap_to`](crate::Styled::snap_to).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnapAlign {
    #[default]
    Start,
    Center,
    End,
}

impl SnapAlign {
    fn row(self) -> RowAlign {
        match self {
            Self::Start => RowAlign::Start,
            Self::Center => RowAlign::Center,
            Self::End => RowAlign::End,
        }
    }
}

/// A touchpad that sent nothing for this long has let go.
const QUIET: Duration = Duration::from_millis(150);
/// Rows of a virtual list looked at around the place aimed for.
const AROUND: usize = 3;
/// Offsets closer than this are the same place.
const SAME: f32 = 0.5;

#[derive(Clone, Copy, Default, PartialEq)]
enum Rest {
    #[default]
    Resting,
    /// Moved since the last frame, which starts the wait.
    Moved,
    /// Settles when nothing more comes until then.
    At(Instant),
    /// The hand let go: settles in the next frame.
    Now,
}

#[derive(Clone, Copy)]
enum On {
    Node(NodeId),
    Row(Seek),
}

/// What a container with [`Snap`] remembers.
#[derive(Clone, Copy, Default)]
pub(crate) struct Snapped {
    rest: Rest,
    on: Option<On>,
    /// Has been on an item, or was scrolled.
    begun: bool,
}

/// One item: along each axis where it starts and ends in the content, with the
/// offsets that align it.
#[derive(Clone, Copy)]
struct Item {
    on: On,
    x: Side,
    y: Side,
}

#[derive(Clone, Copy, Default)]
struct Side {
    /// The offset that aligns the item.
    at: f32,
    /// An item larger than the view is read freely between these offsets.
    free: Option<(f32, f32)>,
}

impl Side {
    /// `view` is the length of the view inside its padding, which starts at
    /// `lead`. Offsets are clamped to `range`.
    fn new(
        start: f32,
        end: f32,
        align: SnapAlign,
        lead: f32,
        view: f32,
        range: (f32, f32),
    ) -> Self {
        let first = start - lead;
        let last = end - lead - view;
        let at = match align {
            SnapAlign::Start => first,
            SnapAlign::Center => (first + last) / 2.0,
            SnapAlign::End => last,
        };
        let clamp = |v: f32| v.clamp(range.0, range.1);
        Self {
            at: clamp(at),
            free: (last > first + SAME).then(|| (clamp(first), clamp(last))),
        }
    }

    /// The offset of this item nearest to `to`, on the side of `from` the
    /// movement goes to.
    fn nearest(self, from: f32, to: f32, step: f32) -> Option<f32> {
        let ahead = |v: &f32| step == 0.0 || (v - from) * step.signum() > SAME;
        let free = self.free.map(|(first, last)| to.clamp(first, last));
        [Some(self.at), free]
            .into_iter()
            .flatten()
            .filter(ahead)
            .min_by(|a, b| (a - to).abs().total_cmp(&(b - to).abs()))
    }

    /// Where the item wants a view that is at `offset`.
    fn hold(self, offset: f32) -> f32 {
        match self.free {
            Some((first, last)) => offset.clamp(first, last),
            None => self.at,
        }
    }
}

/// The view of a container: what items are aligned in.
#[derive(Clone, Copy)]
struct View {
    lead: Point,
    size: Point,
    /// The offsets it can be at.
    range: (Point, Point),
    /// Sideways, items start on the right.
    rtl: bool,
    /// The axes that scroll.
    axes: (bool, bool),
}

impl Tree {
    fn snap_of(&self, id: NodeId) -> Option<Snap> {
        self.nodes.get(id)?.computed.paint.scroll().snap
    }

    /// A container with a snap style was seen.
    pub fn note_snap(&mut self, id: NodeId) {
        self.snapping.entry(id).or_default();
    }

    /// The container moved freely and settles later.
    pub(super) fn unsettle(&mut self, id: NodeId) {
        if let Some(state) = self.snapping.get_mut(&id) {
            state.rest = Rest::Moved;
            state.on = None;
            state.begun = true;
        }
    }

    fn view_of(&self, id: NodeId) -> Option<View> {
        let node = self.nodes.get(id)?;
        let l = &node.layout;
        let overflow = node.computed.layout.overflow;
        let (max, size) = (node.scroll_max, crate::layout::content_size(l));
        Some(View {
            lead: Point::new(
                crate::layout::frame(l).left + l.padding.left,
                l.border.top + l.padding.top,
            ),
            size: Point::new(size.width, size.height),
            range: node.scroll_range(),
            rtl: node.is_rtl(),
            axes: (
                overflow.x == Overflow::Scroll && max.x > SAME,
                overflow.y == Overflow::Scroll && max.y > SAME,
            ),
        })
    }

    /// The alignment the rows of a virtual list ask for. They are made alike,
    /// so one that is mounted speaks for the others.
    fn row_snap(&self, list: NodeId) -> Option<SnapAlign> {
        // The list puts a box of its own around each.
        let boxes = self.nodes.get(list)?.layout_children.iter();
        boxes
            .filter_map(|&row| self.nodes.get(row)?.layout_children.first())
            .find_map(|&row| self.nodes.get(row)?.computed.paint.scroll().snap_to)
    }

    /// Row `index` of a virtual list as an item.
    fn row_item(&self, list: NodeId, index: usize, align: SnapAlign, view: View) -> Option<Item> {
        let node = self.nodes.get(list)?;
        let NodeKind::VirtualList(state) = &node.kind else {
            return None;
        };
        let heights = &state.heights;
        let row = heights.id(index)?;
        let window = Window::of(&node.layout);
        let offset = |align| Seek::new(row, index, align).target(heights, window, state.scale);
        let seek = Seek::new(row, index, align.row());
        let height = (heights.top(index + 1) - heights.top(index)) as f32;
        let free = match height > view.size.y + SAME {
            true => offset(RowAlign::Start).zip(offset(RowAlign::End)),
            false => None,
        };
        Some(Item {
            on: On::Row(seek),
            x: Side::default(),
            y: Side {
                at: offset(align.row())?,
                free,
            },
        })
    }

    /// The rows around the ones that `near` shows.
    fn row_items(&self, list: NodeId, near: [f32; 2], view: View, out: &mut Vec<Item>) {
        let (Some(node), Some(align)) = (self.nodes.get(list), self.row_snap(list)) else {
            return;
        };
        let NodeKind::VirtualList(state) = &node.kind else {
            return;
        };
        let count = state.heights.len();
        let lead = match align {
            SnapAlign::Start => 0.0,
            SnapAlign::Center => view.size.y / 2.0,
            SnapAlign::End => view.size.y,
        };
        if count == 0 {
            return;
        }
        let mut done = 0..0;
        for offset in near {
            let at = state.heights.index_at(f64::from((offset + lead).max(0.0)));
            let range = at.saturating_sub(AROUND)..(at + AROUND + 1).min(count);
            for index in range.clone().filter(|index| !done.contains(index)) {
                out.extend(self.row_item(list, index, align, view));
            }
            done = range;
        }
    }

    /// The marked elements inside a container, but not inside another one.
    fn node_items(&self, container: NodeId, view: View, out: &mut Vec<Item>) {
        let Some(node) = self.nodes.get(container) else {
            return;
        };
        let mut next: Vec<(NodeId, Point)> = node
            .layout_children
            .iter()
            .rev()
            .map(|&child| (child, Point::ZERO))
            .collect();
        while let Some((id, origin)) = next.pop() {
            let Some(node) = self.nodes.get(id).filter(|node| !node.exiting) else {
                continue;
            };
            let l = &node.layout;
            let at = Point::new(origin.x + l.location.x, origin.y + l.location.y);
            if let Some(align) = node.computed.paint.scroll().snap_to {
                out.push(self.item(id, at, align, view));
            }
            let overflow = node.computed.layout.overflow;
            if !(overflow.x.is_scroll_container() || overflow.y.is_scroll_container()) {
                next.extend(node.layout_children.iter().rev().map(|&child| (child, at)));
            }
        }
    }

    fn item(&self, id: NodeId, at: Point, align: SnapAlign, view: View) -> Item {
        let size = self.nodes[id].layout.size;
        let across = match align {
            SnapAlign::Start if view.rtl => SnapAlign::End,
            SnapAlign::End if view.rtl => SnapAlign::Start,
            align => align,
        };
        let (least, most) = view.range;
        Item {
            on: On::Node(id),
            x: Side::new(
                at.x,
                at.x + size.width,
                across,
                view.lead.x,
                view.size.x,
                (least.x, most.x),
            ),
            y: Side::new(
                at.y,
                at.y + size.height,
                align,
                view.lead.y,
                view.size.y,
                (least.y, most.y),
            ),
        }
    }

    /// The same item after a layout. `None` once it is gone.
    fn item_again(&self, container: NodeId, on: On, view: View) -> Option<Item> {
        match on {
            On::Row(mut seek) => {
                let NodeKind::VirtualList(state) = &self.nodes.get(container)?.kind else {
                    return None;
                };
                let index = seek.find(&state.heights)?;
                self.row_item(container, index, self.row_snap(container)?, view)
            }
            On::Node(id) => {
                let align = self.nodes.get(id)?.computed.paint.scroll().snap_to?;
                let mut at = Point::ZERO;
                let mut next = Some(id);
                while let Some(id) = next.filter(|&id| id != container) {
                    let node = self.nodes.get(id).filter(|node| !node.exiting)?;
                    if !matches!(node.kind, NodeKind::Fragment { .. }) {
                        at.x += node.layout.location.x;
                        at.y += node.layout.location.y;
                    }
                    next = node.parent;
                }
                next.map(|_| self.item(id, at, align, view))
            }
        }
    }

    /// The item to rest on for a movement from `from` toward `to`. With `step`,
    /// one that lies beyond `from` that way.
    fn snap_place(&self, id: NodeId, from: Point, to: Point, step: Point) -> Option<(On, Point)> {
        let snap = self.snap_of(id)?;
        let view = self.view_of(id)?;
        let mut items = Vec::new();
        match self.nodes.get(id)?.kind {
            NodeKind::VirtualList(_) => self.row_items(id, [from.y, to.y], view, &mut items),
            _ => self.node_items(id, view, &mut items),
        }
        let axis = |on: bool, side: Side, from: f32, to: f32, step: f32, length: f32| {
            if !on {
                return Some(to);
            }
            let place = side.nearest(from, to, step)?;
            (snap == Snap::Always || (place - to).abs() <= length / 3.0).then_some(place)
        };
        let place = |item: Item| {
            let x = axis(view.axes.0, item.x, from.x, to.x, step.x, view.size.x)?;
            let y = axis(view.axes.1, item.y, from.y, to.y, step.y, view.size.y)?;
            Some((item.on, Point::new(x, y)))
        };
        let far = |p: Point| (p.x - to.x).powi(2) + (p.y - to.y).powi(2);
        items
            .into_iter()
            .filter_map(place)
            .min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
    }

    /// Scrolls to the item nearest to `offset`, or there if none is near.
    /// `step` is the direction of a step, which always gets on. Returns whether
    /// the container will move.
    pub fn scroll_snapped(&mut self, id: NodeId, offset: Point, step: Point, smooth: bool) -> bool {
        let Some(snap) = self.snap_of(id) else {
            return self.scroll_to(id, offset, smooth);
        };
        let from = self.scroll_target(id);
        let to = self.nodes[id].clamp_scroll(offset);
        match self.snap_place(id, from, to, step) {
            Some((on, place)) => self.scroll_onto(id, on, place, smooth, None),
            // Nothing lies that way.
            None if snap == Snap::Always && self.has_items(id) => false,
            None => {
                let moved = self.scroll_to(id, to, smooth);
                self.rest(id, None);
                moved
            }
        }
    }

    fn has_items(&self, id: NodeId) -> bool {
        let at = self.scroll_target(id);
        self.snap_place(id, at, at, Point::ZERO).is_some()
    }

    fn scroll_onto(
        &mut self,
        id: NodeId,
        on: On,
        place: Point,
        smooth: bool,
        speed: Option<Point>,
    ) -> bool {
        let moved = self.move_to(id, place, smooth, speed);
        self.rest(id, Some(on));
        moved
    }

    fn rest(&mut self, id: NodeId, on: Option<On>) {
        if let Some(state) = self.snapping.get_mut(&id) {
            *state = Snapped {
                rest: Rest::Resting,
                on,
                begun: true,
            };
        }
    }

    /// Shows an element that keys or the program went to: on an item where that
    /// shows it, else just where it shows. `seen` are the offsets that do.
    pub(super) fn reveal_snapped(&mut self, id: NodeId, to: Point, seen: [Point; 2], smooth: bool) {
        let place = self
            .snap_place(id, to, to, Point::ZERO)
            .filter(|(_, place)| {
                let within = |v: f32, a: f32, b: f32| v >= a.min(b) - SAME && v <= a.max(b) + SAME;
                within(place.x, seen[0].x, seen[1].x) && within(place.y, seen[0].y, seen[1].y)
            });
        match place {
            Some((on, place)) => {
                self.scroll_onto(id, on, place, smooth, None);
            }
            None => {
                self.scroll_to(id, to, smooth);
                self.rest(id, None);
            }
        }
    }

    /// Where a flick that would travel `travel` from here should end, for a
    /// container that snaps.
    pub(crate) fn flick_place(&self, id: NodeId, travel: Point) -> Option<Point> {
        let (from, node) = (self.scroll_target(id), self.nodes.get(id)?);
        let to = node.clamp_scroll(Point::new(from.x + travel.x, from.y + travel.y));
        self.snap_place(id, from, to, travel)
            .map(|(_, place)| place)
    }

    /// Glides to an item nearest to `place`, on from the speed of a finger.
    pub(crate) fn glide_onto(&mut self, id: NodeId, place: Point, speed: Point) {
        if let Some((on, place)) = self.snap_place(id, place, place, Point::ZERO) {
            self.scroll_onto(id, on, place, true, Some(speed));
        }
    }

    /// A row the program went to is where the list rests: aligned as its items
    /// are if it always snaps, else where it was asked for.
    pub(super) fn snap_to_row(&mut self, id: NodeId, index: usize) {
        self.rest(id, None);
        if self.snap_of(id) != Some(Snap::Always) {
            return;
        }
        let align = self.row_snap(id);
        if let Some(align) = align {
            self.scroll_to_row(id, index, align.row());
        }
    }

    /// The hand let go: what it left between items settles in the next frame.
    pub(crate) fn let_go(&mut self) {
        self.release_pulls(Point::ZERO);
        for state in self.snapping.values_mut() {
            if state.rest != Rest::Resting {
                state.rest = Rest::Now;
            }
        }
    }

    /// Settles containers that came to rest. While `held`, something still
    /// moves them.
    pub(crate) fn tick_snap(&mut self, now: Instant, held: bool) {
        if self.snapping.is_empty() {
            return;
        }
        let mut due = Vec::new();
        for (&id, state) in &mut self.snapping {
            match state.rest {
                Rest::Moved => state.rest = Rest::At(now + QUIET),
                Rest::At(at) if now >= at && !held => due.push(id),
                Rest::Now if !held => due.push(id),
                _ => {}
            }
        }
        for id in due {
            let at = self.scroll_target(id);
            match self.snap_place(id, at, at, Point::ZERO) {
                Some((on, place)) => {
                    self.scroll_onto(id, on, place, true, None);
                }
                None => self.rest(id, None),
            }
        }
    }

    /// When a container has to settle.
    pub(crate) fn snap_motion(&self, now: Instant, held: bool) -> crate::anim::Motion {
        use crate::anim::Motion;
        let wait = |state: &Snapped| match state.rest {
            Rest::Resting => Motion::Still,
            Rest::Moved => Motion::Moving,
            Rest::At(_) | Rest::Now if held => Motion::Still,
            Rest::At(at) => Motion::at(at, now),
            Rest::Now => Motion::Moving,
        };
        self.snapping
            .values()
            .fold(Motion::Still, |m, s| m.and(wait(s)))
    }

    /// Keeps containers on their items after a layout, without a glide.
    pub(crate) fn hold_snapped(&mut self) {
        if self.snapping.is_empty() {
            return;
        }
        let ids: Vec<NodeId> = self.snapping.keys().copied().collect();
        for id in ids {
            let (Some(snap), Some(view)) = (self.snap_of(id), self.view_of(id)) else {
                self.snapping.remove(&id);
                continue;
            };
            let state = self.snapping[&id];
            if state.rest != Rest::Resting {
                continue;
            }
            let at = self.scroll_target(id);
            let Some(on) = state.on else {
                // It starts on an item.
                if snap == Snap::Always
                    && !state.begun
                    && let Some((on, place)) = self.snap_place(id, at, at, Point::ZERO)
                {
                    self.put(id, place);
                    self.rest(id, Some(on));
                }
                continue;
            };
            let Some(item) = self.item_again(id, on, view) else {
                // The item is gone: on to the one nearest to its place.
                if let Some(state) = self.snapping.get_mut(&id) {
                    (state.rest, state.on) = (Rest::Now, None);
                }
                continue;
            };
            let place = Point::new(
                if view.axes.0 { item.x.hold(at.x) } else { at.x },
                if view.axes.1 { item.y.hold(at.y) } else { at.y },
            );
            if place == at {
                continue;
            }
            let gliding = self.nodes[id]
                .scroller
                .as_ref()
                .is_some_and(|s| s.target().is_some());
            if gliding {
                self.scroll_onto(id, item.on, place, true, None);
            } else {
                self.put(id, place);
            }
        }
    }

    /// Moves the content without it being a scroll: no bar appears.
    fn put(&mut self, id: NodeId, place: Point) {
        if let Some(node) = self.nodes.get_mut(id)
            && node.scroll != place
        {
            node.scroll = place;
            self.paint_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(start: f32, end: f32, align: SnapAlign) -> Side {
        Side::new(start, end, align, 10.0, 100.0, (0.0, 1000.0))
    }

    #[test]
    fn an_item_is_aligned_inside_the_padding() {
        assert_eq!(side(210.0, 260.0, SnapAlign::Start).at, 200.0);
        assert_eq!(side(210.0, 260.0, SnapAlign::Center).at, 175.0);
        assert_eq!(side(210.0, 260.0, SnapAlign::End).at, 150.0);
        assert_eq!(
            side(10.0, 60.0, SnapAlign::End).at,
            0.0,
            "not before the start"
        );
    }

    #[test]
    fn a_step_gets_beyond_where_it_started() {
        let item = side(210.0, 260.0, SnapAlign::Start);
        assert_eq!(item.nearest(200.0, 210.0, 10.0), None);
        assert_eq!(item.nearest(200.0, 210.0, 0.0), Some(200.0));
        assert_eq!(item.nearest(150.0, 160.0, 10.0), Some(200.0));
        assert_eq!(item.nearest(150.0, 140.0, -10.0), None);
    }

    #[test]
    fn an_item_larger_than_the_view_is_read_to_its_end() {
        let item = side(210.0, 510.0, SnapAlign::Start);
        assert_eq!(item.nearest(200.0, 260.0, 60.0), Some(260.0));
        assert_eq!(item.nearest(360.0, 460.0, 100.0), Some(400.0));
        assert_eq!(item.nearest(400.0, 460.0, 60.0), None);
        assert_eq!(item.hold(900.0), 400.0);
    }
}
