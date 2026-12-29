//! Where scrollbars sit. All rectangles are relative to the container's border box.

use mara_types::{Insets, Point, Rect, Size};

/// Which part of a scrollbar a hit landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BarPart {
    Thumb { vertical: bool },
    Track { vertical: bool },
}

/// Width of the area that reacts to the pointer.
pub(crate) const REACH: f32 = 12.0;
const THIN: f32 = 6.0;
const WIDE: f32 = 8.0;
const EDGE: f32 = 2.0;
const SHORTEST: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bar {
    pub vertical: bool,
    pub track: Rect,
    pub thumb: Rect,
    /// Content pixels per pixel of thumb travel.
    pub ratio: f32,
}

/// The bar for one axis, if the content is larger than the box.
pub(crate) fn bar(
    vertical: bool,
    size: Size,
    border: Insets,
    offset: Point,
    max: Point,
    wide: bool,
) -> Option<Bar> {
    let inner = Rect::new(0.0, 0.0, size.width, size.height).inset(border);
    let (view, extent, at) = if vertical {
        (inner.height, max.y, offset.y)
    } else {
        (inner.width, max.x, offset.x)
    };
    if extent < 0.5 || view <= 2.0 * EDGE || inner.is_empty() {
        return None;
    }
    let room = view - 2.0 * EDGE;
    let length = (room * view / (view + extent)).clamp(SHORTEST.min(room), room);
    let travel = room - length;
    let start = EDGE + travel * (at / extent).clamp(0.0, 1.0);
    let thick = if wide { WIDE } else { THIN };
    let (track, thumb) = if vertical {
        let x = inner.right() - EDGE - thick;
        (
            Rect::new(inner.right() - REACH, inner.y, REACH, inner.height),
            Rect::new(x, inner.y + start, thick, length),
        )
    } else {
        let y = inner.bottom() - EDGE - thick;
        (
            Rect::new(inner.x, inner.bottom() - REACH, inner.width, REACH),
            Rect::new(inner.x + start, y, length, thick),
        )
    };
    Some(Bar {
        vertical,
        track,
        thumb,
        ratio: if travel > 0.0 { extent / travel } else { 0.0 },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_shows_the_visible_share_and_its_place() {
        let size = Size::new(100.0, 204.0);
        let max = Point::new(0.0, 204.0);
        let at = |offset: f32| {
            bar(
                true,
                size,
                Insets::ZERO,
                Point::new(0.0, offset),
                max,
                false,
            )
            .expect("bar")
        };
        // Half the content is visible, so the thumb is half the 200px track.
        assert_eq!(at(0.0).thumb, Rect::new(92.0, 2.0, 6.0, 100.0));
        assert_eq!(at(204.0).thumb.y, 102.0);
        assert_eq!(at(0.0).ratio, 2.04);
        let none = bar(false, size, Insets::ZERO, Point::ZERO, max, false);
        assert_eq!(none, None, "nothing to scroll sideways");
    }
}
