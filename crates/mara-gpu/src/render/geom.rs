//! Integer device rects, as mara-cpu rounds them.

use mara_types::{IntRect, Rect};

pub(crate) const EMPTY: IntRect = IntRect::new(0, 0, 0, 0);

pub(crate) fn intersect(a: IntRect, b: IntRect) -> IntRect {
    a.intersect(b).unwrap_or(EMPTY)
}

pub(crate) fn union(a: IntRect, b: IntRect) -> IntRect {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    IntRect::from_ltrb(
        a.x.min(b.x),
        a.y.min(b.y),
        a.right().max(b.right()),
        a.bottom().max(b.bottom()),
    )
}

pub(crate) fn outset(rect: IntRect, n: i32) -> IntRect {
    if rect.is_empty() {
        return EMPTY;
    }
    IntRect::from_ltrb(
        rect.x.saturating_sub(n),
        rect.y.saturating_sub(n),
        rect.right().saturating_add(n),
        rect.bottom().saturating_add(n),
    )
}

/// The pixel rect covering `rect`, empty for empty or non finite input.
pub(crate) fn bounds(rect: Rect) -> IntRect {
    if rect.is_empty()
        || ![rect.x, rect.y, rect.right(), rect.bottom()]
            .into_iter()
            .all(f32::is_finite)
    {
        EMPTY
    } else {
        rect.round_out()
    }
}

pub(crate) fn area(r: IntRect) -> u64 {
    r.width.max(0) as u64 * r.height.max(0) as u64
}

/// `[x0, y0, x1, y1]` for shader bounds.
pub(crate) fn corners(r: IntRect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.right() as f32, r.bottom() as f32]
}

/// `[x, y, width, height]` for shader rects.
pub(crate) fn xywh(r: IntRect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.width as f32, r.height as f32]
}

pub(crate) fn overlaps(a: IntRect, b: IntRect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}
