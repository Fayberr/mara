//! Where scrollbars sit. All rectangles are relative to the container's border box.

use super::ScrollbarStyle;
use crate::tree::Node;
use mara_types::{Insets, Point, Rect, Size};
use taffy::style::Overflow;

/// Which part of a scrollbar a hit landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BarPart {
    Thumb { vertical: bool },
    Track { vertical: bool },
}

/// The area that reacts to the pointer is at least this wide.
const REACH: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bar {
    pub vertical: bool,
    /// Stands at the left edge, where lines end in right to left.
    pub left: bool,
    /// The strip that reacts to the pointer.
    pub track: Rect,
    /// The strip that is filled, if the style has a color for it.
    pub strip: Rect,
    pub thumb: Rect,
    /// Content pixels per pixel of thumb travel.
    pub ratio: f32,
}

/// The bar of a container for one axis, if it scrolls and there is more
/// content than room. `wide` is how it is under the pointer.
pub(crate) fn bar(node: &Node, vertical: bool, wide: bool) -> Option<Bar> {
    let overflow = node.computed.layout.overflow;
    let max = node.scroll_max;
    let shows = |vertical: bool| match vertical {
        true => overflow.y == Overflow::Scroll && max.y >= 0.5,
        false => overflow.x == Overflow::Scroll && max.x >= 0.5,
    };
    if !shows(vertical) {
        return None;
    }
    let (l, rtl) = (&node.layout, node.is_rtl());
    let border = Insets::new(l.border.top, l.border.right, l.border.bottom, l.border.left);
    let style = node.computed.paint.scrollbar_style();
    // The two do not meet in the corner. Where room is kept it is kept for good.
    let kept = match vertical {
        true => l.scrollbar_size.height,
        false => l.scrollbar_size.width,
    };
    let corner = match shows(!vertical) {
        true => kept.max(style.room()),
        false => kept,
    };
    let mut offset = node.scroll;
    let mut inner = Rect::new(0.0, 0.0, l.size.width, l.size.height).inset(border);
    if rtl {
        offset.x += max.x;
        if !vertical {
            // The corner is on the left.
            inner.x += corner;
        }
    }
    Bar::new((vertical, rtl), inner, offset, max, corner, style, wide)
}

impl Bar {
    /// `inner` is the box inside its border, `corner` what the bar leaves free
    /// at its end.
    fn new(
        (vertical, rtl): (bool, bool),
        inner: Rect,
        offset: Point,
        max: Point,
        corner: f32,
        style: &ScrollbarStyle,
        wide: bool,
    ) -> Option<Self> {
        let (length, extent, at) = if vertical {
            (inner.height, max.y, offset.y)
        } else {
            (inner.width, max.x, offset.x)
        };
        let length = length - corner;
        let room = length - 2.0 * style.inset;
        if room <= 0.0 || inner.is_empty() {
            return None;
        }
        let shortest = style.min_length.min(room);
        let size = (room * length / (length + extent)).clamp(shortest, room);
        let travel = room - size;
        let start = style.inset + travel * (at / extent).clamp(0.0, 1.0);
        let thick = match wide {
            true => style.hover_thickness,
            false => style.thickness,
        };
        // Along the bar and across it, from the outer edge.
        let place = |along: f32, length: f32, across: f32, thick: f32| {
            let size = Size::new(thick, length);
            match vertical {
                true => Rect::new(
                    match rtl {
                        true => inner.x + across,
                        false => inner.right() - across - thick,
                    },
                    inner.y + along,
                    size.width,
                    size.height,
                ),
                false => Rect::new(
                    inner.x + along,
                    inner.bottom() - across - thick,
                    size.height,
                    size.width,
                ),
            }
        };
        Some(Self {
            vertical,
            left: vertical && rtl,
            track: place(0.0, length, 0.0, style.room().max(REACH)),
            strip: place(0.0, length, 0.0, style.room()),
            thumb: place(start, size, style.inset, thick),
            ratio: if travel > 0.0 { extent / travel } else { 0.0 },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect::new(0.0, 0.0, 100.0, 204.0);

    fn at(offset: f32, corner: f32, style: &ScrollbarStyle, wide: bool) -> Bar {
        let (offset, max) = (Point::new(0.0, offset), Point::new(0.0, 204.0));
        Bar::new((true, false), BOX, offset, max, corner, style, wide).expect("bar")
    }

    #[test]
    fn the_thumb_shows_the_visible_share_and_its_place() {
        let plain = ScrollbarStyle::DEFAULT;
        // Half the content is visible, so the thumb is half the 200px track.
        let first = at(0.0, 0.0, &plain, false);
        assert_eq!(first.thumb, Rect::new(92.0, 2.0, 6.0, 100.0));
        assert_eq!(at(204.0, 0.0, &plain, false).thumb.y, 102.0);
        assert_eq!(first.ratio, 2.04);
        assert_eq!(first.track, Rect::new(88.0, 0.0, 12.0, 204.0));
    }

    #[test]
    fn a_style_moves_and_sizes_it() {
        let style = ScrollbarStyle::new()
            .thickness(3.0)
            .hover_thickness(5.0)
            .inset(4.0);
        assert_eq!(at(0.0, 0.0, &style, false).thumb.x, 93.0);
        let wide = at(204.0, 13.0, &style, true);
        assert_eq!((wide.thumb.x, wide.thumb.width), (91.0, 5.0));
        // It ends before the corner, with its distance.
        assert_eq!(wide.thumb.bottom(), 204.0 - 13.0 - 4.0);
        assert_eq!(wide.strip, Rect::new(87.0, 0.0, 13.0, 191.0));
    }
}
