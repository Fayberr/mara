//! An independent, brute-force answer to "how much of this pixel is covered".
//!
//! It shares no code with the renderer: curves are cut into hundreds of pieces,
//! strokes are built as a union of simple polygons, and each pixel row is
//! sampled by 256 horizontal lines with exact spans along x.

use mara_scene::{Path, PathVerb, Shape};
use mara_types::Affine;

pub type Pt = (f64, f64);
pub type Contour = Vec<Pt>;

/// Sample lines per pixel row. The spec asks for at least 32; 256 keeps the
/// reference's own error near 0.2%, well below the limits it checks.
const LINES: usize = 256;
const PIECES: usize = 192;

/// Coverage of `contours` on a `w` by `h` pixel grid.
pub fn cover(w: usize, h: usize, contours: &[Contour], even_odd: bool) -> Vec<f64> {
    let mut rows: Vec<Vec<(Pt, Pt)>> = vec![Vec::new(); h];
    for c in contours {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if a.1 == b.1 {
                continue;
            }
            let first = a.1.min(b.1).floor().max(0.0) as usize;
            let last = (a.1.max(b.1).ceil().max(0.0) as usize).min(h);
            for row in rows.iter_mut().take(last).skip(first) {
                row.push((a, b));
            }
        }
    }
    let mut out = vec![0.0; w * h];
    let mut hits: Vec<(f64, i32)> = Vec::new();
    for (row, edges) in rows.iter().enumerate() {
        let pixels = &mut out[row * w..(row + 1) * w];
        for line in 0..LINES {
            let y = row as f64 + (line as f64 + 0.5) / LINES as f64;
            hits.clear();
            for &(a, b) in edges {
                if (a.1 <= y) != (b.1 <= y) {
                    let x = a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1);
                    hits.push((x, if b.1 > a.1 { 1 } else { -1 }));
                }
            }
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            let mut start = 0.0;
            for &(x, dir) in &hits {
                let was = inside(winding, even_odd);
                winding += dir;
                match (was, inside(winding, even_odd)) {
                    (false, true) => start = x,
                    (true, false) => span(pixels, start, x),
                    _ => {}
                }
            }
        }
    }
    out
}

fn inside(winding: i32, even_odd: bool) -> bool {
    if even_odd {
        winding & 1 != 0
    } else {
        winding != 0
    }
}

fn span(pixels: &mut [f64], a: f64, b: f64) {
    let (a, b) = (a.max(0.0), b.min(pixels.len() as f64));
    if b <= a {
        return;
    }
    let weight = 1.0 / LINES as f64;
    let (first, last) = (a.floor() as usize, b.ceil() as usize);
    for (i, pixel) in pixels.iter_mut().enumerate().take(last).skip(first) {
        *pixel += (b.min(i as f64 + 1.0) - a.max(i as f64)).max(0.0) * weight;
    }
}

/// Coverage of an arbitrary set, sampled on a 32 by 32 grid in every pixel.
#[cfg(test)]
fn sampled(w: usize, h: usize, contains: impl Fn(Pt) -> bool) -> Vec<f64> {
    const N: usize = 32;
    let mut out = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut count = 0;
            for j in 0..N {
                for i in 0..N {
                    let p = (
                        x as f64 + (i as f64 + 0.5) / N as f64,
                        y as f64 + (j as f64 + 0.5) / N as f64,
                    );
                    count += usize::from(contains(p));
                }
            }
            out[y * w + x] = count as f64 / (N * N) as f64;
        }
    }
    out
}

pub fn map(contours: &mut [Contour], m: Affine) {
    let [a, b, c, d, e, f] = m.0.map(f64::from);
    for p in contours.iter_mut().flatten() {
        *p = (a * p.0 + c * p.1 + e, b * p.0 + d * p.1 + f);
    }
}

/// Flattens a path very finely. Open subpaths are reported as such.
pub fn flatten(path: &Path) -> Vec<(Contour, bool)> {
    let mut out: Vec<(Contour, bool)> = Vec::new();
    let mut current: Contour = Vec::new();
    let mut start = (0.0, 0.0);
    let pt = |p: mara_types::Point| (f64::from(p.x), f64::from(p.y));
    for verb in path.verbs() {
        let from = current.last().copied().unwrap_or(start);
        match *verb {
            PathVerb::MoveTo(p) => {
                if current.len() > 1 {
                    out.push((std::mem::take(&mut current), false));
                }
                start = pt(p);
                current = vec![start];
            }
            PathVerb::LineTo(p) => {
                if current.is_empty() {
                    current.push(from);
                }
                current.push(pt(p));
            }
            PathVerb::QuadTo(c, p) => {
                if current.is_empty() {
                    current.push(from);
                }
                let (c, p) = (pt(c), pt(p));
                for i in 1..=PIECES {
                    let t = i as f64 / PIECES as f64;
                    let u = 1.0 - t;
                    current.push((
                        u * u * from.0 + 2.0 * u * t * c.0 + t * t * p.0,
                        u * u * from.1 + 2.0 * u * t * c.1 + t * t * p.1,
                    ));
                }
            }
            PathVerb::CubicTo(a, b, p) => {
                if current.is_empty() {
                    current.push(from);
                }
                let (a, b, p) = (pt(a), pt(b), pt(p));
                for i in 1..=PIECES {
                    let t = i as f64 / PIECES as f64;
                    let u = 1.0 - t;
                    let at = |p0: f64, p1: f64, p2: f64, p3: f64| {
                        u * u * u * p0
                            + 3.0 * u * u * t * p1
                            + 3.0 * u * t * t * p2
                            + t * t * t * p3
                    };
                    current.push((at(from.0, a.0, b.0, p.0), at(from.1, a.1, b.1, p.1)));
                }
            }
            PathVerb::Close => {
                if current.len() > 1 {
                    out.push((std::mem::take(&mut current), true));
                }
                current.clear();
            }
        }
    }
    if current.len() > 1 {
        out.push((current, false));
    }
    out
}

pub fn filled(path: &Path) -> Vec<Contour> {
    flatten(path).into_iter().map(|(c, _)| c).collect()
}

/// A rounded rectangle whose corners have separate horizontal and vertical
/// radii, as a clockwise polygon. `radii` is top left, clockwise.
pub fn rounded(rect: [f64; 4], radii: [(f64, f64); 4], smoothing: f64) -> Contour {
    let [x, y, w, h] = rect;
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * smoothing;
    let mut out = Vec::new();
    // Corner vertex and the directions from it into the box, along the two
    // sides, in the order the outline visits them.
    let corners = [
        ((x, y), (0.0, 1.0), (1.0, 0.0)),
        ((x + w, y), (-1.0, 0.0), (0.0, 1.0)),
        ((x + w, y + h), (0.0, -1.0), (-1.0, 0.0)),
        ((x, y + h), (1.0, 0.0), (0.0, -1.0)),
    ];
    for (i, &(v, along_in, along_out)) in corners.iter().enumerate() {
        let (rx, ry) = radii[i];
        if rx <= 0.0 || ry <= 0.0 {
            out.push(v);
            continue;
        }
        let at = |d: (f64, f64), t: f64| (v.0 + d.0 * rx * t, v.1 + d.1 * ry * t);
        for j in 0..=PIECES {
            let t = j as f64 / PIECES as f64;
            // `a` runs 1 to 0 along the incoming side, `b` 0 to 1 along the
            // outgoing one.
            let (a, b) = if smoothing == 0.0 {
                let angle = t * std::f64::consts::FRAC_PI_2;
                (1.0 - angle.sin(), 1.0 - angle.cos())
            } else {
                let axis =
                    |t: f64| 1.0 - (1.0 + (3.0 * k - 3.0) * t * t + (2.0 - 3.0 * k) * t * t * t);
                (axis(1.0 - t), axis(t))
            };
            let p = at(along_in, a);
            let q = at(along_out, b);
            out.push((p.0 + q.0 - v.0, p.1 + q.1 - v.1));
        }
    }
    out
}

pub fn shape(shape: Shape) -> Contour {
    let r = shape.rect;
    let c = shape.normalized_radii();
    let radii = [c.top_left, c.top_right, c.bottom_right, c.bottom_left]
        .map(|r| (f64::from(r), f64::from(r)));
    rounded(
        [r.x, r.y, r.width, r.height].map(f64::from),
        radii,
        f64::from(shape.smoothing),
    )
}

/// The outline just inside a border: `(outer minus width)` per corner and axis.
pub fn inner(shape: Shape, [t, r, b, l]: [f64; 4]) -> Contour {
    let c = shape.normalized_radii();
    let radii = [c.top_left, c.top_right, c.bottom_right, c.bottom_left].map(f64::from);
    let x = [l, r, r, l];
    let y = [t, t, b, b];
    let rect = shape.rect;
    rounded(
        [
            f64::from(rect.x) + l,
            f64::from(rect.y) + t,
            f64::from(rect.width) - l - r,
            f64::from(rect.height) - t - b,
        ],
        std::array::from_fn(|i| ((radii[i] - x[i]).max(0.0), (radii[i] - y[i]).max(0.0))),
        f64::from(shape.smoothing),
    )
}

/// The same outline wound the other way, to cut a hole under the nonzero rule.
pub fn reversed(mut c: Contour) -> Contour {
    c.reverse();
    c
}

#[derive(Clone, Copy, PartialEq)]
pub enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Join {
    Miter(f64),
    Round,
    Bevel,
}

fn disk(c: Pt, r: f64) -> Contour {
    (0..256)
        .map(|i| {
            let a = i as f64 / 256.0 * std::f64::consts::TAU;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// Orients a polygon positively so that overlapping parts unite.
fn positive(mut c: Contour) -> Contour {
    let area: f64 = (0..c.len())
        .map(|i| {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            a.0 * b.1 - a.1 * b.0
        })
        .sum();
    if area < 0.0 {
        c.reverse();
    }
    c
}

/// The union of the pieces of a stroked polyline. `smooth` marks vertices that
/// came from flattening a curve and are always joined round.
pub fn stroke(
    points: &[Pt],
    closed: bool,
    width: f64,
    cap: Cap,
    join: Join,
    smooth: bool,
    out: &mut Vec<Contour>,
) {
    let h = width * 0.5;
    let mut p: Vec<Pt> = Vec::new();
    for &q in points {
        if p.last()
            .is_none_or(|&l| (l.0 - q.0).hypot(l.1 - q.1) > 1e-9)
        {
            p.push(q);
        }
    }
    if closed && p.len() > 1 {
        let (a, b) = (p[0], p[p.len() - 1]);
        if (a.0 - b.0).hypot(a.1 - b.1) <= 1e-9 {
            p.pop();
        }
    }
    if p.len() == 1 {
        match cap {
            Cap::Round => out.push(disk(p[0], h)),
            Cap::Square => {
                let c = p[0];
                out.push(positive(vec![
                    (c.0 - h, c.1 - h),
                    (c.0 + h, c.1 - h),
                    (c.0 + h, c.1 + h),
                    (c.0 - h, c.1 + h),
                ]));
            }
            Cap::Butt => {}
        }
        return;
    }
    let n = p.len();
    let segments = if closed { n } else { n - 1 };
    let dir = |i: usize| {
        let (a, b) = (p[i % n], p[(i + 1) % n]);
        let l = (b.0 - a.0).hypot(b.1 - a.1);
        ((b.0 - a.0) / l, (b.1 - a.1) / l)
    };
    for i in 0..segments {
        let (mut a, mut b) = (p[i], p[(i + 1) % n]);
        let d = dir(i);
        if !closed && cap == Cap::Square {
            if i == 0 {
                a = (a.0 - d.0 * h, a.1 - d.1 * h);
            }
            if i == segments - 1 {
                b = (b.0 + d.0 * h, b.1 + d.1 * h);
            }
        }
        let s = (-d.1 * h, d.0 * h);
        out.push(positive(vec![
            (a.0 + s.0, a.1 + s.1),
            (b.0 + s.0, b.1 + s.1),
            (b.0 - s.0, b.1 - s.1),
            (a.0 - s.0, a.1 - s.1),
        ]));
    }
    let joints = if closed { 0..n } else { 1..n - 1 };
    for i in joints {
        let (d0, d1) = (dir((i + n - 1) % n), dir(i));
        let v = p[i];
        let cross = d0.0 * d1.1 - d0.1 * d1.0;
        let dot = d0.0 * d1.0 + d0.1 * d1.1;
        if cross.abs() < 1e-12 && dot > 0.0 {
            continue;
        }
        let side = if cross > 0.0 { -h } else { h };
        if smooth || join == Join::Round {
            // A wedge, not a whole disk, which would reach past a butt end
            // that lies closer than the radius.
            let from = (d0.0 * side).atan2(-d0.1 * side);
            let turn = cross.atan2(dot);
            let mut wedge = vec![v];
            wedge.extend((0..=128).map(|j| {
                let a = from + turn * j as f64 / 128.0;
                (v.0 + h * a.cos(), v.1 + h * a.sin())
            }));
            out.push(positive(wedge));
            continue;
        }
        let a = (v.0 - d0.1 * side, v.1 + d0.0 * side);
        let b = (v.0 - d1.1 * side, v.1 + d1.0 * side);
        out.push(positive(vec![v, a, b]));
        if let Join::Miter(limit) = join
            && (2.0 / (1.0 + dot)).sqrt() <= limit
        {
            let k = side / (1.0 + dot);
            let tip = (v.0 - (d0.1 + d1.1) * k, v.1 + (d0.0 + d1.0) * k);
            out.push(positive(vec![a, tip, b]));
        }
    }
    if !closed && cap == Cap::Round {
        out.push(disk(p[0], h));
        out.push(disk(p[n - 1], h));
    }
}

/// Cuts a polyline into the painted pieces of a dash pattern.
pub fn dash(points: &[Pt], closed: bool, pattern: &[f64], offset: f64) -> Vec<Contour> {
    let mut p = points.to_vec();
    if closed {
        p.push(points[0]);
    }
    let period: f64 = pattern.iter().sum();
    let mut index = 0_usize;
    let mut left = pattern[0];
    let mut skip = offset.rem_euclid(period);
    // A zero-length dash at the very start is a dot, not something to skip.
    while skip > left || (skip == left && left > 0.0) {
        skip -= left;
        index = (index + 1) % pattern.len();
        left = pattern[index];
    }
    left -= skip;
    let mut out = Vec::new();
    let mut piece: Contour = Vec::new();
    if index.is_multiple_of(2) {
        piece.push(p[0]);
    }
    for w in p.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut len = (b.0 - a.0).hypot(b.1 - a.1);
        while len > left {
            let t = left / len;
            a = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            len -= left;
            if index.is_multiple_of(2) {
                piece.push(a);
                out.push(std::mem::take(&mut piece));
            } else {
                piece.push(a);
            }
            index = (index + 1) % pattern.len();
            left = pattern[index];
        }
        left -= len;
        if index.is_multiple_of(2) {
            piece.push(b);
        }
    }
    if piece.len() > 1 {
        out.push(piece);
    }
    out
}

#[test]
fn reference_matches_half_plane() {
    // Integral of clamp(intercept + slope * y, 0, 1) from y=0 to y=1.
    let positive_integral =
        |a: f64, b: f64| ((a + b).max(0.0).powi(2) - a.max(0.0).powi(2)) / (2.0 * b);
    for (a, b) in [(-0.2, 0.41), (0.32, 0.009), (0.43, 0.95), (0.42, 4.0)] {
        let exact = positive_integral(a, b) - positive_integral(a - 1.0, b);
        let polygon = vec![(-1.0, 0.0), (a, 0.0), (a + b, 1.0), (-1.0, 1.0)];
        let reference = cover(1, 1, &[polygon], false)[0];
        let grid = sampled(1, 1, |(x, y)| x < a + b * y)[0];
        assert!(
            (reference - exact).abs() < 0.00002,
            "{a} {b}: {reference} vs {exact}"
        );
        assert!((grid - exact).abs() <= 0.016, "{a} {b}: {grid} vs {exact}");
    }
}

#[test]
fn reference_matches_quarter_circle() {
    for radius in [0.2_f64, 0.51, 0.91, 1.0] {
        let exact = std::f64::consts::FRAC_PI_4 * radius.powi(2);
        let mut polygon = vec![(0.0, 0.0)];
        polygon.extend((0..=PIECES).map(|i| {
            let angle = std::f64::consts::FRAC_PI_2 * i as f64 / PIECES as f64;
            (angle.cos() * radius, angle.sin() * radius)
        }));
        let reference = cover(1, 1, &[polygon], false)[0];
        let grid = sampled(1, 1, |(x, y)| x * x + y * y < radius * radius)[0];
        assert!(
            (reference - exact).abs() <= 0.0015,
            "{radius}: {reference} vs {exact}"
        );
        assert!((grid - exact).abs() <= 0.01, "{radius}: {grid} vs {exact}");
    }
}
