//! Hit testing of a stroked path.

use crate::{LineCap, LineJoin, Path, PathVerb, Stroke};
use mara_types::Point;

/// How far a chord may be from its curve, far below what a pointer can aim at.
const FLATNESS: f64 = 0.02;
const MAX_DEPTH: u8 = 12;

#[derive(Clone, Copy, PartialEq)]
struct Pt(f64, f64);

impl Pt {
    fn from(p: Point) -> Option<Self> {
        (p.x.is_finite() && p.y.is_finite()).then_some(Self(f64::from(p.x), f64::from(p.y)))
    }

    fn plus(self, b: Self) -> Self {
        Self(self.0 + b.0, self.1 + b.1)
    }

    fn minus(self, b: Self) -> Self {
        Self(self.0 - b.0, self.1 - b.1)
    }

    fn times(self, k: f64) -> Self {
        Self(self.0 * k, self.1 * k)
    }

    fn middle(self, b: Self) -> Self {
        self.plus(b).times(0.5)
    }

    fn dot(self, b: Self) -> f64 {
        self.0 * b.0 + self.1 * b.1
    }

    fn cross(self, b: Self) -> f64 {
        self.0 * b.1 - self.1 * b.0
    }

    fn length(self) -> f64 {
        self.0.hypot(self.1)
    }

    fn normal(self) -> Self {
        Self(-self.1, self.0)
    }
}

/// A corner of the flattened path. Between the pieces of one curve it is smooth, and the
/// line's own joins do not apply.
#[derive(Clone, Copy)]
struct Corner {
    at: Pt,
    smooth: bool,
}

fn add(points: &mut Vec<Corner>, at: Pt, smooth: bool) {
    if points.last().is_none_or(|last| last.at != at) {
        points.push(Corner { at, smooth });
    } else if let Some(last) = points.last_mut() {
        last.smooth &= smooth;
    }
}

fn cubic([a, b, c, d]: [Pt; 4], depth: u8, points: &mut Vec<Corner>) {
    let off = |p: Pt| {
        let chord = d.minus(a);
        let length = chord.length();
        let along = p.minus(a).dot(chord);
        if length == 0.0 || along < 0.0 || along > length * length {
            p.minus(a).length().min(p.minus(d).length())
        } else {
            chord.cross(p.minus(a)).abs() / length
        }
    };
    if depth == 0 || (off(b) <= FLATNESS && off(c) <= FLATNESS) {
        add(points, d, true);
        return;
    }
    let (ab, bc, cd) = (a.middle(b), b.middle(c), c.middle(d));
    let (abc, bcd) = (ab.middle(bc), bc.middle(cd));
    let mid = abc.middle(bcd);
    cubic([a, ab, abc, mid], depth - 1, points);
    cubic([mid, bcd, cd, d], depth - 1, points);
}

struct Pen<'a> {
    stroke: &'a Stroke,
    half: f64,
    tolerance: f64,
    at: Pt,
}

impl Pen<'_> {
    fn near(&self, distance: f64) -> bool {
        distance <= self.tolerance
    }

    /// The straight part between two corners, grown at its ends by `ends`.
    fn on_segment(&self, a: Pt, b: Pt, ends: (f64, f64)) -> bool {
        let line = b.minus(a);
        let length = line.length();
        let along = line.times(1.0 / length);
        let p = self.at.minus(a);
        let (x, y) = (p.dot(along), p.cross(along).abs());
        let dx = (-x - ends.0).max(x - length - ends.1).max(0.0);
        self.near(dx.hypot((y - self.half).max(0.0)))
    }

    /// The round cap past `end` of a line that comes in along `along`.
    fn on_cap(&self, end: Pt, along: Pt) -> bool {
        let p = self.at.minus(end);
        p.dot(along) >= 0.0 && self.near(p.length() - self.half)
    }

    /// What a join adds on the outside of a corner.
    fn on_join(&self, corner: Corner, before: Pt, after: Pt) -> bool {
        let turn = before.cross(after);
        let dot = before.dot(after).clamp(-1.0, 1.0);
        if turn.abs() <= 1e-10 && dot >= 0.0 {
            return false;
        }
        let side = if turn >= 0.0 { -self.half } else { self.half };
        let (a, b) = (before.normal().times(side), after.normal().times(side));
        let v = corner.at;
        if corner.smooth || self.stroke.join == LineJoin::Round {
            // Only the wedge between the two ends; the lines cover the rest.
            let p = self.at.minus(v);
            let sign = a.cross(b).signum();
            let within = if dot <= -1.0 + 1e-10 {
                p.dot(before) >= 0.0
            } else {
                a.cross(p) * sign >= 0.0 && p.cross(b) * sign >= 0.0
            };
            return within && self.near(p.length() - self.half);
        }
        let denominator = 1.0 + dot;
        let limit = f64::from(self.stroke.miter_limit.max(1.0));
        let mitered = self.stroke.join == LineJoin::Miter
            && denominator > 0.0
            && (2.0 / denominator).sqrt() <= limit;
        if mitered {
            let tip = v.plus(a.plus(b).times(1.0 / denominator));
            self.on_polygon(&[v, v.plus(a), tip, v.plus(b)])
        } else {
            self.on_polygon(&[v, v.plus(a), v.plus(b)])
        }
    }

    /// Whether the point is in or near a convex polygon.
    fn on_polygon(&self, corners: &[Pt]) -> bool {
        let (mut left, mut right) = (false, false);
        let mut nearest = f64::INFINITY;
        for (i, &a) in corners.iter().enumerate() {
            let line = corners[(i + 1) % corners.len()].minus(a);
            let p = self.at.minus(a);
            let turn = line.cross(p);
            left |= turn > 0.0;
            right |= turn < 0.0;
            let length2 = line.dot(line);
            let share = if length2 > 0.0 {
                (p.dot(line) / length2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            nearest = nearest.min(p.minus(line.times(share)).length());
        }
        !(left && right) || self.near(nearest)
    }

    fn on_line(&self, points: &[Corner], closed: bool) -> bool {
        let n = points.len();
        let cap = self.stroke.cap;
        if n < 2 {
            // A line without length still shows its caps.
            let Some(point) = points.first().filter(|_| !closed) else {
                return false;
            };
            let p = self.at.minus(point.at);
            return match cap {
                LineCap::Butt => false,
                LineCap::Round => self.near(p.length() - self.half),
                LineCap::Square => {
                    let out = |v: f64| (v.abs() - self.half).max(0.0);
                    self.near(out(p.0).hypot(out(p.1)))
                }
            };
        }
        let segments = if closed { n } else { n - 1 };
        let ends = |i: usize| (points[i].at, points[(i + 1) % n].at);
        let direction = |i: usize| {
            let (a, b) = ends(i);
            let line = b.minus(a);
            line.times(1.0 / line.length())
        };
        let square = |at_end: bool| {
            if at_end && !closed && cap == LineCap::Square {
                self.half
            } else {
                0.0
            }
        };
        for (i, &corner) in points.iter().enumerate().take(segments) {
            let (a, b) = ends(i);
            if self.on_segment(a, b, (square(i == 0), square(i + 1 == segments))) {
                return true;
            }
            if (closed || i > 0)
                && self.on_join(
                    corner,
                    direction((i + segments - 1) % segments),
                    direction(i),
                )
            {
                return true;
            }
        }
        !closed
            && cap == LineCap::Round
            && (self.on_cap(points[0].at, direction(0).times(-1.0))
                || self.on_cap(points[n - 1].at, direction(segments - 1)))
    }
}

pub(crate) fn contains(path: &Path, point: Point, stroke: &Stroke, tolerance: f32) -> bool {
    let width = f64::from(stroke.width);
    let (Some(at), Some(bounds)) = (Pt::from(point), path.bounds()) else {
        return false;
    };
    if width <= 0.0 || !width.is_finite() {
        return false;
    }
    let pen = Pen {
        stroke,
        half: width * 0.5,
        // A hair of its own, so that the very edge counts.
        tolerance: f64::from(tolerance).max(0.0) + 1e-6,
        at,
    };
    let sharp = match stroke.join {
        LineJoin::Miter => f64::from(stroke.miter_limit).max(1.5),
        _ => 1.5,
    };
    let reach = (pen.half * sharp + pen.tolerance) as f32;
    if !bounds.outset(reach).contains(point) {
        return false;
    }

    let mut points: Vec<Corner> = Vec::new();
    let mut start = Pt(0.0, 0.0);
    let mut last = start;
    let mut walked = false;
    for verb in path.verbs() {
        let ends = match *verb {
            PathVerb::MoveTo(p) => {
                if walked && pen.on_line(&points, false) {
                    return true;
                }
                let Some(p) = Pt::from(p) else {
                    return false;
                };
                (start, last, walked) = (p, p, false);
                points.clear();
                continue;
            }
            PathVerb::Close => {
                if walked {
                    if points.len() > 1 && last == start {
                        points.pop();
                    }
                    if pen.on_line(&points, true) {
                        return true;
                    }
                }
                (last, walked) = (start, false);
                points.clear();
                continue;
            }
            PathVerb::LineTo(p) => [Some(last), None, None, Pt::from(p)],
            PathVerb::QuadTo(c, p) => {
                // The same curve with two control points.
                let toward = |end: Pt| Pt::from(c).map(|c| end.plus(c.minus(end).times(2.0 / 3.0)));
                let end = Pt::from(p);
                [Some(last), toward(last), end.and_then(toward), end]
            }
            PathVerb::CubicTo(a, b, p) => [Some(last), Pt::from(a), Pt::from(b), Pt::from(p)],
        };
        let [Some(from), a, b, Some(to)] = ends else {
            return false;
        };
        if points.is_empty() {
            add(&mut points, from, false);
        }
        match (a, b) {
            (Some(a), Some(b)) => {
                cubic([from, a, b, to], MAX_DEPTH, &mut points);
                if let Some(end) = points.last_mut() {
                    end.smooth = false;
                }
            }
            _ if matches!(verb, PathVerb::LineTo(_)) => add(&mut points, to, false),
            _ => return false,
        }
        (last, walked) = (to, true);
    }
    walked && pen.on_line(&points, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(data: &str) -> Path {
        Path::from_svg(data).expect("path")
    }

    fn hit(path: &Path, x: f32, y: f32, stroke: &Stroke) -> bool {
        path.stroke_contains(Point::new(x, y), stroke, 0.0)
    }

    #[test]
    fn width_and_tolerance_decide_beside_a_line() {
        let line = path("M10 10 H50");
        let stroke = Stroke::new(4.0);
        assert!(hit(&line, 30.0, 11.9, &stroke));
        assert!(!hit(&line, 30.0, 12.1, &stroke));
        assert!(line.stroke_contains(Point::new(30.0, 14.9), &stroke, 3.0));
        assert!(!line.stroke_contains(Point::new(30.0, 15.1), &stroke, 3.0));
        assert!(!hit(&line, 30.0, 10.0, &Stroke::new(0.0)));
        assert!(!hit(&Path::new(), 0.0, 0.0, &stroke));
        assert!(!hit(&line, f32::NAN, 10.0, &stroke));
    }

    #[test]
    fn caps_reach_past_the_ends() {
        let line = path("M10 10 H50");
        let mut stroke = Stroke::new(8.0);
        assert!(!hit(&line, 52.0, 10.0, &stroke));
        assert!(!line.stroke_contains(Point::new(53.1, 10.0), &stroke, 3.0));
        stroke.cap = LineCap::Round;
        assert!(hit(&line, 53.9, 10.0, &stroke));
        assert!(hit(&line, 6.1, 10.0, &stroke));
        assert!(!hit(&line, 53.5, 13.5, &stroke));
        stroke.cap = LineCap::Square;
        assert!(hit(&line, 53.5, 13.5, &stroke));
        assert!(!hit(&line, 54.1, 10.0, &stroke));
    }

    #[test]
    fn joins_fill_the_outside_of_a_corner() {
        let corner = path("M10 50 V10 H50");
        let mut stroke = Stroke::new(10.0);
        // The tip of the miter, the middle of the bevel, and the arc between them.
        assert!(hit(&corner, 5.2, 5.2, &stroke));
        stroke.join = LineJoin::Bevel;
        assert!(!hit(&corner, 7.2, 7.2, &stroke));
        assert!(hit(&corner, 7.7, 7.7, &stroke));
        stroke.join = LineJoin::Round;
        assert!(hit(&corner, 6.6, 6.6, &stroke));
        assert!(!hit(&corner, 6.3, 6.3, &stroke));
        stroke.join = LineJoin::Miter;
        stroke.miter_limit = 1.0;
        assert!(!hit(&corner, 7.2, 7.2, &stroke));
    }

    #[test]
    fn closed_paths_have_a_join_and_no_caps() {
        let open = path("M10 10 H50 V50 H10 L10 10");
        let closed = path("M10 10 H50 V50 H10 Z");
        let stroke = Stroke::new(8.0);
        assert!(!hit(&open, 6.5, 6.5, &stroke));
        assert!(hit(&closed, 6.5, 6.5, &stroke));
        assert!(hit(&closed, 10.0, 30.0, &stroke));
        assert!(!hit(&closed, 30.0, 30.0, &stroke));
    }

    #[test]
    fn curves_are_followed_and_a_short_first_piece_keeps_its_butt_end() {
        let circle = Path::circle(Point::new(50.0, 50.0), 40.0);
        let stroke = Stroke::new(2.0);
        for step in 0..72 {
            let (sin, cos) = (step as f32 * 5.0).to_radians().sin_cos();
            let at = |r: f32| Point::new(50.0 + r * cos, 50.0 + r * sin);
            assert!(circle.stroke_contains(at(40.9), &stroke, 0.0), "{step}");
            assert!(circle.stroke_contains(at(39.1), &stroke, 0.0), "{step}");
            assert!(!circle.stroke_contains(at(41.2), &stroke, 0.0), "{step}");
            assert!(!circle.stroke_contains(at(38.8), &stroke, 0.0), "{step}");
        }
        let bend = path("M50 50 Q90 50 90 90");
        let wide = Stroke::new(30.0);
        assert!(hit(&bend, 51.0, 60.0, &wide));
        assert!(!hit(&bend, 48.5, 60.0, &wide));
    }

    #[test]
    fn a_line_without_length_is_its_caps() {
        let dot = path("M20 20 L20 20");
        let mut stroke = Stroke::new(10.0);
        assert!(!hit(&dot, 20.0, 20.0, &stroke));
        stroke.cap = LineCap::Round;
        assert!(hit(&dot, 24.0, 20.0, &stroke));
        assert!(!hit(&dot, 24.0, 24.0, &stroke));
        stroke.cap = LineCap::Square;
        assert!(hit(&dot, 24.0, 24.0, &stroke));
    }
}
