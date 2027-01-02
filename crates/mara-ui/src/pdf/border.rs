//! Borders: rings, and dashes and dots that come out even on every side.

use super::Error;
use super::canvas::{Canvas, Round};
use super::painter::Painter;
use mara_scene::{BorderOp, BorderStyle, FillRule, Path, PathOp, PathPaint, Stroke};
use mara_types::{Point, Rect};

impl Painter<'_, '_> {
    pub fn border(&mut self, op: &BorderOp) -> Result<(), Error> {
        let w = op.widths;
        let widths = [w.top, w.right, w.bottom, w.left].map(|v| v.max(0.0));
        let sides: Vec<usize> = (0..4).filter(|&i| widths[i] > 0.0).collect();
        let Some(&first) = sides.first().filter(|_| !op.shape.rect.is_empty()) else {
            return Ok(());
        };
        if sides.iter().all(|&i| op.brushes[i] == op.brushes[first]) {
            return self.sides(op, widths, &sides);
        }
        let mut done = [false; 4];
        for &side in &sides {
            if done[side] {
                continue;
            }
            self.canvas.save();
            let mut same = Vec::new();
            for &other in &sides {
                if op.brushes[other] == op.brushes[side] {
                    done[other] = true;
                    same.push(other);
                    let part = sector(op.shape.rect, widths, other);
                    self.canvas.path(&part, op.transform);
                }
            }
            self.canvas.clip(FillRule::NonZero);
            self.sides(op, widths, &same)?;
            self.canvas.restore();
        }
        Ok(())
    }

    /// Draws sides that share a brush. A ring is drawn whole, for a clip to cut.
    fn sides(&mut self, op: &BorderOp, widths: [f32; 4], sides: &[usize]) -> Result<(), Error> {
        let Some(brush) = sides.first().map(|&i| &op.brushes[i]) else {
            return Ok(());
        };
        let outer = Round::new(op.shape);
        let filled = match op.style {
            BorderStyle::Solid => outer.ring(widths),
            BorderStyle::Dotted => {
                let middle = outer.inner(widths.map(|v| v * 0.5));
                let mut dots = Path::new();
                for &side in sides {
                    add_dots(&middle.side(side), widths[side], &mut dots);
                }
                dots
            }
            BorderStyle::Dashed => {
                let middle = outer.inner(widths.map(|v| v * 0.5));
                for &side in sides {
                    for (path, stroke) in dashed(&middle, widths, side) {
                        let mut line = PathOp::new(path, PathPaint::Stroke(stroke), brush.clone());
                        line.transform = op.transform;
                        self.path(&line)?;
                    }
                }
                return Ok(());
            }
        };
        let draw = |canvas: &mut Canvas| canvas.path(&filled, op.transform);
        let area = op.shape.rect;
        self.fill(draw, FillRule::NonZero, brush, op.transform, area)
    }
}

/// How far it is along points.
fn length(points: &[Point]) -> f32 {
    points
        .windows(2)
        .map(|p| (p[1].x - p[0].x).hypot(p[1].y - p[0].y))
        .sum()
}

/// Dots two widths apart or nearly so, from one end of a side to the other.
fn add_dots(points: &[Point], width: f32, out: &mut Path) {
    let all = length(points);
    let count = ((all / (2.0 * width)).round() as usize).clamp(1, 8192);
    let (mut segment, mut before) = (0, 0.0);
    for n in 0..=count {
        let at = all * n as f32 / count as f32;
        while segment + 2 < points.len() && before + length(&points[segment..segment + 2]) < at {
            before += length(&points[segment..segment + 2]);
            segment += 1;
        }
        let Some(&[p, q]) = points
            .get(segment..segment + 2)
            .and_then(|s| s.first_chunk())
        else {
            return;
        };
        let step = length(&[p, q]);
        let t = if step > 0.0 {
            (at - before) / step
        } else {
            0.0
        };
        let center = Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t);
        super::painter::append(out, &Path::circle(center, width * 0.5));
    }
}

/// Dash and gap of a side, in the proportions the renderers use. A sharp end starts with a
/// whole dash, a round one with the half of a dash that the next side completes. `None` if the
/// side is too short for more than one.
fn proportions(width: f32, length: f32, sharp: [bool; 2]) -> Option<(f32, f32)> {
    let (dash, gap) = if width >= 3.0 {
        (2.0 * width, width)
    } else {
        (3.0 * width, 2.0 * width)
    };
    let period = dash + gap;
    let halves = match sharp {
        [true, true] if length <= dash => return None,
        [true, true] if length <= dash + period => {
            let fit = length / (dash + period);
            return Some((dash * fit, gap * fit));
        }
        [true, true] => {
            // The dash stays and the gap gives way, to whichever count changes it least.
            let gap_of = |count: f32| (length - count * dash) / (count - 1.0);
            let fewer = ((length + gap) / period).floor();
            let (wide, narrow) = (gap_of(fewer), gap_of(fewer + 1.0));
            let wide_is_closer = narrow <= 0.0 || (wide - gap).abs() < (narrow - gap).abs();
            return Some((dash, if wide_is_closer { wide } else { narrow }));
        }
        [false, false] => 0.0,
        _ => dash / period * 0.5,
    };
    let count = (length / period - halves).round().max(1.0);
    let fit = length / ((count + halves) * period);
    Some((dash * fit, gap * fit))
}

/// In pixels of the scene.
const OVERLAP: f32 = 0.4;

/// The lines of one dashed side.
fn dashed(middle: &Round, widths: [f32; 4], side: usize) -> Vec<(Path, Stroke)> {
    let next = (side + 1) % 4;
    let mut points = middle.side(side);
    let stroke = Stroke::new(widths[side]);
    let mut lines = Vec::new();
    let along = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][side];
    let shift = |p: Point, by: f32| Point::new(p.x + along.0 * by, p.y + along.1 * by);
    let sharp = [middle.is_sharp(side), middle.is_sharp(next)];
    // Two sides share the square at a sharp corner. The top or bottom one draws it, and the
    // dashes of both go on from there.
    let mut skipped = [0.0_f32; 2];
    let last = points.len() - 1;
    for (end, (at, other, inwards)) in [(0, (side + 3) % 4, 1.0), (last, next, -1.0)]
        .into_iter()
        .enumerate()
    {
        if !sharp[end] {
            continue;
        }
        let (corner, half) = (points[at], widths[other] * 0.5);
        points[at] = shift(corner, inwards * half);
        skipped[end] = widths[other];
        if side.is_multiple_of(2) && half > 0.0 {
            let mut square = Path::new();
            square
                .move_to(shift(corner, -inwards * half))
                .line_to(points[at]);
            lines.push((square, stroke.clone()));
        }
    }
    let mut line = stroke;
    let full = length(&points) + skipped[0] + skipped[1];
    if let Some((dash, gap)) = proportions(widths[side], full, sharp) {
        line.dashes = [dash, gap].into();
        line.dash_offset = if sharp[0] {
            skipped[0]
        } else {
            dash * 0.5 - OVERLAP
        };
    }
    // Two halves of a dash that only touched would show a seam.
    let beyond = |p: Point, from: Point| {
        let far = (p.x - from.x).hypot(p.y - from.y);
        let by = if far > 0.0 { OVERLAP / far } else { 0.0 };
        Point::new(p.x + (p.x - from.x) * by, p.y + (p.y - from.y) * by)
    };
    if !sharp[0] {
        points[0] = beyond(points[0], points[1]);
    }
    if !sharp[1] {
        points[last] = beyond(points[last], points[last - 1]);
    }
    let mut path = Path::new();
    path.move_to(points[0]);
    for &p in &points[1..] {
        path.line_to(p);
    }
    lines.push((path, line));
    lines
}

/// The part of a box that the color of one side of its border takes: nearer to that side than
/// to the others, measured in border widths. Sides are top, right, bottom, left.
fn sector(r: Rect, widths: [f32; 4], side: usize) -> Path {
    let [t, right, b, l] = widths;
    // How many border widths it is to the middle, where opposite sides meet.
    let meet = |room: f32, both: f32| if both > 0.0 { room / both } else { f32::MAX };
    let s = meet(r.width, l + right)
        .min(meet(r.height, t + b))
        .min(r.width.max(r.height));
    let outer = [
        Point::new(r.x, r.y),
        Point::new(r.right(), r.y),
        Point::new(r.right(), r.bottom()),
        Point::new(r.x, r.bottom()),
    ];
    let inner = [
        Point::new(r.x + l * s, r.y + t * s),
        Point::new(r.right() - right * s, r.y + t * s),
        Point::new(r.right() - right * s, r.bottom() - b * s),
        Point::new(r.x + l * s, r.bottom() - b * s),
    ];
    let next = (side + 1) % 4;
    let mut path = Path::new();
    path.move_to(outer[side])
        .line_to(outer[next])
        .line_to(inner[next])
        .line_to(inner[side])
        .close();
    path
}
