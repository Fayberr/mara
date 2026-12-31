//! Point-in-path hit testing and recognition of rectangular / rounded paths.

use crate::{FillRule, Path, PathVerb, Shape};
use mara_types::{Corners, Point, Rect};

const FLATNESS: f64 = 0.05;
const MAX_DEPTH: u8 = 16;
const SHAPE_EPS: f32 = 1e-3;
const K_CIRCLE: f32 = 0.552_284_8;
const K_SQUIRCLE: f32 = 0.909_057_1;

type Pt = (f64, f64);

fn pt(p: Point) -> Pt {
    (f64::from(p.x), f64::from(p.y))
}

fn near_line(p: Pt, a: Pt, b: Pt, tol: f64) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (x, y) = (p.0 - a.0, p.1 - a.1);
    let d2 = dx * dx + dy * dy;
    let tol2 = tol * tol;
    let dot = x * dx + y * dy;
    if dot <= 0.0 {
        x * x + y * y <= tol2
    } else if dot >= d2 {
        (x - dx).powi(2) + (y - dy).powi(2) <= tol2
    } else {
        (x * dy - y * dx).powi(2) <= d2 * tol2
    }
}

fn edge_winding(a: Pt, b: Pt, px: f64, py: f64, winding: &mut i32) {
    if (a.1 <= py && b.1 > py) || (b.1 <= py && a.1 > py) {
        let t = (py - a.1) / (b.1 - a.1);
        let x = a.0 + t * (b.0 - a.0);
        if x > px {
            *winding += if a.1 < b.1 { 1 } else { -1 };
        }
    }
}

fn quad_winding(a: Pt, b: Pt, c: Pt, px: f64, py: f64, depth: u8, winding: &mut i32) {
    let min_y = a.1.min(b.1).min(c.1);
    let max_y = a.1.max(b.1).max(c.1);
    if max_y <= py || min_y > py {
        return;
    }
    let max_x = a.0.max(b.0).max(c.0);
    if max_x <= px {
        return;
    }
    let min_x = a.0.min(b.0).min(c.0);
    if min_x > px || depth == 0 || near_line(b, a, c, FLATNESS) {
        edge_winding(a, c, px, py, winding);
        return;
    }
    let ab = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let bc = ((b.0 + c.0) * 0.5, (b.1 + c.1) * 0.5);
    let mid = ((ab.0 + bc.0) * 0.5, (ab.1 + bc.1) * 0.5);
    quad_winding(a, ab, mid, px, py, depth - 1, winding);
    quad_winding(mid, bc, c, px, py, depth - 1, winding);
}

fn cubic_winding([a, b, c, d]: [Pt; 4], (px, py): Pt, depth: u8, winding: &mut i32) {
    let min_y = a.1.min(b.1).min(c.1).min(d.1);
    let max_y = a.1.max(b.1).max(c.1).max(d.1);
    if max_y <= py || min_y > py {
        return;
    }
    let max_x = a.0.max(b.0).max(c.0).max(d.0);
    if max_x <= px {
        return;
    }
    let min_x = a.0.min(b.0).min(c.0).min(d.0);
    if min_x > px || depth == 0 || (near_line(b, a, d, FLATNESS) && near_line(c, a, d, FLATNESS)) {
        edge_winding(a, d, px, py, winding);
        return;
    }
    let ab = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let bc = ((b.0 + c.0) * 0.5, (b.1 + c.1) * 0.5);
    let cd = ((c.0 + d.0) * 0.5, (c.1 + d.1) * 0.5);
    let abc = ((ab.0 + bc.0) * 0.5, (ab.1 + bc.1) * 0.5);
    let bcd = ((bc.0 + cd.0) * 0.5, (bc.1 + cd.1) * 0.5);
    let mid = ((abc.0 + bcd.0) * 0.5, (abc.1 + bcd.1) * 0.5);
    cubic_winding([a, ab, abc, mid], (px, py), depth - 1, winding);
    cubic_winding([mid, bcd, cd, d], (px, py), depth - 1, winding);
}

pub(crate) fn contains(path: &Path, point: Point, rule: FillRule) -> bool {
    if !point.x.is_finite() || !point.y.is_finite() {
        return false;
    }
    let Some(bounds) = path.bounds() else {
        return false;
    };
    let (px, py) = pt(point);
    if px < f64::from(bounds.x)
        || px > f64::from(bounds.right())
        || py < f64::from(bounds.y)
        || py > f64::from(bounds.bottom())
    {
        return false;
    }

    let mut start: Pt = (0.0, 0.0);
    let mut current: Pt = (0.0, 0.0);
    let mut open = false;
    let mut winding = 0i32;

    for verb in path.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => {
                if open && current != start {
                    edge_winding(current, start, px, py, &mut winding);
                }
                start = pt(p);
                current = start;
                open = true;
            }
            PathVerb::LineTo(p) => {
                let next = pt(p);
                edge_winding(current, next, px, py, &mut winding);
                current = next;
                open = true;
            }
            PathVerb::QuadTo(c, p) => {
                let next = pt(p);
                quad_winding(current, pt(c), next, px, py, MAX_DEPTH, &mut winding);
                current = next;
                open = true;
            }
            PathVerb::CubicTo(c1, c2, p) => {
                let next = pt(p);
                cubic_winding(
                    [current, pt(c1), pt(c2), next],
                    (px, py),
                    MAX_DEPTH,
                    &mut winding,
                );
                current = next;
                open = true;
            }
            PathVerb::Close => {
                if open && current != start {
                    edge_winding(current, start, px, py, &mut winding);
                }
                current = start;
                open = false;
            }
        }
    }
    if open && current != start {
        edge_winding(current, start, px, py, &mut winding);
    }

    match rule {
        FillRule::NonZero => winding != 0,
        FillRule::EvenOdd => (winding & 1) != 0,
    }
}

fn approx(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn approx_pt(a: Point, b: Point, eps: f32) -> bool {
    approx(a.x, b.x, eps) && approx(a.y, b.y, eps)
}

#[derive(Clone, Copy)]
enum Seg {
    Line(Point, Point),
    Cubic(Point, Point, Point, Point),
}

/// Returns a matching `Shape` when `path` is a single closed axis-aligned
/// rectangle or rounded rectangle matching `Shape::to_path()` (CW or CCW).
pub(crate) fn as_shape(path: &Path) -> Option<Shape> {
    if path.hard_edges() {
        // A shape always has smooth edges.
        return None;
    }
    let verbs = path.verbs();
    if verbs.len() < 4 {
        return None;
    }
    let rect = path.bounds()?;
    if rect.is_empty()
        || !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.width.is_finite()
        || !rect.height.is_finite()
    {
        return None;
    }

    let mut segs = Vec::with_capacity(8);
    let mut start = None;
    let mut current = Point::ZERO;
    let mut closed = false;
    for (i, verb) in verbs.iter().enumerate() {
        match *verb {
            PathVerb::MoveTo(p) => {
                if i != 0 || closed {
                    return None;
                }
                start = Some(p);
                current = p;
            }
            PathVerb::LineTo(p) => {
                start?;
                if !approx_pt(current, p, SHAPE_EPS) {
                    segs.push(Seg::Line(current, p));
                }
                current = p;
            }
            PathVerb::QuadTo(..) => return None,
            PathVerb::CubicTo(c1, c2, p) => {
                start?;
                segs.push(Seg::Cubic(current, c1, c2, p));
                current = p;
            }
            PathVerb::Close => {
                let s = start?;
                if !approx_pt(current, s, SHAPE_EPS) {
                    segs.push(Seg::Line(current, s));
                }
                current = s;
                closed = true;
            }
        }
    }
    if !closed || segs.len() < 4 || segs.len() > 8 {
        return None;
    }

    if segs.iter().all(|s| matches!(s, Seg::Line(..))) {
        return recognize_rect(&segs, rect);
    }
    recognize_rounded(&segs, rect)
}

fn recognize_rect(segs: &[Seg], rect: Rect) -> Option<Shape> {
    if segs.len() != 4 {
        return None;
    }
    let (l, t, r, b) = (rect.x, rect.y, rect.right(), rect.bottom());
    let mut corners_seen = [false; 4];
    let mut prev_horiz = None;
    for seg in segs {
        let Seg::Line(a, c) = *seg else {
            return None;
        };
        let horiz = approx(a.y, c.y, SHAPE_EPS) && !approx(a.x, c.x, SHAPE_EPS);
        let vert = approx(a.x, c.x, SHAPE_EPS) && !approx(a.y, c.y, SHAPE_EPS);
        if horiz == vert {
            return None;
        }
        if prev_horiz == Some(horiz) {
            return None;
        }
        prev_horiz = Some(horiz);
        let idx = corner_index(a, l, t, r, b)?;
        if corners_seen[idx] {
            return None;
        }
        corners_seen[idx] = true;
    }
    corners_seen
        .iter()
        .all(|&seen| seen)
        .then_some(Shape::rect(rect))
}

fn corner_index(p: Point, l: f32, t: f32, r: f32, b: f32) -> Option<usize> {
    if approx(p.x, l, SHAPE_EPS) && approx(p.y, t, SHAPE_EPS) {
        Some(0)
    } else if approx(p.x, r, SHAPE_EPS) && approx(p.y, t, SHAPE_EPS) {
        Some(1)
    } else if approx(p.x, r, SHAPE_EPS) && approx(p.y, b, SHAPE_EPS) {
        Some(2)
    } else if approx(p.x, l, SHAPE_EPS) && approx(p.y, b, SHAPE_EPS) {
        Some(3)
    } else {
        None
    }
}

/// Identifies which side (0=top, 1=right, 2=bottom, 3=left) a point lies on.
fn on_edge(p: Point, rect: Rect) -> Option<u8> {
    if approx(p.y, rect.y, SHAPE_EPS) {
        Some(0)
    } else if approx(p.x, rect.right(), SHAPE_EPS) {
        Some(1)
    } else if approx(p.y, rect.bottom(), SHAPE_EPS) {
        Some(2)
    } else if approx(p.x, rect.x, SHAPE_EPS) {
        Some(3)
    } else {
        None
    }
}

fn line_edge(a: Point, b: Point, rect: Rect) -> Option<u8> {
    if approx(a.y, rect.y, SHAPE_EPS) && approx(b.y, rect.y, SHAPE_EPS) {
        Some(0)
    } else if approx(a.x, rect.right(), SHAPE_EPS) && approx(b.x, rect.right(), SHAPE_EPS) {
        Some(1)
    } else if approx(a.y, rect.bottom(), SHAPE_EPS) && approx(b.y, rect.bottom(), SHAPE_EPS) {
        Some(2)
    } else if approx(a.x, rect.x, SHAPE_EPS) && approx(b.x, rect.x, SHAPE_EPS) {
        Some(3)
    } else {
        None
    }
}

fn is_on_edge(p: Point, edge: u8, rect: Rect) -> bool {
    match edge {
        0 => approx(p.y, rect.y, SHAPE_EPS),
        1 => approx(p.x, rect.right(), SHAPE_EPS),
        2 => approx(p.y, rect.bottom(), SHAPE_EPS),
        _ => approx(p.x, rect.x, SHAPE_EPS),
    }
}

fn corner_of_edges(e1: u8, e2: u8, rect: Rect) -> Option<(usize, Point)> {
    let (l, t, r, b) = (rect.x, rect.y, rect.right(), rect.bottom());
    match (e1.min(e2), e1.max(e2)) {
        (0, 3) => Some((0, Point::new(l, t))),
        (0, 1) => Some((1, Point::new(r, t))),
        (1, 2) => Some((2, Point::new(r, b))),
        (2, 3) => Some((3, Point::new(l, b))),
        _ => None,
    }
}

fn recognize_rounded(segs: &[Seg], rect: Rect) -> Option<Shape> {
    let mut radii = [0.0f32; 4];
    let mut corner_seen = [false; 4];
    let mut smoothing: Option<f32> = None;
    let mut order = Vec::with_capacity(4);
    let mut edges_used = [false; 4];

    for i in 0..segs.len() {
        let prev_end = match segs[(i + segs.len() - 1) % segs.len()] {
            Seg::Line(_, e) | Seg::Cubic(_, _, _, e) => e,
        };
        let cur_start = match segs[i] {
            Seg::Line(s, _) | Seg::Cubic(s, _, _, _) => s,
        };
        if !approx_pt(prev_end, cur_start, SHAPE_EPS) {
            return None;
        }
        match segs[i] {
            Seg::Line(a, b) => {
                let edge = line_edge(a, b, rect)?;
                if edges_used[edge as usize] {
                    return None;
                }
                edges_used[edge as usize] = true;
                if let Seg::Line(_, _) = segs[(i + 1) % segs.len()] {
                    let (l, t, r, b_edge) = (rect.x, rect.y, rect.right(), rect.bottom());
                    let idx = corner_index(b, l, t, r, b_edge)?;
                    if corner_seen[idx] {
                        return None;
                    }
                    corner_seen[idx] = true;
                    order.push(idx);
                }
            }
            Seg::Cubic(p0, c1, c2, p3) => {
                let e0 = on_edge(p0, rect)?;
                let e3 = on_edge(p3, rect)?;
                let (idx, vertex) = corner_of_edges(e0, e3, rect)?;
                if corner_seen[idx] {
                    return None;
                }
                if !is_on_edge(c1, e0, rect) || !is_on_edge(c2, e3, rect) {
                    return None;
                }
                let r0 = (p0.x - vertex.x).abs() + (p0.y - vertex.y).abs();
                let r3 = (p3.x - vertex.x).abs() + (p3.y - vertex.y).abs();
                if r0 <= SHAPE_EPS || !approx(r0, r3, SHAPE_EPS) {
                    return None;
                }
                let d1 = (c1.x - vertex.x).abs() + (c1.y - vertex.y).abs();
                let d2 = (c2.x - vertex.x).abs() + (c2.y - vertex.y).abs();
                let k1 = 1.0 - d1 / r0;
                let k2 = 1.0 - d2 / r0;
                if (k1 - k2).abs() > 3e-3 {
                    return None;
                }
                let k = (k1 + k2) * 0.5;
                if k < K_CIRCLE - 3e-3 || k > K_SQUIRCLE + 3e-3 {
                    return None;
                }
                let s = ((k - K_CIRCLE) / (K_SQUIRCLE - K_CIRCLE)).clamp(0.0, 1.0);
                if let Some(prev) = smoothing {
                    if (prev - s).abs() > 0.01 {
                        return None;
                    }
                } else {
                    smoothing = Some(s);
                }
                radii[idx] = (r0 + r3) * 0.5;
                corner_seen[idx] = true;
                order.push(idx);
            }
        }
    }

    if !corner_seen.iter().all(|&seen| seen) || order.len() != 4 {
        return None;
    }

    // Corners must proceed strictly CW (+1 mod 4) or strictly CCW (+3 mod 4).
    let step = (order[1] + 4 - order[0]) % 4;
    if step != 1 && step != 3 {
        return None;
    }
    for pair in order.windows(2) {
        if (pair[1] + 4 - pair[0]) % 4 != step {
            return None;
        }
    }

    let corners = Corners::new(radii[0], radii[1], radii[2], radii[3]);
    let s = smoothing.unwrap_or(0.0);
    let s = if s < 0.005 { 0.0 } else { s };
    let candidate = Shape::new(rect, corners, s);
    let norm = candidate.normalized_radii();
    if !approx(norm.top_left, corners.top_left, SHAPE_EPS * 2.0)
        || !approx(norm.top_right, corners.top_right, SHAPE_EPS * 2.0)
        || !approx(norm.bottom_right, corners.bottom_right, SHAPE_EPS * 2.0)
        || !approx(norm.bottom_left, corners.bottom_left, SHAPE_EPS * 2.0)
    {
        return None;
    }
    Some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_path(l: f32, t: f32, r: f32, b: f32) -> Path {
        let mut p = Path::new();
        p.move_to(Point::new(l, t))
            .line_to(Point::new(r, t))
            .line_to(Point::new(r, b))
            .line_to(Point::new(l, b))
            .close();
        p
    }

    #[test]
    fn contains_respects_fill_rules_and_holes() {
        let mut donut = rect_path(0.0, 0.0, 100.0, 100.0);
        // Same winding (CW) inner square: hole only under EvenOdd.
        donut
            .move_to(Point::new(25.0, 25.0))
            .line_to(Point::new(75.0, 25.0))
            .line_to(Point::new(75.0, 75.0))
            .line_to(Point::new(25.0, 75.0))
            .close();

        assert!(donut.contains(Point::new(10.0, 10.0), FillRule::EvenOdd));
        assert!(!donut.contains(Point::new(50.0, 50.0), FillRule::EvenOdd));
        assert!(donut.contains(Point::new(50.0, 50.0), FillRule::NonZero));
        assert!(!donut.contains(Point::new(-1.0, 50.0), FillRule::EvenOdd));

        // Opposite winding (CCW) inner square: hole under both rules.
        let mut nz_hole = rect_path(0.0, 0.0, 100.0, 100.0);
        nz_hole
            .move_to(Point::new(25.0, 25.0))
            .line_to(Point::new(25.0, 75.0))
            .line_to(Point::new(75.0, 75.0))
            .line_to(Point::new(75.0, 25.0))
            .close();
        assert!(!nz_hole.contains(Point::new(50.0, 50.0), FillRule::NonZero));
        assert!(nz_hole.contains(Point::new(10.0, 50.0), FillRule::NonZero));
    }

    #[test]
    fn contains_handles_curves_and_vertex_rays() {
        let circle = Path::circle(Point::new(50.0, 50.0), 40.0);
        assert!(circle.contains(Point::new(50.0, 50.0), FillRule::NonZero));
        assert!(circle.contains(Point::new(89.0, 50.0), FillRule::NonZero));
        assert!(!circle.contains(Point::new(91.0, 50.0), FillRule::NonZero));
        assert!(!circle.contains(Point::new(15.0, 15.0), FillRule::NonZero));

        // Horizontal ray passes right through diamond vertices at y = 50.
        let mut diamond = Path::new();
        diamond
            .move_to(Point::new(50.0, 0.0))
            .line_to(Point::new(100.0, 50.0))
            .line_to(Point::new(50.0, 100.0))
            .line_to(Point::new(0.0, 50.0))
            .close();
        assert!(diamond.contains(Point::new(50.0, 50.0), FillRule::NonZero));
        assert!(diamond.contains(Point::new(50.0, 50.0), FillRule::EvenOdd));
        assert!(!diamond.contains(Point::new(5.0, 5.0), FillRule::NonZero));
    }

    #[test]
    fn as_shape_recognizes_rects_rounds_circles_and_rejects_others() {
        let r = Rect::new(10.0, 20.0, 80.0, 60.0);
        assert_eq!(Path::rect(r).as_shape(), Some(Shape::rect(r)));

        // CCW rectangle
        let mut ccw = Path::new();
        ccw.move_to(Point::new(10.0, 20.0))
            .line_to(Point::new(10.0, 80.0))
            .line_to(Point::new(90.0, 80.0))
            .line_to(Point::new(90.0, 20.0))
            .close();
        assert_eq!(ccw.as_shape(), Some(Shape::rect(r)));

        // Explicit closing segment back to start
        let mut explicit = rect_path(10.0, 20.0, 90.0, 80.0);
        explicit.close();
        assert_eq!(explicit.as_shape(), Some(Shape::rect(r)));

        // Circle
        let circle = Path::circle(Point::new(50.0, 50.0), 25.0);
        let recognized = circle.as_shape().expect("circle recognized");
        assert_eq!(recognized.rect, Rect::new(25.0, 25.0, 50.0, 50.0));
        assert_eq!(recognized.radii, Corners::from(25.0));
        assert_eq!(recognized.smoothing, 0.0);

        // Rounded rect with distinct corners (including sharp 0)
        let mixed = Shape::rounded(r, Corners::new(12.0, 0.0, 20.0, 6.0));
        let recognized = mixed.to_path().as_shape().expect("mixed rounded");
        assert_eq!(recognized.rect, r);
        assert_eq!(recognized.radii, mixed.radii);
        assert_eq!(recognized.smoothing, 0.0);

        // Squircle
        let squircle = Shape::new(r, Corners::from(16.0), 0.75);
        let recognized = squircle.to_path().as_shape().expect("squircle");
        assert!((recognized.smoothing - 0.75).abs() < 0.01);

        // Reject ellipse (rx != ry)
        let rx = 40.0;
        let ry = 20.0;
        let (kx, ky) = (rx * K_CIRCLE, ry * K_CIRCLE);
        let mut ellipse = Path::new();
        ellipse
            .move_to(Point::new(50.0, 30.0))
            .cubic_to(
                Point::new(50.0 + kx, 30.0),
                Point::new(90.0, 50.0 - ky),
                Point::new(90.0, 50.0),
            )
            .cubic_to(
                Point::new(90.0, 50.0 + ky),
                Point::new(50.0 + kx, 70.0),
                Point::new(50.0, 70.0),
            )
            .cubic_to(
                Point::new(50.0 - kx, 70.0),
                Point::new(10.0, 50.0 + ky),
                Point::new(10.0, 50.0),
            )
            .cubic_to(
                Point::new(10.0, 50.0 - ky),
                Point::new(50.0 - kx, 30.0),
                Point::new(50.0, 30.0),
            )
            .close();
        assert_eq!(ellipse.as_shape(), None);

        // Reject multi-subpath hole
        let mut hole = Path::rect(r);
        hole.move_to(Point::new(20.0, 30.0))
            .line_to(Point::new(40.0, 30.0))
            .line_to(Point::new(40.0, 50.0))
            .close();
        assert_eq!(hole.as_shape(), None);

        // Reject triangle
        let mut tri = Path::new();
        tri.move_to(Point::new(0.0, 0.0))
            .line_to(Point::new(100.0, 0.0))
            .line_to(Point::new(50.0, 100.0))
            .close();
        assert_eq!(tri.as_shape(), None);
    }
}
