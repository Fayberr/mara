//! Elements that are held inside their scrolled view, as `position: sticky`
//! does in CSS.
//!
//! Layout knows nothing of it. Painting, and [`Placing`](crate::overlay::Placing)
//! for everything that asks where an element is, move such an element by what
//! [`offset`] says, each from the same boxes: the element, the content box of
//! its parent, and the view of the nearest scroll container above.

use crate::tree::{Node, NodeId, NodeKind, Tree};
use mara_types::{Insets, Point, Rect};

/// How far from the top, right, bottom and left edges of the view an element is
/// held, in logical pixels. `None` leaves an edge alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sticky(pub [Option<f32>; 4]);

/// How far the box `rect` moves to stay `insets` inside `view` without leaving
/// `within`. All four are in the same space and unit.
pub(crate) fn offset(rect: Rect, within: Rect, view: Rect, insets: Sticky) -> Point {
    let [top, right, bottom, left] = insets.0;
    Point::new(
        along(
            (rect.x, rect.right()),
            (within.x, within.right()),
            (view.x, view.right()),
            (left, right),
        ),
        along(
            (rect.y, rect.bottom()),
            (within.y, within.bottom()),
            (view.y, view.bottom()),
            (top, bottom),
        ),
    )
}

/// One axis. The box never moves further out of `within` than layout put it.
fn along(
    (start, end): (f32, f32),
    (from, to): (f32, f32),
    (view_start, view_end): (f32, f32),
    (near, far): (Option<f32>, Option<f32>),
) -> f32 {
    if let Some(near) = near {
        let limit = view_start + near;
        if start < limit {
            return (limit - start).min((to - end).max(0.0));
        }
    }
    if let Some(far) = far {
        let mut limit = view_end - far;
        // Where the box cannot keep both edges, the near one wins.
        if let Some(near) = near {
            limit = limit.max(view_start + near + (end - start));
        }
        if end > limit {
            return (limit - end).max((from - start).min(0.0));
        }
    }
    0.0
}

/// Whether a node is a scroll container, which the elements in it stick to.
pub(crate) fn scrolls(node: &Node) -> bool {
    let overflow = node.computed.layout.overflow;
    overflow.x.is_scroll_container() || overflow.y.is_scroll_container()
}

/// The margins a box keeps from the edges of its parent. `auto` ones are free
/// space rather than a distance to keep, so they count as none.
pub(crate) fn margins(node: &Node) -> Insets {
    let given = node.computed.layout.margin;
    let used = node.layout.margin;
    let side = |given: taffy::style::LengthPercentageAuto, used: f32| {
        if given.into_raw().is_auto() {
            0.0
        } else {
            used
        }
    };
    Insets::new(
        side(given.top, used.top),
        side(given.right, used.right),
        side(given.bottom, used.bottom),
        side(given.left, used.left),
    )
}

/// The content box of a node whose border box starts at `origin`, moved by its
/// scrolling: where its children may stick. A scroll container offers all of
/// its content, not only the part in view.
pub(crate) fn content_box(node: &Node, origin: Point) -> Rect {
    let l = &node.layout;
    let frame = crate::layout::frame(l);
    let (least, most) = node.scroll_range();
    Rect::from_ltrb(
        origin.x + frame.left + l.padding.left + least.x,
        origin.y + frame.top + l.padding.top,
        origin.x + l.size.width - frame.right - l.padding.right + most.x,
        origin.y + l.size.height - frame.bottom - l.padding.bottom + most.y,
    )
}

impl Tree {
    /// The node whose box holds `id`: its parent, past any fragments.
    pub(crate) fn box_parent(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(self.box_parent_id(id)?)
    }

    pub(crate) fn box_parent_id(&self, id: NodeId) -> Option<NodeId> {
        let mut next = self.nodes.get(id)?.parent?;
        loop {
            let node = self.nodes.get(next)?;
            if !matches!(node.kind, NodeKind::Fragment { .. }) {
                return Some(next);
            }
            next = node.parent?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Rect = Rect::new(0.0, 100.0, 100.0, 200.0);

    fn moved(y: f32, height: f32, within: (f32, f32), insets: (Option<f32>, Option<f32>)) -> f32 {
        offset(
            Rect::new(0.0, y, 50.0, height),
            Rect::from_ltrb(0.0, within.0, 100.0, within.1),
            VIEW,
            Sticky([insets.0, None, insets.1, None]),
        )
        .y
    }

    #[test]
    fn a_box_is_held_at_its_inset_and_pushed_out_by_the_end_of_its_parent() {
        let top = (Some(10.0), None);
        // In view: left alone.
        assert_eq!(moved(150.0, 20.0, (150.0, 600.0), top), 0.0);
        // Scrolled past: held at 110.
        assert_eq!(moved(40.0, 20.0, (40.0, 600.0), top), 70.0);
        // The parent ends at 120: the box goes with it, out of the view.
        assert_eq!(moved(40.0, 20.0, (40.0, 120.0), top), 60.0);
        assert_eq!(moved(-40.0, 20.0, (-40.0, 40.0), top), 60.0);
    }

    #[test]
    fn the_far_edge_is_held_the_same_way() {
        let bottom = (None, Some(10.0));
        assert_eq!(moved(150.0, 20.0, (0.0, 170.0), bottom), 0.0);
        assert_eq!(moved(400.0, 20.0, (0.0, 420.0), bottom), -130.0);
        // The parent starts at 300 and holds it there.
        assert_eq!(moved(400.0, 20.0, (300.0, 420.0), bottom), -100.0);
    }

    #[test]
    fn a_box_larger_than_its_parent_or_outside_it_moves_no_further_out() {
        assert_eq!(moved(40.0, 30.0, (40.0, 60.0), (Some(0.0), None)), 0.0);
        assert_eq!(moved(400.0, 30.0, (410.0, 440.0), (None, Some(0.0))), 0.0);
    }

    #[test]
    fn the_near_edge_wins_in_a_view_too_small_for_both() {
        let both = (Some(0.0), Some(0.0));
        // 300 high in a view of 200: the top is held.
        assert_eq!(moved(40.0, 300.0, (0.0, 900.0), both), 60.0);
        assert_eq!(moved(150.0, 300.0, (0.0, 900.0), both), -50.0);
        // One that fits keeps whichever edge it would cross.
        assert_eq!(moved(400.0, 20.0, (0.0, 900.0), both), -120.0);
        assert_eq!(moved(40.0, 20.0, (0.0, 900.0), both), 60.0);
    }
}
