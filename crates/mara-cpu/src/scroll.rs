//! Copying pixels that only moved, inside one buffer.

use crate::Target;
use mara_scene::Move;
use mara_types::IntRect;

/// Copies `moved.area` from where it was in the same buffer, so that the frame
/// before can be turned into the new one by repainting only what else changed.
/// Returns false, leaving the buffer untouched, if the move does not fit it.
///
/// ```
/// use mara_cpu::{Target, shift};
/// use mara_scene::Move;
/// use mara_types::IntRect;
/// let mut pixels = vec![1, 2, 3, 4];
/// let all = IntRect::new(0, 1, 2, 1);
/// let moved = Move { area: all, dx: 0, dy: 1, region: IntRect::new(0, 0, 2, 2) };
/// assert!(shift(&mut Target::new(&mut pixels, 2, 2), &moved));
/// assert_eq!(pixels, [1, 2, 1, 2]);
/// ```
pub fn shift(target: &mut Target<'_>, moved: &Move) -> bool {
    let (area, source) = (moved.area, moved.source());
    let (width, height) = (i64::from(target.width), i64::from(target.height));
    let fits = |r: IntRect| {
        r.x >= 0 && r.y >= 0 && i64::from(r.right()) <= width && i64::from(r.bottom()) <= height
    };
    let stride = target.stride;
    if area.is_empty()
        || !fits(area)
        || !fits(source)
        || stride < target.width as usize
        || (height as usize - 1) * stride + width as usize > target.pixels.len()
    {
        return false;
    }
    let row = area.width as usize;
    let at = |r: IntRect, i: i32| (r.y + i) as usize * stride + r.x as usize;
    // Rows that have not been read yet must not be overwritten.
    let down = moved.dy > 0;
    for n in 0..area.height {
        let i = if down { area.height - 1 - n } else { n };
        let from = at(source, i);
        target.pixels.copy_within(from..from + row, at(area, i));
    }
    true
}
