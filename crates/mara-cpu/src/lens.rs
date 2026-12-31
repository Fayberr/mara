use crate::pixel::{Pixel, byte, mul255, scale};
use crate::shape::Round;
use crate::storage::{Cache, View, bounds, point};
use mara_scene::Glass;
use mara_types::{Affine, IntRect, Point, Rect};

const LIMIT: usize = 6 * 1024 * 1024;
pub(crate) type LensCache = Cache<LensKey, Lens>;

pub(crate) fn cache() -> LensCache {
    Cache::new(LIMIT)
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct LensKey([u32; 18]);

/// The optics of one glass shape, for the shape moved to the origin by whole
/// pixels. A panel that is scrolled keeps its lens.
#[derive(Debug)]
pub(crate) struct Lens {
    rect: IntRect,
    cells: Vec<Cell>,
    core: IntRect,
    field: Field,
    grain: [i16; 256],
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    dx: i16,
    dy: i16,
    rim: u8,
    coverage: u8,
}

impl Lens {
    /// How far a shape is moved for its lens.
    fn origin(rect: Rect) -> Point {
        Point::new(rect.x.floor(), rect.y.floor())
    }

    pub fn get(cache: &mut LensCache, mut shape: Round, glass: Glass) -> &Self {
        let origin = Self::origin(shape.rect);
        shape.rect = shape.rect.translate(Point::new(-origin.x, -origin.y));
        let r = shape.rect;
        let ([a, b, c, d], [e, f, g, h]) = (shape.rx, shape.ry);
        let key = LensKey(
            [
                r.x,
                r.y,
                r.width,
                r.height,
                a,
                b,
                c,
                d,
                e,
                f,
                g,
                h,
                shape.smoothing(),
                glass.thickness,
                glass.refraction,
                glass.dispersion,
                glass.rim_light,
                glass.noise,
            ]
            .map(f32::to_bits),
        );
        if cache.get(&key).is_none() {
            let lens = Self::new(shape, glass);
            let bytes = lens.cells.capacity() * size_of::<Cell>()
                + lens.field.samples.capacity() * size_of::<f32>();
            cache.insert(key, lens, bytes);
        }
        cache.get(&key).expect("lens key was inserted")
    }

    fn new(round: Round, glass: Glass) -> Self {
        let rect = bounds(round.rect);
        let width = thickness(round, glass.thickness);
        let field = Field::new(round, width);
        let margin = round.rx.into_iter().fold(0.0, f32::max) + width + field.support;
        let r = round.rect;
        let core = IntRect::from_ltrb(
            (r.x + margin).ceil() as i32,
            (r.y + margin).ceil() as i32,
            (r.right() - margin).floor() as i32,
            (r.bottom() - margin).floor() as i32,
        );
        let mut lens = Self {
            rect,
            cells: Vec::new(),
            field,
            grain: std::array::from_fn(|i| {
                ((i as f32 - 127.5) * glass.noise.clamp(0.0, 1.0)).round() as i16
            }),
            core,
        };
        let count = crate::storage::area(rect) - crate::storage::area(core);
        if count <= LIMIT / size_of::<Cell>() {
            lens.cells.reserve_exact(count);
            for y in rect.y..rect.bottom() {
                let (l, r) = lens.core_span(y);
                for x in (rect.x..l).chain(r..rect.right()) {
                    lens.cells.push(lens.make_cell(round, glass, point(x, y)));
                }
            }
        }
        lens
    }

    fn core_span(&self, y: i32) -> (i32, i32) {
        if !self.core.is_empty() && (self.core.y..self.core.bottom()).contains(&y) {
            (self.core.x, self.core.right())
        } else {
            (self.rect.right(), self.rect.right())
        }
    }

    pub fn draw(
        &self,
        round: Round,
        glass: Glass,
        view: View<'_>,
        x: i32,
        y: i32,
        row: &mut [Pixel],
    ) {
        let origin = Self::origin(round.rect);
        let (left, top) = (origin.x as i32 + self.rect.x, origin.y as i32);
        let (l, r) = self.core_span(y - top);
        let (l, r) = (l + origin.x as i32, r + origin.x as i32);
        let w = self.rect.width as usize;
        let skip = (y - top - self.core.y).clamp(0, self.core.height.max(0)) as usize
            * self.core.width.max(0) as usize;
        let start = (y - top - self.rect.y) as usize * w - skip;
        let input = view
            .rect
            .intersect(IntRect::new(x, y, row.len() as i32, 1))
            .filter(|r| r.width as usize == row.len())
            .map(|r| view.row(r.x, y, r.width));
        let write_edge = |xx: i32, index: usize| {
            let dx = (xx - x) as usize;
            let x = xx;
            let p = point(x, y);
            let cell = self
                .cells
                .get(start + index)
                .copied()
                .unwrap_or_else(|| self.cell_at(round, glass, p));
            if cell.dx == 0
                && cell.dy == 0
                && cell.coverage == 255
                && let Some(src) = input
            {
                return illuminate(src[dx], cell.rim, grain(x, y, &self.grain));
            }
            shade(cell, glass, view, p, &self.grain)
        };
        let before = (l - x).clamp(0, row.len() as i32) as usize;
        let right = (r - x).clamp(before as i32, row.len() as i32) as usize;
        for (i, dst) in row[..before].iter_mut().enumerate() {
            let xx = x + i as i32;
            *dst = write_edge(xx, (xx - left) as usize);
        }
        if right > before {
            let start_x = x + before as i32;
            let len = (right - before) as i32;
            if view.rect.intersect(IntRect::new(start_x, y, len, 1))
                == Some(IntRect::new(start_x, y, len, 1))
            {
                let src = view.row(start_x, y, len);
                if glass.noise == 0.0 {
                    row[before..right].copy_from_slice(src);
                } else {
                    for (i, (dst, &src)) in row[before..right].iter_mut().zip(src).enumerate() {
                        *dst = illuminate(src, 0, grain(start_x + i as i32, y, &self.grain));
                    }
                }
            } else {
                for (i, dst) in row[before..right].iter_mut().enumerate() {
                    let xx = start_x + i as i32;
                    *dst = illuminate(view.clamped(xx, y), 0, grain(xx, y, &self.grain));
                }
            }
        }
        for (i, dst) in row[right..].iter_mut().enumerate() {
            let xx = x + (right + i) as i32;
            *dst = write_edge(xx, (xx - left - (r - l)) as usize);
        }
    }

    pub fn sample(&self, round: Round, glass: Glass, view: View<'_>, p: Point) -> Pixel {
        let mut cell = self.cell_at(round, glass, p);
        cell.coverage = 255;
        shade(cell, glass, view, p, &self.grain)
    }

    /// The cell of a device point, for a shape in device coordinates.
    fn cell_at(&self, mut round: Round, glass: Glass, p: Point) -> Cell {
        let origin = Self::origin(round.rect);
        let back = Point::new(-origin.x, -origin.y);
        round.rect = round.rect.translate(back);
        self.make_cell(round, glass, Point::new(p.x + back.x, p.y + back.y))
    }

    fn make_cell(&self, round: Round, glass: Glass, p: Point) -> Cell {
        let coverage = byte(round.coverage(p, Affine::IDENTITY));
        let (dx, dy, rim) = self.field.optics(p, glass.rim_light);
        Cell {
            dx: (dx * 32767.0).round() as i16,
            dy: (dy * 32767.0).round() as i16,
            rim: byte(rim),
            coverage,
        }
    }
}

fn thickness(round: Round, requested: f32) -> f32 {
    // When the bevels overlap, fit them to the shorter axis so the lens
    // still has a flat center. Radius only controls the outline.
    requested
        .max(0.0)
        .min(round.rect.width.min(round.rect.height) * 0.46)
}

#[derive(Debug)]
struct Field {
    origin: Point,
    step: f32,
    w: usize,
    h: usize,
    width: f32,
    support: f32,
    samples: Vec<f32>,
}

impl Field {
    fn new(round: Round, width: f32) -> Self {
        let r = round.rect;
        let step = (r.width.max(r.height) / 1024.0).max(2.0);
        let radius = (width * 0.23 / step).ceil().max(1.0) as usize;
        let support = step * (2 * radius + 3) as f32;
        let pad = support + step;
        let w = ((r.width + 2.0 * pad) / step).ceil() as usize + 1;
        let h = ((r.height + 2.0 * pad) / step).ceil() as usize + 1;
        let origin = Point::new(r.x - pad, r.y - pad);
        if width <= 0.0 {
            return Self {
                origin,
                step,
                w,
                h,
                width,
                support,
                samples: Vec::new(),
            };
        }
        let mut samples = vec![0.0; w * h];
        for (j, row) in samples.chunks_exact_mut(w).enumerate() {
            let y = origin.y + j as f32 * step;
            for (i, d) in row.iter_mut().enumerate() {
                *d = -round.distance(Point::new(origin.x + i as f32 * step, y));
            }
        }
        let mut scratch = vec![0.0; w * h];
        for _ in 0..2 {
            box_pass(&samples, &mut scratch, w, h, radius, false);
            box_pass(&scratch, &mut samples, w, h, radius, true);
        }
        Self {
            origin,
            step,
            w,
            h,
            width,
            support,
            samples,
        }
    }

    fn optics(&self, p: Point, light: f32) -> (f32, f32, f32) {
        if self.samples.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        let (x, y) = (
            (p.x - self.origin.x) / self.step,
            (p.y - self.origin.y) / self.step,
        );
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (wx, dx) = cubic(x - ix as f32);
        let (wy, dy) = cubic(y - iy as f32);
        let (mut depth, mut gx, mut gy) = (0.0, 0.0, 0.0);
        for j in 0..4 {
            let line = (iy + j as i32 - 1).clamp(0, self.h as i32 - 1) as usize * self.w;
            for i in 0..4 {
                let col = (ix + i as i32 - 1).clamp(0, self.w as i32 - 1) as usize;
                let v = self.samples[line + col];
                depth += v * wx[i] * wy[j];
                gx += v * dx[i] * wy[j];
                gy += v * wx[i] * dy[j];
            }
        }
        // The separable cubic B-spline makes the distance C2. Never normalize
        // its gradient: it fades naturally to zero wherever walls meet.
        let depth = (depth / self.width).clamp(0.0, 1.0);
        let (gx, gy) = (gx / self.step, gy / self.step);
        let gradient = (gx * gx + gy * gy).sqrt().min(1.0);
        let easing = 1.0 - depth * depth * (3.0 - 2.0 * depth);
        let bevel = 0.96 * easing * gradient;
        let eta = 1.0_f32 / 1.5;
        let cos_i = (1.0 - bevel * bevel).sqrt();
        let k = (1.0 - eta * eta * bevel * bevel).sqrt() - eta * cos_i;
        let bend =
            k * (0.96 * easing) / (eta + k * cos_i) * (self.width / (4.0 * self.step)).min(1.0);
        let direction = (0.55 * gx + 0.83 * gy).clamp(-1.0, 1.0);
        let rim = (1.0 - depth).powi(4) * (0.08 + 0.50 * direction.max(0.0));
        let inner = (1.0 - ((depth - 0.71) / 0.27).abs()).max(0.0);
        let reflected = inner * inner * (0.045 + 0.11 * (-direction).max(0.0));
        (gx * bend, gy * bend, (rim + reflected) * light * gradient)
    }
}

fn cubic(t: f32) -> ([f32; 4], [f32; 4]) {
    let a = 1.0 - t;
    (
        [
            a.powi(3) / 6.0,
            (4.0 - 6.0 * t * t + 3.0 * t.powi(3)) / 6.0,
            (4.0 - 6.0 * a * a + 3.0 * a.powi(3)) / 6.0,
            t.powi(3) / 6.0,
        ],
        [
            -0.5 * a * a,
            -2.0 * t + 1.5 * t * t,
            2.0 * a - 1.5 * a * a,
            0.5 * t * t,
        ],
    )
}

fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, vertical: bool) {
    let (outer, len, stride, step) = if vertical { (w, h, 1, w) } else { (h, w, w, 1) };
    let gain = 1.0 / (2 * r + 1) as f32;
    for line in 0..outer {
        let base = line * stride;
        let fetch = |i: usize| src[base + i.min(len - 1) * step];
        let mut sum = fetch(0) * r as f32 + (0..=r).map(fetch).sum::<f32>();
        for i in 0..len {
            dst[base + i * step] = sum * gain;
            sum += fetch(i + r + 1) - fetch(i.saturating_sub(r));
        }
    }
}

fn shade(cell: Cell, glass: Glass, view: View<'_>, p: Point, noise: &[i16; 256]) -> Pixel {
    if cell.coverage == 0 {
        return 0;
    }
    let warped = cell.dx != 0 || cell.dy != 0;
    let mut px = if !warped && p.x.fract() == 0.5 && p.y.fract() == 0.5 {
        view.clamped(p.x.floor() as i32, p.y.floor() as i32)
    } else {
        let factor = 1.0 / 32767.0;
        let dx = f32::from(cell.dx) * factor;
        let dy = f32::from(cell.dy) * factor;
        let sample = |d: f32| sample_bgra(view, p.x + dx * d, p.y + dy * d);
        let base = sample(glass.refraction);
        if warped && glass.dispersion != 0.0 {
            let red = sample(glass.refraction - glass.dispersion);
            let blue = sample(glass.refraction + glass.dispersion);
            let [_, g, _, a] = base.to_le_bytes();
            u32::from_le_bytes([(blue as u8).min(a), g, ((red >> 16) as u8).min(a), a])
        } else {
            base
        }
    };
    px = illuminate(
        px,
        cell.rim,
        grain(p.x.floor() as i32, p.y.floor() as i32, noise),
    );
    if cell.coverage == 255 {
        px
    } else {
        scale(px, cell.coverage)
    }
}

#[inline]
fn illuminate(px: Pixel, rim: u8, noise: i16) -> Pixel {
    if rim == 0 && noise == 0 {
        return px;
    }
    let mut c = px.to_le_bytes();
    let a = u16::from(c[3]);
    let grain = if a == 255 {
        noise
    } else {
        noise * a as i16 / 255
    };
    if rim == 0 {
        for v in &mut c[..3] {
            *v = (i16::from(*v) + grain).clamp(0, a as i16) as u8;
        }
    } else {
        for v in &mut c[..3] {
            let v0 = u16::from(*v).min(a);
            *v = ((v0 + mul255(a - v0, u16::from(rim))) as i16 + grain).clamp(0, a as i16) as u8;
        }
    }
    u32::from_le_bytes(c)
}

#[inline]
fn grain(x: i32, y: i32, noise: &[i16; 256]) -> i16 {
    let mut hash = (x as u32).wrapping_mul(0x9e37_79b9) ^ (y as u32).wrapping_mul(0x85eb_ca6b);
    hash = (hash ^ (hash >> 16)).wrapping_mul(0x7feb_352d);
    noise[(hash >> 24) as usize]
}

#[inline]
fn sample_bgra(view: View<'_>, x: f32, y: f32) -> Pixel {
    let (x, y) = (x - 0.5, y - 0.5);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (
        ((x - i as f32) * 256.0 + 0.5) as u16,
        ((y - j as f32) * 256.0 + 0.5) as u16,
    );
    let (a, b, c, d) = if i >= view.rect.x
        && i < view.rect.right() - 1
        && j >= view.rect.y
        && j < view.rect.bottom() - 1
    {
        let idx = (j - view.rect.y) as usize * view.stride + (i - view.rect.x) as usize;
        let (top, bottom) = (
            &view.pixels[idx..idx + 2],
            &view.pixels[idx + view.stride..idx + view.stride + 2],
        );
        (top[0], top[1], bottom[0], bottom[1])
    } else {
        (
            view.clamped(i, j),
            view.clamped(i.saturating_add(1), j),
            view.clamped(i, j.saturating_add(1)),
            view.clamped(i.saturating_add(1), j.saturating_add(1)),
        )
    };
    #[inline]
    fn mix(a: Pixel, b: Pixel, t: u16) -> Pixel {
        const MASK: u32 = 0x00ff_00ff;
        const ROUND: u32 = 0x0080_0080;
        let t = u32::from(t.min(256));
        let s = 256 - t;
        // The sum of both weights is 256. Each 16-bit lane tops out at
        // 65280 before rounding, so lanes cannot carry into one another.
        let rb = ((a & MASK) * s + (b & MASK) * t + ROUND) >> 8;
        let ag = ((a >> 8) & MASK) * s + ((b >> 8) & MASK) * t + ROUND;
        (rb & MASK) | (ag & !MASK)
    }
    mix(mix(a, b, u), mix(c, d, u), v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::Shape;
    use mara_types::Corners;

    #[test]
    fn lens_displacement_is_continuous_across_corners_and_medial_axes() {
        let mut largest = 0.0_f32;
        for (w, h) in [(104.0, 104.0), (172.0, 44.0), (136.0, 80.0)] {
            for radius in [0.0, 1.5, 6.0, 14.0, 42.0, 90.0] {
                for width in [0.0, 2.0, 6.0, 18.0, 38.0, 100.0] {
                    let r = Rect::new(0.25, 0.75, w, h);
                    for shape in [
                        Shape::rounded(r, radius),
                        Shape::new(
                            r,
                            Corners::new(radius, radius * 0.22, radius * 0.7, radius),
                            0.7,
                        ),
                    ] {
                        let round = Round::new(shape);
                        let field = Field::new(round, thickness(round, width));
                        for y in 0..h as i32 {
                            for x in 0..w as i32 {
                                let p = point(x, y);
                                if round.coverage(p, Affine::IDENTITY) < 0.5 {
                                    continue;
                                }
                                let (a, b, _) = field.optics(p, 0.7);
                                for (dx, dy) in [(1.0, 0.0), (0.0, 1.0)] {
                                    let q = Point::new(p.x + dx, p.y + dy);
                                    if round.coverage(q, Affine::IDENTITY) < 0.5 {
                                        continue;
                                    }
                                    let (c, d, _) = field.optics(q, 0.7);
                                    let delta = (a - c).hypot(b - d);
                                    largest = largest.max(delta);
                                    assert!(
                                        delta <= 0.18,
                                        "{w}x{h} r={radius} t={width} ({x},{y}) delta={delta}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        eprintln!("Largest adjacent displacement change: {largest:.4} × refraction strength");
    }

    #[test]
    fn a_scrolled_panel_keeps_its_lens() {
        let glass = Glass {
            refraction: 16.0,
            thickness: 20.0,
            dispersion: 2.0,
            rim_light: 0.7,
            noise: 0.0,
        };
        let shape = |y| Shape::rounded(Rect::new(7.25, y, 120.0, 80.0), 18.0);
        // A picture that moves with the panel.
        let pixels: Vec<Pixel> = (0..160 * 120u32)
            .map(|i| 0xff00_0000 | i.wrapping_mul(0x0001_3f1d) & 0x00ff_ffff)
            .collect();
        let mut cache = cache();
        let mut picture = |y: f32| {
            let lens = Lens::get(&mut cache, Round::new(shape(y)), glass);
            let view = View {
                rect: IntRect::new(-10, y.floor() as i32 - 20, 160, 120),
                pixels: &pixels,
                stride: 160,
            };
            let mut out = vec![0; 122 * 82];
            for (row, out) in out.chunks_mut(122).enumerate() {
                let line = y.floor() as i32 + row as i32;
                if line < bounds(shape(y).rect).bottom() {
                    lens.draw(Round::new(shape(y)), glass, view, 7, line, out);
                }
            }
            out
        };
        let first = picture(30.5);
        assert!(first.iter().any(|&p| p != 0));
        // Where a bent ray lands is worked out in device coordinates, whose last
        // bits depend on the position.
        for (a, b) in first.iter().zip(picture(-23.5)) {
            for (a, b) in a.to_le_bytes().into_iter().zip(b.to_le_bytes()) {
                assert!(a.abs_diff(b) <= 2, "{a} {b}");
            }
        }
        let bytes = cache.bytes();
        Lens::get(&mut cache, Round::new(shape(500.5)), glass);
        assert_eq!(bytes, cache.bytes(), "the lens was built again");
    }
}
