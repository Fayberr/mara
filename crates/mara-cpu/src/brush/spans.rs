//! Paint a row at a time: the arithmetic of [`Paint::sample`] with everything
//! that does not depend on the pixel worked out once, in loops the compiler can
//! turn into vector code. The pixels are the same.

use super::{BAYER, Paint, RAMP, euclid, gradient_aa, premul, with_ramp};
use crate::pixel::{Pixel, lerp};
use crate::storage::point;
use mara_scene::{Brush, ColorSpace, ExtendMode, GradientStop, LinearGradient};
use std::f32::consts::TAU;

/// Pixels worked on at once.
const BATCH: usize = 64;

impl Paint<'_> {
    /// Whether every pixel of the paint is opaque.
    pub fn is_opaque(&self) -> bool {
        let opaque = |stops: &[GradientStop]| {
            !stops.is_empty() && stops.iter().all(|stop| stop.color.a >= 1.0)
        };
        match self.brush {
            Brush::Solid(color) => color.a >= 1.0,
            Brush::Linear(g) => opaque(&g.stops),
            Brush::Radial(g) => opaque(&g.stops) && g.fills(),
            Brush::Conic(g) => opaque(&g.stops),
            Brush::Image(_) => false,
        }
    }

    /// Fills `out` with what [`Paint::sample`] gives for the pixels from `x` on row `y`.
    pub fn fill_row(&self, x: i32, y: i32, out: &mut [Pixel]) {
        let [a, b, c, d, e, f] = self.inverse.0;
        match self.brush {
            Brush::Solid(color) => out.fill(color.to_premul_bgra8()),
            Brush::Linear(_) if self.is_vertical_gradient() => {
                let colors = self.vertical_row(point(x, y), x, y);
                let (chunks, tail) = out.as_chunks_mut::<8>();
                chunks.fill(colors);
                tail.copy_from_slice(&colors[..tail.len()]);
            }
            Brush::Linear(g) => {
                let (dx, dy) = (g.end.x - g.start.x, g.end.y - g.start.y);
                let length2 = dx * dx + dy * dy;
                // Not vertical, so the gradient has a length.
                let cy = c * (y as f32 + 0.5);
                let dy_y = d * (y as f32 + 0.5);
                let position = |px: f32| {
                    let (qx, qy) = (a * px + cy + e, b * px + dy_y + f);
                    ((qx - g.start.x) * dx + (qy - g.start.y) * dy) / length2
                };
                if g.extend == ExtendMode::Pad {
                    batches(x, out, position, |x, t, out| {
                        pad(&g.stops, g.space, t, x, y, out);
                    });
                } else {
                    let steps = ((dx * a + dy * b) / length2, (dx * c + dy * d) / length2);
                    match Wrapped::new(g, steps) {
                        Some(wrapped) => {
                            batches(x, out, position, |x, t, out| wrapped.fill(t, x, y, out));
                        }
                        None => self.each(x, y, out),
                    }
                }
            }
            Brush::Radial(g) if g.focus.is_some() => self.each(x, y, out),
            Brush::Radial(g) if g.extend == ExtendMode::Pad && g.aspect == 1.0 => {
                let cy = c * (y as f32 + 0.5);
                let dy_y = d * (y as f32 + 0.5);
                let position = |px: f32| {
                    let (qx, qy) = (a * px + cy + e, b * px + dy_y + f);
                    let (dx, dy) = (qx - g.center.x, qy - g.center.y);
                    (dx * dx + dy * dy).sqrt() / g.radius
                };
                if g.radius > 0.0 {
                    batches(x, out, position, |x, t, out| {
                        pad(&g.stops, g.space, t, x, y, out);
                    });
                } else {
                    self.each(x, y, out);
                }
            }
            Brush::Radial(g) if g.extend == ExtendMode::Pad => {
                let (rx, ry) = (g.radius, g.radius * g.aspect);
                if !(rx > 0.0 && ry > 0.0 && rx.is_finite() && ry.is_finite()) {
                    return self.each(x, y, out);
                }
                let cy = c * (y as f32 + 0.5);
                let dy_y = d * (y as f32 + 0.5);
                let position = |px: f32| {
                    let (qx, qy) = (a * px + cy + e, b * px + dy_y + f);
                    let (ux, uy) = ((qx - g.center.x) / rx, (qy - g.center.y) / ry);
                    (ux * ux + uy * uy).sqrt()
                };
                batches(x, out, position, |x, t, out| {
                    pad(&g.stops, g.space, t, x, y, out);
                });
            }
            Brush::Conic(g) if g.extend == ExtendMode::Pad => {
                let position = |px: f32| {
                    let py = y as f32 + 0.5;
                    let (qx, qy) = (a * px + c * py + e, b * px + d * py + f);
                    let turn = (qy - g.center.y).atan2(qx - g.center.x) - g.start_angle;
                    // The remainder of an angle within one turn is the angle.
                    let rest = if turn.abs() < TAU { turn } else { turn % TAU };
                    (if rest < 0.0 { rest + TAU } else { rest }) / TAU
                };
                batches(x, out, position, |x, t, out| {
                    pad(&g.stops, g.space, t, x, y, out);
                });
            }
            _ => self.each(x, y, out),
        }
    }

    fn each(&self, x: i32, y: i32, out: &mut [Pixel]) {
        for (x, out) in (x..).zip(out) {
            *out = self.sample(point(x, y), x, y);
        }
    }
}

/// Works out the gradient position of a batch of pixels, then paints it.
#[inline(always)]
fn batches(
    x: i32,
    out: &mut [Pixel],
    position: impl Fn(f32) -> f32,
    mut paint: impl FnMut(i32, &[f32], &mut [Pixel]),
) {
    let mut t = [0.0f32; BATCH];
    let mut x = x;
    for out in out.chunks_mut(BATCH) {
        for (i, t) in t[..out.len()].iter_mut().enumerate() {
            *t = position((x + i as i32) as f32 + 0.5);
        }
        paint(x, &t[..out.len()], out);
        x += out.len() as i32;
    }
}

/// How many of the positions from the start satisfy `test`.
#[inline(always)]
fn run(t: &[f32], test: impl Fn(f32) -> bool) -> usize {
    // Most batches lie on one side of every stop, and counting is vector code.
    if t.iter().map(|&t| u32::from(test(t))).sum::<u32>() as usize == t.len() {
        return t.len();
    }
    t.iter().position(|&t| !test(t)).unwrap_or(t.len())
}

/// Paints positions of a gradient that keeps its end colors outside its stops.
fn pad(stops: &[GradientStop], space: ColorSpace, t: &[f32], x: i32, y: i32, out: &mut [Pixel]) {
    let Some((first, last)) = stops.first().zip(stops.last()) else {
        return out.fill(0);
    };
    let mut done = 0;
    while done < t.len() {
        let rest = &t[done..];
        let hi = stops.partition_point(|stop| stop.offset <= rest[0]);
        // The first pixel is in the run by the way `hi` was found.
        let (count, color) = if hi == 0 {
            (
                run(rest, |t| (t < first.offset) | t.is_nan()),
                Some(first.color),
            )
        } else if hi == stops.len() {
            (run(rest, |t| last.offset <= t), Some(last.color))
        } else {
            let (a, b) = (stops[hi - 1].offset, stops[hi].offset);
            (run(rest, |t| (a <= t) & (t < b)), None)
        };
        let count = count.max(1);
        let out = &mut out[done..done + count];
        match color {
            Some(color) => out.fill(color.to_premul_bgra8()),
            None => between(
                &stops[hi - 1],
                &stops[hi],
                space,
                &rest[..count],
                x + done as i32,
                y,
                out,
            ),
        }
        done += count;
    }
}

/// Paints positions that all lie between two neighboring stops.
fn between(
    a: &GradientStop,
    b: &GradientStop,
    space: ColorSpace,
    t: &[f32],
    x: i32,
    y: i32,
    out: &mut [Pixel],
) {
    let exact = a.color.to_premul_bgra8();
    if a.color == b.color {
        return out.fill(exact);
    }
    let (from, delta) = (a.offset, b.offset - a.offset);
    let bias: [f32; 8] = std::array::from_fn(|i| {
        let column = x.wrapping_add(i as i32) as usize & 7;
        (f32::from(BAYER[(y as usize & 7) * 8 + column]) + 0.5) / 64.0
    });
    match space {
        ColorSpace::Srgb => {
            let (start, end) = (premul(a.color), premul(b.color));
            let step: [f32; 4] = std::array::from_fn(|i| end[i] - start[i]);
            let eight = |t: &[f32; 8]| -> [Pixel; 8] {
                let u: [f32; 8] = std::array::from_fn(|i| (t[i] - from) / delta);
                let channel = |c: usize, bias: &[f32; 8]| -> [i32; 8] {
                    std::array::from_fn(|i| {
                        let v = (start[c] + step[c] * u[i]).clamp(0.0, 1.0);
                        (v * 255.0 + bias[i]) as i32
                    })
                };
                let [blue, green, red] = [0, 1, 2].map(|c| channel(c, &bias));
                let alpha = channel(3, &[0.5; 8]);
                std::array::from_fn(|i| {
                    let a = alpha[i];
                    let p = blue[i].min(a) | green[i].min(a) << 8 | red[i].min(a) << 16 | a << 24;
                    p as u32
                })
            };
            let (chunks, tail) = out.as_chunks_mut::<8>();
            let (positions, rest) = t.as_chunks::<8>();
            for (out, t) in chunks.iter_mut().zip(positions) {
                *out = eight(t);
            }
            if !tail.is_empty() {
                let mut last = [from; 8];
                last[..rest.len()].copy_from_slice(rest);
                tail.copy_from_slice(&eight(&last)[..rest.len()]);
            }
        }
        ColorSpace::Oklch => with_ramp(a.color, b.color, |steps| {
            for (i, (out, &t)) in out.iter_mut().zip(t).enumerate() {
                let at = ((t - from) / delta).clamp(0.0, 1.0) * RAMP as f32;
                let low = (at as usize).min(RAMP - 1);
                let mixed = lerp(steps[low], steps[low + 1], at - low as f32);
                let bias = bias[i & 7];
                let bias = [bias, bias, bias, 0.5];
                let [b, g, r, a]: [i32; 4] =
                    std::array::from_fn(|c| (mixed[c].clamp(0.0, 1.0) * 255.0 + bias[c]) as i32);
                *out = (b.min(a) | g.min(a) << 8 | r.min(a) << 16 | a << 24) as u32;
            }
        }),
    }
    // A stop itself is painted in its exact color, without dithering.
    if t.iter().map(|&t| u32::from(t == from)).sum::<u32>() != 0 {
        for (out, &t) in out.iter_mut().zip(t) {
            if t == from {
                *out = exact;
            }
        }
    }
}

/// A repeating or mirrored linear gradient whose pixels are narrower than a period.
struct Wrapped<'a> {
    gradient: &'a LinearGradient,
    steps: (f32, f32),
    first: f32,
    period: f32,
    /// How far from a stop a pixel cannot touch it.
    clear: f32,
}

impl<'a> Wrapped<'a> {
    fn new(gradient: &'a LinearGradient, steps: (f32, f32)) -> Option<Self> {
        let (first, last) = gradient.stops.first().zip(gradient.stops.last())?;
        let period = last.offset - first.offset;
        let reach = steps.0.abs() + steps.1.abs();
        let slack = 1e-5 * (1.0 + first.offset.abs() + last.offset.abs());
        let clear = 0.505 * reach + slack;
        (period > reach && period.is_finite() && clear.is_finite()).then_some(Self {
            gradient,
            steps,
            first: first.offset,
            period,
            clear,
        })
    }

    fn fill(&self, t: &[f32], x: i32, y: i32, out: &mut [Pixel]) {
        let g = self.gradient;
        let mut places = [f32::NAN; BATCH];
        for (place, &t) in places.iter_mut().zip(t) {
            let t = t - self.first;
            let phase = if g.extend == ExtendMode::Reflect {
                let raw = euclid(t, 2.0 * self.period);
                raw.min(2.0 * self.period - raw)
            } else {
                euclid(t, self.period)
            };
            // An infinite position has no phase and takes the slow path below.
            *place = if t.is_finite() {
                self.first + phase
            } else {
                f32::NAN
            };
        }
        let places = &places[..t.len()];
        let mut done = 0;
        while done < t.len() {
            let rest = &places[done..];
            let hi = g.stops.partition_point(|stop| stop.offset <= rest[0]);
            let count = if hi > 0 && hi < g.stops.len() {
                let from = g.stops[hi - 1].offset + self.clear;
                let to = g.stops[hi].offset - self.clear;
                run(rest, |t| (from <= t) & (t <= to))
            } else {
                0
            };
            let start = x + done as i32;
            if count > 0 {
                between(
                    &g.stops[hi - 1],
                    &g.stops[hi],
                    g.space,
                    &rest[..count],
                    start,
                    y,
                    &mut out[done..done + count],
                );
                done += count;
            } else {
                out[done] = gradient_aa(
                    t[done],
                    self.steps.0,
                    self.steps.1,
                    &g.stops,
                    g.space,
                    g.extend,
                    start,
                    y,
                );
                done += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::ImageCache;
    use mara_scene::{ConicGradient, RadialGradient};
    use mara_types::{Affine, Color, Point};
    use std::sync::Arc;

    fn check(brush: Brush, what: &str) {
        let mut cache = ImageCache::new(1024);
        let turned = Affine::rotate(0.7) * Affine::translate(-31.5, 12.25);
        for inverse in [Affine::IDENTITY, Affine::scale(0.8, 1.3), turned] {
            let paint = Paint::new(&brush, inverse, &mut cache);
            let mut row = [0; 333];
            for y in -20..90 {
                paint.fill_row(-57, y, &mut row);
                for (x, &got) in (-57..).zip(&row) {
                    let want = paint.sample(point(x, y), x, y);
                    assert_eq!(got, want, "{what} {inverse:?} {x},{y}");
                }
            }
        }
    }

    #[test]
    fn a_row_holds_what_each_of_its_pixels_would_sample() {
        let hex = Color::hex;
        let lists: [Vec<GradientStop>; 4] = [
            vec![
                GradientStop::new(0.0, hex(0x23306b)),
                GradientStop::new(0.25, hex(0x2fb8a4)),
                GradientStop::new(0.25, hex(0xe0607a).with_alpha(0.4)),
                GradientStop::new(0.42, hex(0xf6c98b)),
            ],
            vec![
                GradientStop::new(0.1, hex(0xff0000).with_alpha(0.0)),
                GradientStop::new(0.5, hex(0x00ff00)),
                GradientStop::new(0.5, hex(0x00ff00)),
                GradientStop::new(1.0, hex(0x00ff00)),
            ],
            vec![GradientStop::new(0.5, hex(0x123456))],
            Vec::new(),
        ];
        for stops in lists {
            for space in [ColorSpace::Srgb, ColorSpace::Oklch] {
                for extend in [ExtendMode::Pad, ExtendMode::Repeat, ExtendMode::Reflect] {
                    for end in [
                        Point::new(190.0, 61.0),
                        Point::new(8.0, 40.0),
                        Point::new(150.0, 8.0),
                        Point::new(8.5, 8.25),
                        Point::new(8.0, 8.0),
                    ] {
                        let mut g = LinearGradient::new(Point::new(8.0, 8.0), end, stops.clone());
                        (g.space, g.extend) = (space, extend);
                        check(Brush::Linear(Arc::new(g)), "linear");
                    }
                    for (radius, aspect) in [(70.0, 1.0), (90.0, 0.4), (0.0, 1.0)] {
                        let center = Point::new(80.5, 30.5);
                        let mut g = RadialGradient::new(center, radius, stops.clone());
                        (g.space, g.extend, g.aspect) = (space, extend, aspect);
                        check(Brush::Radial(Arc::new(g)), "radial");
                    }
                    for angle in [0.0, 2.1, -9.0] {
                        let mut g =
                            ConicGradient::new(Point::new(80.5, 30.5), angle, stops.clone());
                        (g.space, g.extend) = (space, extend);
                        check(Brush::Conic(Arc::new(g)), "conic");
                    }
                }
            }
        }
    }
}
