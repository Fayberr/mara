//! Pixel coverage of convex boxes with circular, elliptical or cubic corners.

use crate::shape::{Round, half_plane};
use mara_types::{Affine, Point};
use std::mem::MaybeUninit;
use std::sync::OnceLock;

/// Clips the device pixel by the box sides and the relevant pieces of its
/// corner arcs. Keeping the polygon in pixel coordinates avoids cancellation
/// in the area sum when a small feature is far from the origin.
pub(crate) fn cover(round: Round, p: Point, inverse: Affine) -> f32 {
    clipped(round, p, inverse, None)
}

pub(crate) fn intersection(a: Round, b: Round, p: Point, inverse: Affine) -> f32 {
    let mut pixel = Pixel::new();
    clipped(a, p, inverse, Some(&mut pixel));
    clipped(b, p, inverse, Some(&mut pixel))
}

/// Partitions a border by the normalized distance to each box side. Each
/// sector clips the same pixel before the inner contour is subtracted.
pub(crate) fn border_sectors(
    outer: Round,
    inner: Round,
    p: Point,
    inverse: Affine,
    widths: [f32; 4],
) -> [f32; 4] {
    let r = outer.rect;
    let [a, b, c, d, _, _] = inverse.0.map(f64::from);
    let xy = [(b, d), (-a, -c), (-b, -d), (a, c)];
    let dist = [p.y - r.y, r.right() - p.x, r.bottom() - p.y, p.x - r.x];
    let sides: [Option<Plane>; 4] = std::array::from_fn(|i| {
        let w = f64::from(widths[i]);
        (w > 0.0).then(|| Plane(xy[i].0 / w, xy[i].1 / w, f64::from(dist[i]) / w))
    });
    let best = sides
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.as_ref().map(|s| (i, s)))
        .min_by(|(_, a), (_, b)| a.2.total_cmp(&b.2));
    if let Some((i, best)) = best
        && sides
            .iter()
            .flatten()
            .all(|other| best.before(other).range().1 <= 0.0)
    {
        let mut weights = [0.0; 4];
        weights[i] = 1.0;
        return weights;
    }
    let mut pixel = Pixel::new();
    clipped(outer, p, inverse, Some(&mut pixel));
    let mut middle = pixel.clone();
    clipped(inner, p, inverse, Some(&mut middle));
    std::array::from_fn(|i| {
        let Some(side) = &sides[i] else { return 0.0 };
        let mut outer = pixel.clone();
        let mut inner = middle.clone();
        for (j, other) in sides.iter().enumerate() {
            if let Some(other) = other.as_ref().filter(|_| i != j) {
                let plane = side.before(other);
                let (lo, hi) = plane.range();
                if lo >= 0.0 && hi > 0.0 {
                    return 0.0;
                }
                if hi > 0.0 {
                    outer.clip(plane);
                    inner.clip(plane);
                }
            }
        }
        (outer.area() - inner.area()).max(0.0)
    })
}

fn clipped(round: Round, p: Point, inverse: Affine, clip: Option<&mut Pixel>) -> f32 {
    let r = round.rect;
    let [a, b, c, d, _, _] = inverse.0;
    let hx = (a.abs() + c.abs()) * 0.5;
    let hy = (b.abs() + d.abs()) * 0.5;
    let distances = [r.y - p.y, p.x - r.right(), p.y - r.bottom(), r.x - p.x];
    let reaches = [hy, hx, hy, hx];
    if r.is_empty()
        || distances
            .iter()
            .zip(reaches)
            .any(|(&distance, reach)| distance >= reach)
    {
        if let Some(pixel) = clip {
            pixel.points_mut().clear();
        }
        return 0.0;
    }
    let use_side = std::array::from_fn::<_, 4, _>(|i| distances[i] > -reaches[i]);
    let vertices = [
        (r.x, r.y),
        (r.right(), r.y),
        (r.right(), r.bottom()),
        (r.x, r.bottom()),
    ];
    let signs = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let rounding = round.smoothing();
    let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * f64::from(rounding);
    let mut corners = [None; 4];
    for i in 0..4 {
        let (rx, ry) = (round.rx[i], round.ry[i]);
        if rx <= 0.0 || ry <= 0.0 {
            continue;
        }
        let (sx, sy) = signs[i];
        let (ex, ey) = vertices[i];
        let x = sx * (p.x - ex) + rx;
        let y = sy * (p.y - ey) + ry;
        let (ix, iy) = (
            f64::from((x - hx).max(0.0)) / f64::from(rx),
            f64::from((y - hy).max(0.0)) / f64::from(ry),
        );
        // Reject pixels strictly outside the corner curve before clipping.
        let outside = if rounding == 0.0 {
            ix * ix + iy * iy > 1.0 + 1e-6
        } else {
            ix > 1.0 + 1e-6 || iy > 1.0 + 1e-6 || ix + iy > 1.0 + k + 1e-6
        };
        if outside {
            if let Some(pixel) = clip {
                pixel.points_mut().clear();
            }
            return 0.0;
        }
        let (mx, my) = ((x + hx) / rx, (y + hy) / ry);
        if mx > 0.0 && my > 0.0 && mx * mx + my * my > 1.0 {
            corners[i] = Some((rx, ry, x, y, sx, sy));
        }
    }

    if clip.is_none() && corners.iter().all(Option::is_none) {
        if inverse.0[1] == 0.0 && inverse.0[2] == 0.0 {
            let axis = |span: f32, lo: f32, hi: f32, reach: f32| {
                (span - (reach + lo).max(0.0) - (reach + hi).max(0.0)) / span
            };
            return axis(2.0 * hx, distances[3], distances[1], hx)
                * axis(2.0 * hy, distances[0], distances[2], hy);
        }
        let mut sides = use_side
            .into_iter()
            .enumerate()
            .filter(|(_, inside)| *inside);
        let Some((side, _)) = sides.next() else {
            return 1.0;
        };
        if sides.next().is_none() {
            let (x, y) = if side % 2 == 0 { (b, d) } else { (a, c) };
            return half_plane(distances[side], x.abs(), y.abs());
        }
    }

    let mut local;
    let pixel = if let Some(pixel) = clip {
        pixel
    } else {
        local = Pixel::new();
        &mut local
    };
    let [a, b, c, d] = [a, b, c, d].map(f64::from);
    let normals = [(-b, -d), (a, c), (b, d), (-a, -c)];
    for i in 0..4 {
        if use_side[i] {
            let (nx, ny) = normals[i];
            pixel.clip(Plane(nx, ny, f64::from(distances[i])));
        }
    }
    for corner in corners.into_iter().flatten() {
        let (rx, ry, x, y, sx, sy) = corner;
        let [rx, ry, x, y, sx, sy] = [rx, ry, x, y, sx, sy].map(f64::from);
        let axis = |t: f64| 1.0 + ((3.0 * k - 3.0) + (2.0 - 3.0 * k) * t) * t * t;
        let sample = |t: f64| {
            if rounding == 0.0 {
                let (s, c) = quarter_turn(t);
                (rx * c, ry * s)
            } else {
                (rx * axis(t), ry * axis(1.0 - t))
            }
        };
        let plane = |(ax, ay): (f64, f64), (bx, by): (f64, f64)| {
            let (nx, ny) = (by - ay, ax - bx);
            Plane(
                sx * nx * a + sy * ny * b,
                sx * nx * c + sy * ny * d,
                nx * (x - ax) + ny * (y - ay),
            )
        };
        curve(
            pixel,
            [0.0, 1.0],
            [(rx, 0.0), (0.0, ry)],
            &sample,
            &plane,
            17,
        );
    }
    pixel.area()
}

/// Sine and cosine of `t` quarter turns. [`curve`] halves the arc again and
/// again, so nearly all its places are among a few that every circle shares.
fn quarter_turn(t: f64) -> (f64, f64) {
    const STEPS: usize = 256;
    static TABLE: OnceLock<Vec<(f64, f64)>> = OnceLock::new();
    let exact = |t: f64| (t * std::f64::consts::FRAC_PI_2).sin_cos();
    let at = t * STEPS as f64;
    if at.fract() != 0.0 {
        return exact(t);
    }
    let table = TABLE.get_or_init(|| {
        (0..=STEPS)
            .map(|i| exact(i as f64 / STEPS as f64))
            .collect()
    });
    table.get(at as usize).copied().unwrap_or_else(|| exact(t))
}

type Pt = (f64, f64);

fn curve(
    pixel: &mut Pixel,
    [t0, t1]: [f64; 2],
    [a, b]: [Pt; 2],
    sample: &impl Fn(f64) -> Pt,
    plane: &impl Fn(Pt, Pt) -> Plane,
    depth: u8,
) {
    let chord = plane(a, b);
    if pixel.points().iter().all(|&p| chord.at(p) <= 0.0) {
        return;
    }
    let t = (t0 + t1) * 0.5;
    let m = sample(t);
    let bulge = ((b.1 - a.1) * (m.0 - a.0) + (a.0 - b.0) * (m.1 - a.1)).abs();
    let length = (chord.0 * chord.0 + chord.1 * chord.1).sqrt();
    if depth == 0 || bulge <= 0.003 * length {
        pixel.clip(chord);
    } else {
        curve(pixel, [t0, t], [a, m], sample, plane, depth - 1);
        curve(pixel, [t, t1], [m, b], sample, plane, depth - 1);
    }
}

#[derive(Clone, Copy)]
struct Plane(f64, f64, f64);

impl Plane {
    fn before(&self, other: &Self) -> Self {
        Self(self.0 - other.0, self.1 - other.1, self.2 - other.2)
    }

    fn range(self) -> (f64, f64) {
        let reach = (self.0.abs() + self.1.abs()) * 0.5;
        (self.2 - reach, self.2 + reach)
    }

    fn at(&self, (x, y): Pt) -> f64 {
        self.0 * x + self.1 * y + self.2
    }
}

// A clipped display pixel has only a handful of vertices in ordinary cases.
// Keep those on the stack, while retaining a fallback for unusually many
// short arc segments inside one pixel.
struct Polygon {
    inline: [MaybeUninit<Pt>; 48],
    overflow: Vec<Pt>,
    len: usize,
}

impl Polygon {
    fn new() -> Self {
        Self {
            inline: [MaybeUninit::uninit(); 48],
            overflow: Vec::new(),
            len: 0,
        }
    }

    fn clear(&mut self) {
        self.len = 0;
        self.overflow.clear();
    }

    fn push(&mut self, p: Pt) {
        if self.len < self.inline.len() {
            self.inline[self.len].write(p);
        } else {
            if self.len == self.inline.len() {
                let inline = &self.inline;
                // SAFETY: push initialized all inline slots before the first overflow.
                let initialized = unsafe {
                    std::slice::from_raw_parts(inline.as_ptr().cast::<Pt>(), inline.len())
                };
                self.overflow.extend_from_slice(initialized);
            }
            self.overflow.push(p);
        }
        self.len += 1;
    }

    fn as_slice(&self) -> &[Pt] {
        if self.len <= self.inline.len() {
            // SAFETY: successful pushes initialize exactly the prefix tracked by len.
            unsafe { std::slice::from_raw_parts(self.inline.as_ptr().cast::<Pt>(), self.len) }
        } else {
            &self.overflow
        }
    }
}

impl Clone for Polygon {
    fn clone(&self) -> Self {
        let mut copy = Self::new();
        for &p in self.as_slice() {
            copy.push(p);
        }
        copy
    }
}

struct Pixel {
    buffers: [Polygon; 2],
    active: usize,
}

impl Clone for Pixel {
    fn clone(&self) -> Self {
        Self {
            buffers: [self.buffers[self.active].clone(), Polygon::new()],
            active: 0,
        }
    }
}

impl Pixel {
    fn new() -> Self {
        let mut points = Polygon::new();
        for p in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
            points.push(p);
        }
        Self {
            buffers: [points, Polygon::new()],
            active: 0,
        }
    }

    fn points_mut(&mut self) -> &mut Polygon {
        &mut self.buffers[self.active]
    }

    fn points(&self) -> &[Pt] {
        self.buffers[self.active].as_slice()
    }

    fn clip(&mut self, plane: Plane) {
        let [a, b] = self.buffers.each_mut();
        let (points, scratch) = if self.active == 0 { (a, b) } else { (b, a) };
        let Some(&last) = points.as_slice().last() else {
            return;
        };
        let mut a = last;
        let mut da = plane.at(a);
        scratch.clear();
        for &b in points.as_slice() {
            let db = plane.at(b);
            if (da <= 0.0) != (db <= 0.0) {
                let t = da / (da - db);
                scratch.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
            if db <= 0.0 {
                scratch.push(b);
            }
            a = b;
            da = db;
        }
        self.active ^= 1;
    }

    fn area(&self) -> f32 {
        let Some(&last) = self.points().last() else {
            return 0.0;
        };
        let mut a = last;
        let mut area = 0.0;
        for &b in self.points() {
            area += a.0 * b.1 - a.1 * b.0;
            a = b;
        }
        (area * 0.5).clamp(0.0, 1.0) as f32
    }
}
