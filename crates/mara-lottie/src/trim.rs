//! Path trimming using De Casteljau cubic-bezier subdivision.

use mara_scene::{Path, PathVerb};
use mara_types::Point;

#[derive(Clone, Copy)]
enum Seg {
    Line(Point, Point),
    Cubic(Point, Point, Point, Point),
}

impl Seg {
    fn split(self, t: f32) -> (Self, Self) {
        let lerp = |a: Point, b: Point| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        match self {
            Self::Line(p0, p1) => {
                let m = lerp(p0, p1);
                (Self::Line(p0, m), Self::Line(m, p1))
            }
            Self::Cubic(p0, p1, p2, p3) => {
                let p01 = lerp(p0, p1);
                let p12 = lerp(p1, p2);
                let p23 = lerp(p2, p3);
                let p012 = lerp(p01, p12);
                let p123 = lerp(p12, p23);
                let m = lerp(p012, p123);
                (Self::Cubic(p0, p01, p012, m), Self::Cubic(m, p123, p23, p3))
            }
        }
    }

    fn eval(self, t: f32) -> Point {
        match self {
            Self::Line(p0, p1) => Point::new(p0.x + (p1.x - p0.x) * t, p0.y + (p1.y - p0.y) * t),
            Self::Cubic(p0, p1, p2, p3) => {
                let u = 1.0 - t;
                let x = u * u * u * p0.x
                    + 3.0 * u * u * t * p1.x
                    + 3.0 * u * t * t * p2.x
                    + t * t * t * p3.x;
                let y = u * u * u * p0.y
                    + 3.0 * u * u * t * p1.y
                    + 3.0 * u * t * t * p2.y
                    + t * t * t * p3.y;
                Point::new(x, y)
            }
        }
    }

    fn length(self) -> f32 {
        match self {
            Self::Line(a, b) => (b.x - a.x).hypot(b.y - a.y),
            Self::Cubic(_, _, _, _) => {
                let mut total = 0.0f32;
                let mut prev = self.eval(0.0);
                for i in 1..=16 {
                    let pt = self.eval(i as f32 / 16.0);
                    total += (pt.x - prev.x).hypot(pt.y - prev.y);
                    prev = pt;
                }
                total
            }
        }
    }

    fn start(self) -> Point {
        match self {
            Self::Line(a, _) | Self::Cubic(a, _, _, _) => a,
        }
    }

    fn push_to(self, out: &mut Path) {
        match self {
            Self::Line(_, b) => {
                out.line_to(b);
            }
            Self::Cubic(_, p1, p2, p3) => {
                out.cubic_to(p1, p2, p3);
            }
        }
    }
}

/// Trims `path` to normalized `[start, end]` with cyclic `offset` (in `0.0..1.0`).
pub(crate) fn trim_path(path: &Path, start: f32, end: f32, offset: f32) -> Path {
    let mut s = start.min(end).clamp(0.0, 1.0);
    let mut e = start.max(end).clamp(0.0, 1.0);
    if (e - s) >= 0.9999 {
        return path.clone();
    }
    if (e - s) <= 1e-5 {
        return Path::new();
    }
    let off = offset.rem_euclid(1.0);
    s += off;
    e += off;

    let mut ranges = Vec::with_capacity(2);
    if e > 1.0 {
        if s < 1.0 {
            ranges.push((s, 1.0));
            ranges.push((0.0, e - 1.0));
        } else {
            ranges.push((s - 1.0, e - 1.0));
        }
    } else {
        ranges.push((s, e));
    }

    let mut segs = Vec::new();
    let mut cur = Point::ZERO;
    let mut sub_start = Point::ZERO;
    for verb in path.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => {
                cur = p;
                sub_start = p;
            }
            PathVerb::LineTo(p) => {
                segs.push(Seg::Line(cur, p));
                cur = p;
            }
            PathVerb::QuadTo(c, p) => {
                // Elevate quadratic to cubic for uniform De Casteljau subdivision.
                let c1 = Point::new(
                    cur.x + (c.x - cur.x) * (2.0 / 3.0),
                    cur.y + (c.y - cur.y) * (2.0 / 3.0),
                );
                let c2 = Point::new(
                    p.x + (c.x - p.x) * (2.0 / 3.0),
                    p.y + (c.y - p.y) * (2.0 / 3.0),
                );
                segs.push(Seg::Cubic(cur, c1, c2, p));
                cur = p;
            }
            PathVerb::CubicTo(c1, c2, p) => {
                segs.push(Seg::Cubic(cur, c1, c2, p));
                cur = p;
            }
            PathVerb::Close => {
                if (sub_start.x - cur.x).hypot(sub_start.y - cur.y) > 1e-4 {
                    segs.push(Seg::Line(cur, sub_start));
                    cur = sub_start;
                }
            }
        }
    }

    let lens: Vec<f32> = segs.iter().map(|seg| seg.length()).collect();
    let total: f32 = lens.iter().sum();
    if total <= 1e-5 {
        return Path::new();
    }

    let mut out = Path::new();
    for (rs, re) in ranges {
        let target_lo = rs * total;
        let target_hi = re * total;
        let mut acc = 0.0f32;
        let mut pen_down = false;
        for (&seg, &len) in segs.iter().zip(lens.iter()) {
            let next_acc = acc + len;
            if next_acc <= target_lo || acc >= target_hi || len <= 1e-6 {
                acc = next_acc;
                continue;
            }
            let t0 = ((target_lo - acc) / len).clamp(0.0, 1.0);
            let t1 = ((target_hi - acc) / len).clamp(0.0, 1.0);
            let sub = if t0 <= 1e-5 && t1 >= 1.0 - 1e-5 {
                seg
            } else if t0 <= 1e-5 {
                seg.split(t1).0
            } else if t1 >= 1.0 - 1e-5 {
                seg.split(t0).1
            } else {
                let (_, tail) = seg.split(t0);
                let rel = ((t1 - t0) / (1.0 - t0)).clamp(0.0, 1.0);
                tail.split(rel).0
            };
            if !pen_down {
                out.move_to(sub.start());
                pen_down = true;
            }
            sub.push_to(&mut out);
            acc = next_acc;
        }
    }
    out
}
