//! Where an anchored overlay goes: beside its anchor, flipped or shifted so
//! that it stays inside the window.

use mara_types::{Point, Rect, Size};

/// The side of the anchor an overlay opens on, and how it lines up with it.
/// `Start` is the edge where reading starts for top and bottom (the left one unless the
/// overlay opens from something [right to left](crate::Styled::direction)), and the top edge
/// for the others. `Left` and `Right` are always those sides, `Before` and `After` the ones
/// where reading starts and ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    Top,
    TopStart,
    TopEnd,
    #[default]
    Bottom,
    BottomStart,
    BottomEnd,
    Left,
    LeftStart,
    LeftEnd,
    Right,
    RightStart,
    RightEnd,
    Before,
    BeforeStart,
    BeforeEnd,
    After,
    AfterStart,
    AfterEnd,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy)]
enum Line {
    Start,
    Center,
    End,
}

impl Placement {
    /// The same with sides and edges that do not depend on the direction any more.
    pub(crate) fn resolve(self, rtl: bool) -> Self {
        match (self, rtl) {
            (Self::Before, false) | (Self::After, true) => Self::Left,
            (Self::BeforeStart, false) | (Self::AfterStart, true) => Self::LeftStart,
            (Self::BeforeEnd, false) | (Self::AfterEnd, true) => Self::LeftEnd,
            (Self::After, false) | (Self::Before, true) => Self::Right,
            (Self::AfterStart, false) | (Self::BeforeStart, true) => Self::RightStart,
            (Self::AfterEnd, false) | (Self::BeforeEnd, true) => Self::RightEnd,
            (Self::TopStart, true) => Self::TopEnd,
            (Self::TopEnd, true) => Self::TopStart,
            (Self::BottomStart, true) => Self::BottomEnd,
            (Self::BottomEnd, true) => Self::BottomStart,
            (fixed, _) => fixed,
        }
    }

    fn parts(self) -> (Side, Line) {
        use Line::{Center, End, Start};
        match self {
            Self::Top => (Side::Top, Center),
            Self::TopStart => (Side::Top, Start),
            Self::TopEnd => (Side::Top, End),
            Self::Bottom => (Side::Bottom, Center),
            Self::BottomStart => (Side::Bottom, Start),
            Self::BottomEnd => (Side::Bottom, End),
            Self::Left | Self::Before => (Side::Left, Center),
            Self::LeftStart | Self::BeforeStart => (Side::Left, Start),
            Self::LeftEnd | Self::BeforeEnd => (Side::Left, End),
            Self::Right | Self::After => (Side::Right, Center),
            Self::RightStart | Self::AfterStart => (Side::Right, Start),
            Self::RightEnd | Self::AfterEnd => (Side::Right, End),
        }
    }
}

/// Less room than this on a side is not worth using.
const MIN_ROOM: f32 = 48.0;

/// The result of [`place`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub position: Point,
    /// The largest the overlay may be on this side without leaving the window.
    pub max: Size,
    /// Whether it is shown whole and beside its anchor, not squeezed or over it.
    pub fits: bool,
}

/// [`place`] within `bounds` instead of a window that starts at the origin.
pub(crate) fn place_in(
    anchor: Rect,
    size: Size,
    bounds: Rect,
    placement: Placement,
    gap: f32,
    margin: f32,
) -> Placed {
    let anchor = anchor.translate(Point::new(-bounds.x, -bounds.y));
    let mut placed = place(anchor, size, bounds.size(), placement, gap, margin);
    placed.position = Point::new(placed.position.x + bounds.x, placed.position.y + bounds.y);
    placed
}

/// Places a box of `size` beside `anchor` in a window.
///
/// It flips to the opposite side when it does not fit where asked and the other
/// side has more room, then slides along the anchor to stay `margin` away from
/// the window edges.
pub(crate) fn place(
    anchor: Rect,
    size: Size,
    window: Size,
    placement: Placement,
    gap: f32,
    margin: f32,
) -> Placed {
    let (mut side, line) = placement.parts();
    let space = |side| match side {
        Side::Top => anchor.y - gap - margin,
        Side::Bottom => window.height - anchor.bottom() - gap - margin,
        Side::Left => anchor.x - gap - margin,
        Side::Right => window.width - anchor.right() - gap - margin,
    };
    let opposite = match side {
        Side::Top => Side::Bottom,
        Side::Bottom => Side::Top,
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    };
    let vertical = matches!(side, Side::Top | Side::Bottom);
    let main = if vertical { size.height } else { size.width };
    if main > space(side) && space(opposite) > space(side) {
        side = opposite;
    }
    let room = space(side).max(0.0);
    let main = if vertical { size.height } else { size.width };
    // With no usable room on either side it covers its anchor instead of
    // being squeezed away or leaving the window.
    let cramped = room < main.min(MIN_ROOM);
    let across = Size::new(
        (window.width - 2.0 * margin).max(0.0),
        (window.height - 2.0 * margin).max(0.0),
    );
    let max = match (cramped, vertical) {
        (true, _) => across,
        (false, true) => Size::new(across.width, room),
        (false, false) => Size::new(room, across.height),
    };
    let fits = !cramped && size.width <= max.width + 0.5 && size.height <= max.height + 0.5;
    let size = Size::new(size.width.min(max.width), size.height.min(max.height));

    let along = |start: f32, length: f32, own: f32| match line {
        Line::Start => start,
        Line::Center => start + (length - own) * 0.5,
        Line::End => start + length - own,
    };
    // Keeps the far edge inside first, so the near edge wins when both cannot.
    let shift = |at: f32, own: f32, limit: f32| at.min(limit - margin - own).max(margin);
    let position = match side {
        Side::Top | Side::Bottom => {
            let y = if side == Side::Top {
                anchor.y - gap - size.height
            } else {
                anchor.bottom() + gap
            };
            let x = along(anchor.x, anchor.width, size.width);
            let y = if cramped {
                shift(y, size.height, window.height)
            } else {
                y
            };
            Point::new(shift(x, size.width, window.width), y)
        }
        Side::Left | Side::Right => {
            let x = if side == Side::Left {
                anchor.x - gap - size.width
            } else {
                anchor.right() + gap
            };
            let y = along(anchor.y, anchor.height, size.height);
            let x = if cramped {
                shift(x, size.width, window.width)
            } else {
                x
            };
            Point::new(x, shift(y, size.height, window.height))
        }
    };
    Placed {
        position,
        max,
        fits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(400.0, 300.0);

    fn at(anchor: Rect, size: (f32, f32), placement: Placement) -> (f32, f32) {
        let size = Size::new(size.0, size.1);
        let p = place(anchor, size, WINDOW, placement, 4.0, 8.0).position;
        (p.x, p.y)
    }

    #[test]
    fn sits_beside_the_anchor_as_asked() {
        let a = Rect::new(100.0, 100.0, 80.0, 20.0);
        assert_eq!(at(a, (40.0, 30.0), Placement::Bottom), (120.0, 124.0));
        assert_eq!(at(a, (40.0, 30.0), Placement::BottomStart), (100.0, 124.0));
        assert_eq!(at(a, (40.0, 30.0), Placement::TopEnd), (140.0, 66.0));
        assert_eq!(at(a, (40.0, 30.0), Placement::RightStart), (184.0, 100.0));
        assert_eq!(at(a, (40.0, 30.0), Placement::Left), (56.0, 95.0));
    }

    #[test]
    fn right_to_left_swaps_start_and_end_but_not_left_and_right() {
        use Placement as P;
        let a = Rect::new(100.0, 100.0, 80.0, 20.0);
        let turned = |p: P| at(a, (40.0, 30.0), p.resolve(true));
        assert_eq!(turned(P::BottomStart), (140.0, 124.0));
        assert_eq!(turned(P::TopEnd), (100.0, 66.0));
        assert_eq!(turned(P::AfterStart), (56.0, 100.0));
        assert_eq!(turned(P::Before), (184.0, 95.0));
        assert_eq!(turned(P::RightStart), (184.0, 100.0));
        assert_eq!(
            at(a, (40.0, 30.0), P::AfterStart.resolve(false)),
            (184.0, 100.0)
        );
    }

    #[test]
    fn flips_when_the_other_side_has_more_room_and_shifts_inside() {
        let low = Rect::new(360.0, 260.0, 30.0, 20.0);
        // No room below: above. Too far right: pushed back in.
        assert_eq!(at(low, (100.0, 60.0), Placement::Bottom), (292.0, 196.0));
        let left = Rect::new(2.0, 100.0, 20.0, 20.0);
        assert_eq!(at(left, (100.0, 40.0), Placement::Left), (26.0, 90.0));
    }

    #[test]
    fn covers_the_anchor_when_neither_side_has_room() {
        let tall = Rect::new(0.0, 0.0, 400.0, 300.0);
        let (x, y) = at(tall, (100.0, 80.0), Placement::Bottom);
        assert_eq!((x, y), (150.0, 212.0));
    }

    #[test]
    fn the_size_is_limited_to_the_chosen_side() {
        let a = Rect::new(100.0, 100.0, 80.0, 20.0);
        let placed = place(
            a,
            Size::new(100.0, 900.0),
            WINDOW,
            Placement::Bottom,
            4.0,
            8.0,
        );
        assert_eq!(placed.max, Size::new(384.0, 168.0));
        assert_eq!(placed.position.y, 124.0);
    }
}
