//! Stroke outlines in user space, flattened to a device-space error bound.

use crate::coverage::{FLATNESS, Pt, cubic, quad};
use mara_scene::{LineCap, LineJoin, Path, PathVerb, Stroke};
use mara_types::{Affine, Point};
use std::f64::consts::{PI, TAU};

impl Pt {
    fn plus(self, b: Self) -> Self {
        Self(self.0 + b.0, self.1 + b.1)
    }

    fn minus(self, b: Self) -> Self {
        Self(self.0 - b.0, self.1 - b.1)
    }

    fn times(self, k: f64) -> Self {
        Self(self.0 * k, self.1 * k)
    }

    fn dot(self, b: Self) -> f64 {
        self.0 * b.0 + self.1 * b.1
    }

    fn cross(self, b: Self) -> f64 {
        self.0 * b.1 - self.1 * b.0
    }

    fn normal(self) -> Self {
        Self(-self.1, self.0)
    }

    fn point(self) -> Point {
        Point::new(self.0 as f32, self.1 as f32)
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    at: Pt,
    smooth: bool,
}

impl From<Pt> for Vertex {
    fn from(at: Pt) -> Self {
        Self { at, smooth: false }
    }
}

pub(crate) fn outline(path: &Path, stroke: &Stroke, transform: Affine) -> Option<Path> {
    let [a, b, c, d, _, _] = transform.0.map(f64::from);
    let scale = (a * a + b * b + c * c + d * d).sqrt();
    if stroke.width <= 0.0 || !stroke.width.is_finite() || !scale.is_finite() || scale == 0.0 {
        return None;
    }
    let tolerance = FLATNESS / scale;
    // Each arc of a very wide pen is thousands of segments, and a path has as
    // many joins as segments. Share a fixed total among them.
    let max_steps = (MAX_ARC_POINTS / path.verbs().len().max(1)).clamp(16, 1024);
    let mut group = Outline {
        max_steps,
        path: Path::new(),
        stroke,
        tolerance,
    };
    let dash = Dash::new(&stroke.dashes, stroke.dash_offset);
    let mut points = Vec::new();
    let mut start = Pt(0.0, 0.0);
    let mut last = start;
    let mut walked = false;
    let map = |p: Point| {
        let (x, y) = (f64::from(p.x), f64::from(p.y));
        (x.is_finite() && y.is_finite()).then_some(Pt(x, y))
    };
    for verb in path.verbs() {
        let depth = 18;
        match *verb {
            PathVerb::MoveTo(p) => {
                if walked {
                    group.contour(&points, false, dash.as_ref());
                }
                points.clear();
                start = map(p)?;
                last = start;
                walked = false;
                points.push(start.into());
            }
            PathVerb::LineTo(p) => {
                if points.is_empty() {
                    points.push(last.into());
                }
                last = map(p)?;
                add(&mut points, last.into());
                walked = true;
            }
            PathVerb::QuadTo(c, p) => {
                if points.is_empty() {
                    points.push(last.into());
                }
                let end = map(p)?;
                quad(last, map(c)?, end, tolerance, depth, &mut |at| {
                    add(
                        &mut points,
                        Vertex {
                            at,
                            smooth: at != end,
                        },
                    );
                });
                last = end;
                walked = true;
            }
            PathVerb::CubicTo(a, b, p) => {
                if points.is_empty() {
                    points.push(last.into());
                }
                let end = map(p)?;
                cubic([last, map(a)?, map(b)?, end], tolerance, depth, &mut |at| {
                    add(
                        &mut points,
                        Vertex {
                            at,
                            smooth: at != end,
                        },
                    );
                });
                last = end;
                walked = true;
            }
            PathVerb::Close => {
                if walked {
                    if points.len() > 1 && last == start {
                        points.pop();
                    }
                    group.contour(&points, true, dash.as_ref());
                }
                points.clear();
                last = start;
                walked = false;
            }
        }
    }
    if walked {
        group.contour(&points, false, dash.as_ref());
    }
    group.path.set_hard_edges(path.hard_edges());
    (!group.path.is_empty()).then_some(group.path)
}

fn add(points: &mut Vec<Vertex>, vertex: Vertex) {
    if points.last().is_none_or(|p| p.at != vertex.at) {
        points.push(vertex);
    }
}

/// Points all round joins and caps of one stroke share. Arcs of up to 1024
/// segments are exact for pens some twenty thousand pixels wide.
const MAX_ARC_POINTS: usize = 500_000;

struct Outline<'a> {
    max_steps: usize,
    path: Path,
    stroke: &'a Stroke,
    tolerance: f64,
}

impl Outline<'_> {
    fn contour(&mut self, points: &[Vertex], closed: bool, dash: Option<&Dash>) {
        if let Some(dash) = dash {
            for (piece, closed) in dash.cut(points, closed) {
                self.polyline(&piece, closed);
            }
        } else {
            self.polyline(points, closed);
        }
    }

    fn polyline(&mut self, points: &[Vertex], closed: bool) {
        let h = f64::from(self.stroke.width) * 0.5;
        let n = points.len();
        if n < 2 {
            if let Some(p) = points.first().filter(|_| !closed) {
                self.dot(p.at, h);
            }
            return;
        }

        let segments = if closed { n } else { n - 1 };
        let directions: Vec<_> = (0..segments)
            .map(|i| {
                let v = points[(i + 1) % n].at.minus(points[i].at);
                let len = v.0.hypot(v.1);
                (v.times(1.0 / len), len)
            })
            .collect();
        let direction = |i: usize| directions[i];

        // Walk one side forwards and the other backwards. At a concave
        // vertex the path can go through the center, leaving overlapping
        // segment quads with the same winding. That also handles radii
        // smaller than the pen and strokes doubling back on themselves.
        let mut sides = [Vec::new(), Vec::new()];
        for (index, side) in sides.iter_mut().enumerate() {
            let sign = if index == 0 { 1.0 } else { -1.0 };
            if !closed {
                let (d, _) = direction(0);
                let mut start = points[0].at.plus(d.normal().times(sign * h));
                if self.stroke.cap == LineCap::Square {
                    start = start.minus(d.times(h));
                }
                side.push(start);
            }
            let joints = if closed { 0..n } else { 1..n - 1 };
            for i in joints {
                let (prev, prev_len) = direction((i + segments - 1) % segments);
                let (next, next_len) = direction(i);
                let v = points[i];
                let dot = prev.dot(next).clamp(-1.0, 1.0);
                let cross = prev.cross(next);
                let a = prev.normal().times(sign * h);
                let b = next.normal().times(sign * h);
                let denominator = 1.0 + dot;
                let tip = || v.at.plus(a.plus(b).times(1.0 / denominator));
                if cross.abs() <= 1e-10 && dot >= 0.0 {
                    side.push(v.at.plus(a));
                } else if (cross >= 0.0) == (sign > 0.0) {
                    if denominator > 0.0
                        && h * cross.abs() <= 0.5 * denominator * prev_len.min(next_len)
                    {
                        side.push(tip());
                    } else {
                        side.extend([v.at.plus(a), v.at, v.at.plus(b)]);
                    }
                } else if v.smooth || self.stroke.join == LineJoin::Round {
                    side.push(v.at.plus(a));
                    if h * (1.0 - dot) > 3.9 * self.tolerance {
                        let angle = if cross == 0.0 { PI } else { cross.atan2(dot) };
                        arc(side, v.at, a, angle, self.tolerance, self.max_steps);
                    }
                    side.push(v.at.plus(b));
                } else if self.stroke.join == LineJoin::Miter
                    && denominator > 0.0
                    && (2.0 / denominator).sqrt() <= f64::from(self.stroke.miter_limit.max(1.0))
                {
                    side.push(tip());
                } else {
                    side.extend([v.at.plus(a), v.at.plus(b)]);
                }
            }
            if !closed {
                let (d, _) = direction(segments - 1);
                let mut end = points[n - 1].at.plus(d.normal().times(sign * h));
                if self.stroke.cap == LineCap::Square {
                    end = end.plus(d.times(h));
                }
                side.push(end);
            }
        }
        let [mut left, right] = sides;
        if closed {
            polygon(&mut self.path, left);
            polygon(&mut self.path, right.into_iter().rev());
        } else {
            if self.stroke.cap == LineCap::Round {
                let (d, _) = direction(segments - 1);
                arc(
                    &mut left,
                    points[n - 1].at,
                    d.normal().times(h),
                    -PI,
                    self.tolerance,
                    self.max_steps,
                );
            }
            left.extend(right.into_iter().rev());
            if self.stroke.cap == LineCap::Round {
                let (d, _) = direction(0);
                arc(
                    &mut left,
                    points[0].at,
                    d.normal().times(-h),
                    -PI,
                    self.tolerance,
                    self.max_steps,
                );
            }
            polygon(&mut self.path, left);
        }
    }

    fn dot(&mut self, p: Pt, h: f64) {
        match self.stroke.cap {
            LineCap::Butt => {}
            LineCap::Round => {
                let start = Pt(h, 0.0);
                let mut disk = vec![p.plus(start)];
                arc(&mut disk, p, start, -TAU, self.tolerance, self.max_steps);
                polygon(&mut self.path, disk);
            }
            LineCap::Square => {
                polygon(
                    &mut self.path,
                    [
                        p.plus(Pt(-h, -h)),
                        p.plus(Pt(-h, h)),
                        p.plus(Pt(h, h)),
                        p.plus(Pt(h, -h)),
                    ],
                );
            }
        }
    }
}

fn polygon(path: &mut Path, points: impl IntoIterator<Item = Pt>) {
    let mut points = points.into_iter();
    if let Some(start) = points.next() {
        path.move_to(start.point());
        for p in points {
            path.line_to(p.point());
        }
        path.close();
    }
}

/// Emits the interior points of a circular arc. Exact endpoints shared with
/// the adjoining sides are supplied by the caller.
fn arc(out: &mut Vec<Pt>, center: Pt, from: Pt, angle: f64, tolerance: f64, max_steps: usize) {
    let r = from.0.hypot(from.1);
    // Sagitta = r * (1 - cos(step/2)). This small-angle bound avoids acos
    // and cancellation when the pen is much larger than the error budget.
    let max_step = (8.0 * tolerance / r).sqrt().min(PI / 3.0);
    let steps = ((angle.abs() / max_step).ceil() as usize).clamp(1, max_steps);
    if steps > 1 {
        let (sin, cos) = (angle / steps as f64).sin_cos();
        let mut v = from;
        for _ in 1..steps {
            v = Pt(v.0 * cos - v.1 * sin, v.0 * sin + v.1 * cos);
            out.push(center.plus(v));
        }
    }
}

struct Dash {
    pattern: Vec<f64>,
    offset: f64,
}

impl Dash {
    fn new(pattern: &[f32], offset: f32) -> Option<Self> {
        if pattern.is_empty()
            || pattern.iter().any(|d| !d.is_finite() || *d < 0.0)
            || !offset.is_finite()
        {
            return None;
        }
        let mut pattern: Vec<f64> = pattern.iter().copied().map(f64::from).collect();
        if !pattern.len().is_multiple_of(2) {
            pattern.extend_from_within(..);
        }
        let period = pattern.iter().sum::<f64>();
        (period > 0.0).then(|| Self {
            pattern,
            offset: f64::from(offset).rem_euclid(period),
        })
    }

    fn cut(&self, points: &[Vertex], closed: bool) -> Vec<(Vec<Vertex>, bool)> {
        let Some(&first) = points.first() else {
            return Vec::new();
        };
        let mut phase = self.offset;
        let mut index = 0_usize;
        while phase > self.pattern[index] || (phase > 0.0 && phase == self.pattern[index]) {
            phase -= self.pattern[index];
            index = (index + 1) % self.pattern.len();
        }
        let mut remaining = self.pattern[index] - phase;
        let mut out = Vec::new();
        let mut piece = Vec::new();
        let mut a = first;
        if index.is_multiple_of(2) {
            piece.push(a);
        }
        let mut budget = 1_000_000;
        for &b in points.iter().skip(1).chain(closed.then_some(&first)) {
            let line = b.at.minus(a.at);
            let length = line.0.hypot(line.1);
            let mut used = 0.0;
            while length - used > remaining && budget > 0 {
                budget -= 1;
                used += remaining;
                let next = Vertex::from(a.at.plus(line.times(used / length)));
                if index.is_multiple_of(2) {
                    add(&mut piece, next);
                    out.push((std::mem::take(&mut piece), false));
                } else {
                    piece.push(next);
                }
                index = (index + 1) % self.pattern.len();
                remaining = self.pattern[index];
            }
            if budget == 0 {
                return Vec::new();
            }
            remaining -= length - used;
            if index.is_multiple_of(2) {
                add(&mut piece, b);
            }
            a = b;
        }
        if !piece.is_empty() {
            if closed && piece.last().is_some_and(|p| p.at == first.at) {
                if out.is_empty() {
                    piece.pop();
                    return vec![(piece, true)];
                } else if out[0].0.first().is_some_and(|p| p.at == first.at) {
                    piece.extend(out[0].0.drain(1..));
                    out[0].0 = piece;
                    return out;
                }
            }
            out.push((piece, false));
        }
        out
    }
}
