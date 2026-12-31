//! Painting a picture cut into nine parts.

use super::geom::snap_widths;
use super::tiles::{Run, each};
use crate::style::{FrameParts, Repeat};
use mara_scene::{ImageOp, Op, Sampling, Shape};
use mara_types::{Insets, Rect};

/// Along one axis: where the three parts lie in the box and in the picture.
struct Thirds {
    /// Device pixels, all of them whole.
    to: [f32; 4],
    from: [f32; 4],
}

impl Thirds {
    /// From the length of the box and of the picture and the widths of both edges in them.
    fn new(start: f32, length: f32, edges: [f32; 2], picture: f32, cut: [f32; 2]) -> Self {
        // Edges that do not fit both are made smaller.
        let fit = |[a, b]: [f32; 2], room: f32| match a + b > room {
            true => [a * room / (a + b), b * room / (a + b)],
            false => [a, b],
        };
        let clean = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        let [a, b] = fit(edges.map(clean), length);
        let [c, d] = fit(cut.map(clean), picture);
        Self {
            to: [
                start,
                (start + a).round(),
                (start + length - b).round(),
                start + length,
            ],
            from: [0.0, c, picture - d, picture],
        }
    }

    fn part(&self, i: usize) -> ((f32, f32), (f32, f32)) {
        (
            (self.to[i], self.to[i + 1]),
            (self.from[i], self.from[i + 1]),
        )
    }

    /// How many times as large as in the picture its first or its last edge is drawn.
    fn zoom(&self) -> Option<f32> {
        [0, 2].into_iter().find_map(|i| {
            let ((a, b), (c, d)) = self.part(i);
            (b > a && d > c).then_some((b - a) / (d - c))
        })
    }
}

/// Draws a frame around `rect`, whose border is `border` wide. Device pixels.
pub(super) fn draw(frame: &FrameParts, rect: Rect, border: Insets, scale: f32, ops: &mut Vec<Op>) {
    let (w, h) = (frame.image.size.0 as f32, frame.image.size.1 as f32);
    let rect = rect.outset((frame.outset * scale).round());
    if rect.is_empty() || w <= 0.0 || h <= 0.0 || !frame.image.has_valid_pixel_count() {
        return;
    }
    let cut = frame.cut;
    let widths = match frame.width {
        Some(width) => snap_widths(width, scale),
        None if border != Insets::ZERO => border,
        None => snap_widths(cut, scale),
    };
    let across = Thirds::new(
        rect.x,
        rect.width,
        [widths.left, widths.right],
        w,
        [cut.left, cut.right],
    );
    let down = Thirds::new(
        rect.y,
        rect.height,
        [widths.top, widths.bottom],
        h,
        [cut.top, cut.bottom],
    );
    // Along an edge the picture is as large as it is across it, and the middle goes on as
    // the edges do.
    let (along_x, along_y) = (
        down.zoom().or_else(|| across.zoom()).unwrap_or(scale),
        across.zoom().or_else(|| down.zoom()).unwrap_or(scale),
    );
    for row in 0..3 {
        for column in 0..3 {
            if frame.hollow && row == 1 && column == 1 {
                continue;
            }
            let ((left, right), (from_left, from_right)) = across.part(column);
            let ((top, bottom), (from_top, from_bottom)) = down.part(row);
            let area = Rect::from_ltrb(left, top, right, bottom);
            let source = Rect::from_ltrb(from_left, from_top, from_right, from_bottom);
            if area.is_empty() || source.is_empty() {
                continue;
            }
            let run = |middle: bool, room: f32, length: f32, repeat: Repeat| match repeat {
                Repeat::Once => Run::new(room, room, repeat, |_| 0.0),
                _ if !middle => Run::new(room, room, Repeat::Once, |_| 0.0),
                _ => Run::new(room, length.max(1.0), repeat, |room| room * 0.5),
            };
            let x = run(
                column == 1,
                area.width,
                source.width * along_x,
                frame.repeat.0,
            );
            let y = run(
                row == 1,
                area.height,
                source.height * along_y,
                frame.repeat.1,
            );
            part(frame, area, source, (&x, &y), ops);
        }
    }
}

/// Draws the part `source` of the picture into `area`, as often as the runs say. Every tile
/// lies on whole pixels, so that no seam shows between them.
fn part(frame: &FrameParts, area: Rect, source: Rect, (x, y): (&Run, &Run), ops: &mut Vec<Op>) {
    let tile = |i: f32, j: f32| {
        let (left, top) = (area.x + x.start + x.step * i, area.y + y.start + y.step * j);
        Rect::from_ltrb(
            left.round(),
            top.round(),
            (left + x.size).round(),
            (top + y.size).round(),
        )
    };
    for tile in each(x, y, tile) {
        let Some(shown) = tile.intersect(area) else {
            continue;
        };
        let (kx, ky) = (source.width / tile.width, source.height / tile.height);
        let mut op = ImageOp::new(frame.image.clone(), Shape::rect(shown));
        op.src = Some(Rect::new(
            source.x + (shown.x - tile.x) * kx,
            source.y + (shown.y - tile.y) * ky,
            shown.width * kx,
            shown.height * ky,
        ));
        if frame.sharp {
            op.quality = Sampling::Nearest;
        }
        ops.push(Op::Image(op));
    }
}
