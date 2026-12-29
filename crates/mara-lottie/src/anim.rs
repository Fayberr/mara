//! Animated Lottie properties and cubic-bezier easing solver.

use mara_types::{Color, Point};

/// Types that interpolate linearly between keyframes.
pub(crate) trait Lerp: Clone {
    fn lerp(&self, other: &Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl Lerp for Point {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Point::new(self.x.lerp(&other.x, t), self.y.lerp(&other.y, t))
    }
}

impl Lerp for Color {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Color::new(
            self.r.lerp(&other.r, t),
            self.g.lerp(&other.g, t),
            self.b.lerp(&other.b, t),
            self.a.lerp(&other.a, t),
        )
    }
}

impl Lerp for Vec<f32> {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        let len = self.len().min(other.len());
        (0..len).map(|i| self[i].lerp(&other[i], t)).collect()
    }
}

/// Bezier vertex path (Lottie `ks` shape data).
#[derive(Clone, Debug, Default)]
pub(crate) struct BezierShape {
    pub(crate) closed: bool,
    pub(crate) vertices: Vec<Point>,
    /// Relative incoming tangents.
    pub(crate) in_tangents: Vec<Point>,
    /// Relative outgoing tangents.
    pub(crate) out_tangents: Vec<Point>,
}

impl Lerp for BezierShape {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        let n = self.vertices.len().min(other.vertices.len());
        if n == 0 {
            return self.clone();
        }
        let lerp_pt = |a: &[Point], b: &[Point], i: usize| -> Point {
            let pa = a.get(i).copied().unwrap_or(Point::ZERO);
            let pb = b.get(i).copied().unwrap_or(Point::ZERO);
            pa.lerp(&pb, t)
        };
        Self {
            closed: self.closed,
            vertices: (0..n)
                .map(|i| self.vertices[i].lerp(&other.vertices[i], t))
                .collect(),
            in_tangents: (0..n)
                .map(|i| lerp_pt(&self.in_tangents, &other.in_tangents, i))
                .collect(),
            out_tangents: (0..n)
                .map(|i| lerp_pt(&self.out_tangents, &other.out_tangents, i))
                .collect(),
        }
    }
}

/// One keyframe with optional cubic-bezier easing curve (`out` to `in` tangent).
#[derive(Clone, Debug)]
pub(crate) struct Keyframe<T> {
    pub(crate) time: f32,
    pub(crate) start: T,
    pub(crate) end: Option<T>,
    pub(crate) hold: bool,
    /// Outgoing control point `(ox, oy)` in normalized 0..1.
    pub(crate) out_ease: (f32, f32),
    /// Incoming control point `(ix, iy)` in normalized 0..1.
    pub(crate) in_ease: (f32, f32),
}

/// Static or keyframed Lottie property.
#[derive(Clone, Debug)]
pub(crate) enum Prop<T> {
    Static(T),
    Animated(Vec<Keyframe<T>>),
}

impl<T: Lerp> Prop<T> {
    pub(crate) fn eval(&self, frame: f32) -> T {
        match self {
            Self::Static(v) => v.clone(),
            Self::Animated(keys) => {
                let first = &keys[0];
                if frame <= first.time || keys.len() == 1 {
                    return first.start.clone();
                }
                // Keys are sorted by time, so the segment is found without
                // walking all of them on every frame.
                let next = keys.partition_point(|k| k.time <= frame).max(1);
                if let Some(b) = keys.get(next) {
                    let a = &keys[next - 1];
                    if a.hold {
                        return a.start.clone();
                    }
                    let span = (b.time - a.time).max(1e-6);
                    let linear_t = ((frame - a.time) / span).clamp(0.0, 1.0);
                    let eased = solve_cubic_bezier(
                        linear_t,
                        a.out_ease.0,
                        a.out_ease.1,
                        a.in_ease.0,
                        a.in_ease.1,
                    );
                    let end = a.end.as_ref().unwrap_or(&b.start);
                    return a.start.lerp(end, eased);
                }
                let last = &keys[keys.len() - 1];
                last.end.clone().unwrap_or_else(|| last.start.clone())
            }
        }
    }
}

/// Evaluates CSS/Lottie cubic-bezier easing `(x1, y1, x2, y2)` at normalized time `x`.
pub(crate) fn solve_cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if (x1 - y1).abs() < 1e-5 && (x2 - y2).abs() < 1e-5 {
        return x;
    }
    let sample = |t: f32, p1: f32, p2: f32| -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
    };
    let deriv = |t: f32, p1: f32, p2: f32| -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * p1 + 6.0 * u * t * (p2 - p1) + 3.0 * t * t * (1.0 - p2)
    };
    let mut t = x;
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..8 {
        let cx = sample(t, x1, x2) - x;
        if cx.abs() < 1e-5 {
            return sample(t, y1, y2);
        }
        if cx < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        let d = deriv(t, x1, x2);
        if d.abs() < 1e-5 {
            break;
        }
        let next = t - cx / d;
        t = if next > lo && next < hi {
            next
        } else {
            (lo + hi) * 0.5
        };
    }
    for _ in 0..12 {
        let mid = (lo + hi) * 0.5;
        let cx = sample(mid, x1, x2);
        if (cx - x).abs() < 1e-5 {
            return sample(mid, y1, y2);
        }
        if cx < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    sample((lo + hi) * 0.5, y1, y2)
}
