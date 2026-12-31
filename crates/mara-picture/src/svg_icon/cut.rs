//! Cuts the shapes of a pattern at the edges of its tile. The pieces of all tiles then make one
//! outline, in which edges that meet leave no seam.

use super::parse::moved;
use super::{SvgPaint, SvgShape};
use mara_scene::{FillRule, LineCap, LineJoin, Path, PathVerb, Stroke};
use mara_types::{Affine, Point, Rect};
use std::sync::Arc;

/// Straight pieces a curve is made of.
const STEPS: u8 = 24;

/// A line without curves, and whether it goes back to its start.
struct Contour {
    points: Vec<Point>,
    closed: bool,
}

/// Straight lines along `path`.
fn flatten(path: &Path) -> Vec<Contour> {
    let mut all: Vec<Contour> = Vec::new();
    for verb in path.verbs() {
        if let PathVerb::MoveTo(p) = *verb {
            all.push(Contour {
                points: vec![p],
                closed: false,
            });
            continue;
        }
        if let Some(done) = all.last().filter(|last| last.closed) {
            // Without a move, the next outline starts where this one did.
            let points = done.points.first().copied().into_iter().collect();
            all.push(Contour {
                points,
                closed: false,
            });
        }
        let Some(contour) = all.last_mut() else {
            continue;
        };
        let points = &mut contour.points;
        let from = points.last().copied().unwrap_or_default();
        let mut curve = |a: Point, b: Point, to: Point| {
            for i in 1..=STEPS {
                let t = f32::from(i) / f32::from(STEPS);
                let u = 1.0 - t;
                let at = |p: f32, a: f32, b: f32, q: f32| {
                    u * u * u * p + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * q
                };
                points.push(Point::new(
                    at(from.x, a.x, b.x, to.x),
                    at(from.y, a.y, b.y, to.y),
                ));
            }
        };
        match *verb {
            PathVerb::MoveTo(_) => {}
            PathVerb::LineTo(p) => points.push(p),
            PathVerb::QuadTo(c, p) => {
                let third = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0;
                let a = Point::new(third(from.x, c.x), third(from.y, c.y));
                let b = Point::new(third(p.x, c.x), third(p.y, c.y));
                curve(a, b, p);
            }
            PathVerb::CubicTo(a, b, p) => curve(a, b, p),
            PathVerb::Close => contour.closed = true,
        }
    }
    all
}

/// The bounds of the outline itself, without the control points of its curves.
pub(super) fn tight_bounds(path: &Path) -> Option<Rect> {
    let mut all = Path::new();
    for contour in flatten(path) {
        add(&mut all, &contour.points);
    }
    all.bounds()
}

fn add(out: &mut Path, points: &[Point]) {
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    out.move_to(*first);
    for &p in rest {
        out.line_to(p);
    }
    out.close();
}

/// The part of a polygon that is in `area`.
fn cut(points: &[Point], area: Rect) -> Vec<Point> {
    let mut points = points.to_vec();
    // How far inside of each edge a point is.
    let edges: [fn(Point, Rect) -> f32; 4] = [
        |p, r| p.x - r.x,
        |p, r| Rect::right(r) - p.x,
        |p, r| p.y - r.y,
        |p, r| r.bottom() - p.y,
    ];
    for inside in edges {
        let mut kept = Vec::with_capacity(points.len() + 2);
        let mut last = points.last().copied().unwrap_or_default();
        for &p in &points {
            let (a, b) = (inside(last, area), inside(p, area));
            if (a < 0.0) != (b < 0.0) {
                let t = a / (a - b);
                kept.push(Point::new(
                    last.x + (p.x - last.x) * t,
                    last.y + (p.y - last.y) * t,
                ));
            }
            if b >= 0.0 {
                kept.push(p);
            }
            last = p;
        }
        points = kept;
    }
    points
}

/// Convex pieces that together cover a line, all turning the same way.
fn pieces(contour: &Contour, stroke: &Stroke) -> Vec<Vec<Point>> {
    let half = stroke.width * 0.5;
    let mut points = contour.points.clone();
    if contour.closed {
        points.extend(contour.points.first().copied());
    }
    points.dedup();
    let mut out: Vec<Vec<Point>> = Vec::new();
    let mut piece = |mut points: Vec<Point>| {
        let around = points.iter().zip(points.iter().cycle().skip(1));
        let area: f32 = around.map(|(a, b)| a.x * b.y - b.x * a.y).sum();
        if area < 0.0 {
            points.reverse();
        }
        out.push(points);
    };
    let disc = |at: Point| -> Vec<Point> {
        (0..32u8)
            .map(|i| (f32::from(i) / 32.0 * std::f32::consts::TAU).sin_cos())
            .map(|(sin, cos)| Point::new(at.x + half * cos, at.y + half * sin))
            .collect()
    };
    // The way of each segment, one half width long.
    let ways: Vec<Point> = points
        .iter()
        .zip(points.iter().skip(1))
        .map(|(a, b)| {
            let (x, y) = (b.x - a.x, b.y - a.y);
            let k = half / x.hypot(y);
            Point::new(x * k, y * k)
        })
        .collect();
    let closed = contour.closed && ways.len() > 1;
    let last = ways.len().saturating_sub(1);
    for (i, (ends, way)) in points.windows(2).zip(&ways).enumerate() {
        let &[mut a, mut b] = ends else {
            continue;
        };
        if stroke.cap == LineCap::Square && !closed {
            if i == 0 {
                a = Point::new(a.x - way.x, a.y - way.y);
            }
            if i == last {
                b = Point::new(b.x + way.x, b.y + way.y);
            }
        }
        piece(vec![
            Point::new(a.x - way.y, a.y + way.x),
            Point::new(b.x - way.y, b.y + way.x),
            Point::new(b.x + way.y, b.y - way.x),
            Point::new(a.x + way.y, a.y - way.x),
        ]);
    }
    if stroke.cap == LineCap::Round && !closed {
        for end in [points.first(), points.last()].into_iter().flatten() {
            piece(disc(*end));
        }
    }
    let joins = points
        .iter()
        .skip(1)
        .zip(ways.iter().zip(ways.iter().skip(1)));
    let around = closed
        .then(|| Some((points.first()?, (ways.last()?, ways.first()?))))
        .flatten();
    for (&at, (a, b)) in joins.chain(around) {
        let turn = a.x * b.y - a.y * b.x;
        if turn == 0.0 && a.x * b.x + a.y * b.y > 0.0 {
            continue;
        }
        if stroke.join == LineJoin::Round {
            piece(disc(at));
            continue;
        }
        // The outer side of the turn.
        let side = if turn > 0.0 { 1.0 } else { -1.0 };
        let from = Point::new(at.x + a.y * side, at.y - a.x * side);
        let to = Point::new(at.x + b.y * side, at.y - b.x * side);
        let mut corner = vec![at, from];
        // How long the tip is, squared, in half widths.
        let along = 1.0 + (a.x * b.x + a.y * b.y) / (half * half);
        if stroke.join == LineJoin::Miter
            && along > 1e-6
            && 2.0 / along <= stroke.miter_limit * stroke.miter_limit
        {
            let middle = Point::new(from.x + to.x - 2.0 * at.x, from.y + to.y - 2.0 * at.y);
            corner.push(Point::new(at.x + middle.x / along, at.y + middle.y / along));
        }
        corner.push(to);
        piece(corner);
    }
    out
}

/// What of `shape` is in `area`, which `to` puts in the icon. Its line becomes a shape as well.
pub(super) fn cut_shape(shape: &SvgShape, to: Affine, area: Rect) -> [SvgShape; 2] {
    let back = to.inverse().unwrap_or(Affine::IDENTITY);
    let contours = flatten(&moved(&shape.path, back));
    let made = |polygons: &mut dyn Iterator<Item = Vec<Point>>| {
        let mut path = Path::new();
        for polygon in polygons {
            add(&mut path, &cut(&polygon, area));
        }
        path.set_hard_edges(shape.path.hard_edges());
        Arc::new(moved(&path, to))
    };
    let fill = SvgShape {
        path: match shape.fill {
            SvgPaint::None => Arc::default(),
            _ => made(&mut contours.iter().map(|contour| contour.points.clone())),
        },
        stroke: SvgPaint::None,
        ..shape.clone()
    };
    let [a, b, c, d, _, _] = back.0;
    let mut stroke = shape.stroke_props.clone();
    stroke.width *= (a * d - b * c).abs().sqrt();
    let line = SvgShape {
        path: match shape.stroke {
            SvgPaint::None => Arc::default(),
            _ if stroke.width <= 0.0 => Arc::default(),
            _ => made(&mut contours.iter().flat_map(|contour| pieces(contour, &stroke))),
        },
        fill: shape.stroke,
        fill_rule: FillRule::NonZero,
        fill_opacity: shape.stroke_opacity,
        stroke: SvgPaint::None,
        ..shape.clone()
    };
    [fill, line]
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::Color;

    #[test]
    fn the_cut_line_covers_what_the_line_covers_in_the_area() {
        let area = Rect::new(2.0, 2.0, 12.0, 12.0);
        let path = Path::from_svg("M0 4L9 5L4 12M12 0C4 8 16 9 9 16").expect("a valid path");
        for (cap, join) in [
            (LineCap::Butt, LineJoin::Miter),
            (LineCap::Round, LineJoin::Round),
            (LineCap::Square, LineJoin::Bevel),
        ] {
            let mut stroke = Stroke::new(2.6);
            (stroke.cap, stroke.join) = (cap, join);
            let shape = SvgShape {
                path: Arc::new(path.clone()),
                fill: SvgPaint::None,
                fill_rule: FillRule::NonZero,
                stroke: SvgPaint::Color(Color::BLACK),
                stroke_props: stroke.clone(),
                fill_opacity: 1.0,
                stroke_opacity: 1.0,
            };
            let [_, line] = cut_shape(&shape, Affine::rotate(0.3), area);
            let line = moved(&line.path, Affine::rotate(-0.3));
            let whole = moved(&path, Affine::rotate(-0.3));
            let mut wrong = 0;
            for i in 0..80u8 {
                for j in 0..80u8 {
                    let at = Point::new(f32::from(i) * 0.2 + 0.03, f32::from(j) * 0.2 + 0.03);
                    let want = area.contains(at) && whole.stroke_contains(at, &stroke, 0.0);
                    wrong += usize::from(line.contains(at, FillRule::NonZero) != want);
                }
            }
            // Curves are made of straight pieces, so a point close to an edge may differ.
            assert!(wrong < 7, "{cap:?} {join:?}: {wrong}");
        }
    }
}
