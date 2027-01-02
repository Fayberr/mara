//! Linear and radial gradients as shadings of the file. A shading interpolates straight colors
//! between two ends, so whatever Mara interpolates otherwise is cut into short pieces.

use super::file::{Fine, Num, matrix};
use mara_scene::{Brush, ColorSpace, ExtendMode, GradientStop};
use mara_types::{Affine, Color, Point, Rect};
use std::fmt::Write as _;

/// Steps between two stops when a straight line between their colors is not what is shown.
const STEPS: usize = 16;
/// Gradients that repeat more often are drawn as a picture.
const MOST_PIECES: usize = 2048;

/// A stretch of a gradient in which each channel changes evenly.
#[derive(Clone, Copy, Debug)]
struct Piece {
    from: f64,
    to: f64,
    a: Color,
    b: Color,
}

pub(super) struct Shade {
    /// From the space of the gradient to that of the operation.
    pub space: Affine,
    kind: u8,
    coords: String,
    pieces: Vec<Piece>,
}

/// What a shading shows of a gradient.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Channel {
    Color,
    Alpha,
    /// As a mask of [`MaskMode::Luminance`](mara_scene::MaskMode::Luminance) reads it.
    Luminance,
}

impl Shade {
    /// The gradient of a brush where it covers `area`, if it can be a shading.
    pub fn new(brush: &Brush, area: Rect) -> Option<Self> {
        match brush {
            Brush::Linear(g) => {
                let (dx, dy) = (
                    f64::from(g.end.x - g.start.x),
                    f64::from(g.end.y - g.start.y),
                );
                let length = dx * dx + dy * dy;
                if length.is_nan() || length <= 0.0 {
                    return None;
                }
                let at = |p: Point| {
                    (f64::from(p.x - g.start.x) * dx + f64::from(p.y - g.start.y) * dy) / length
                };
                let ends = corners(area).map(at);
                let least = ends.iter().copied().fold(f64::INFINITY, f64::min);
                let most = ends.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let pieces = pieces(&g.stops, g.space, g.extend, (least, most))?;
                let (from, to) = (pieces.first()?.from, pieces.last()?.to);
                let point = |t: f64| {
                    let x = f64::from(g.start.x) + dx * t;
                    let y = f64::from(g.start.y) + dy * t;
                    format!("{} {}", Fine(x), Fine(y))
                };
                Some(Self {
                    space: Affine::IDENTITY,
                    kind: 2,
                    coords: format!("{} {}", point(from), point(to)),
                    pieces,
                })
            }
            Brush::Radial(g) => {
                let sound = g.radius > 0.0 && g.aspect > 0.0;
                if !sound || !g.radius.is_finite() || !g.aspect.is_finite() {
                    return None;
                }
                let c = g.center;
                let flat = |p: Point| Point::new(p.x, c.y + (p.y - c.y) / g.aspect);
                let space = Affine::new(1.0, 0.0, 0.0, g.aspect, 0.0, c.y * (1.0 - g.aspect));
                let (pieces, focus) = match g.focus {
                    // Where these end depends on both circles.
                    Some(_) if g.extend != ExtendMode::Pad => return None,
                    Some((from, radius)) if radius >= 0.0 => (
                        pieces(&g.stops, g.space, g.extend, (0.0, 1.0))?,
                        (flat(from), radius),
                    ),
                    Some(_) => return None,
                    None => {
                        let most = corners(area)
                            .map(|p| {
                                let p = flat(p);
                                f64::from((p.x - c.x).hypot(p.y - c.y) / g.radius)
                            })
                            .into_iter()
                            .fold(0.0, f64::max);
                        (pieces(&g.stops, g.space, g.extend, (0.0, most))?, (c, 0.0))
                    }
                };
                let (from, to) = (pieces.first()?.from, pieces.last()?.to);
                if from < 0.0 {
                    return None;
                }
                let (start, radius) = focus;
                let circle = |t: f64| {
                    let between = |a: f32, b: f32| Fine(f64::from(a) + f64::from(b - a) * t);
                    format!(
                        "{} {} {}",
                        between(start.x, c.x),
                        between(start.y, c.y),
                        between(radius, g.radius)
                    )
                };
                Some(Self {
                    space,
                    kind: 3,
                    coords: format!("{} {}", circle(from), circle(to)),
                    pieces,
                })
            }
            _ => None,
        }
    }

    /// The opacity, if it is the same everywhere.
    pub fn alpha(&self) -> Option<f32> {
        let first = self.pieces.first()?.a.a;
        let same = |c: Color| c.a == first;
        let even = self.pieces.iter().all(|p| same(p.a) && same(p.b));
        even.then_some(first)
    }

    /// A pattern that paints one channel. `to_page` leads from the operation to the space that
    /// patterns are placed in.
    pub fn pattern(&self, channel: Channel, to_page: Affine) -> String {
        let value = |c: Color| match channel {
            Channel::Color => {
                let part = |v: f32| Num(v.clamp(0.0, 1.0));
                format!("{} {} {}", part(c.r), part(c.g), part(c.b))
            }
            Channel::Alpha => Num(c.a.clamp(0.0, 1.0)).to_string(),
            Channel::Luminance => Num((c.luminance() * c.a).clamp(0.0, 1.0)).to_string(),
        };
        let color_space = match channel {
            Channel::Color => "/DeviceRGB",
            _ => "/DeviceGray",
        };
        let (mut functions, mut bounds, mut encode) = (String::new(), String::new(), String::new());
        for (n, p) in self.pieces.iter().enumerate() {
            let _ = write!(
                functions,
                "<</FunctionType 2/Domain[0 1]/N 1/C0[{}]/C1[{}]>>",
                value(p.a),
                value(p.b)
            );
            if n > 0 {
                let _ = write!(bounds, "{} ", Fine(p.from));
            }
            encode.push_str("0 1 ");
        }
        let from = self.pieces.first().map_or(0.0, |p| p.from);
        let to = self.pieces.last().map_or(1.0, |p| p.to);
        let domain = format!("{} {}", Fine(from), Fine(to));
        format!(
            "<</PatternType 2/Matrix[{}]/Shading<</ShadingType {}/ColorSpace{color_space}\
             /Coords[{}]/Domain[{domain}]/Extend[true true]/Function<</FunctionType 3\
             /Domain[{domain}]/Functions[{functions}]/Bounds[{bounds}]/Encode[{encode}]>>>>>>",
            matrix(to_page * self.space),
            self.kind,
            self.coords,
        )
    }
}

fn corners(r: Rect) -> [Point; 4] {
    [
        Point::new(r.x, r.y),
        Point::new(r.right(), r.y),
        Point::new(r.x, r.bottom()),
        Point::new(r.right(), r.bottom()),
    ]
}

/// The gradient as pieces that cover `seen`, or the base interval if it does not repeat.
fn pieces(
    stops: &[GradientStop],
    space: ColorSpace,
    extend: ExtendMode,
    seen: (f64, f64),
) -> Option<Vec<Piece>> {
    let (first, last) = (stops.first()?, stops.last()?);
    let (start, end) = (f64::from(first.offset), f64::from(last.offset));
    let period = end - start;
    if !period.is_finite() || !seen.0.is_finite() || !seen.1.is_finite() {
        return None;
    }
    let mut out = Vec::new();
    if extend == ExtendMode::Pad {
        let (low, high) = (start.min(0.0), end.max(1.0));
        let even = |from: f64, to: f64, color: Color| Piece {
            from,
            to,
            a: color,
            b: color,
        };
        if low < start {
            out.push(even(low, start, first.color));
        }
        for pair in stops.windows(2) {
            between(pair, space, |t| t, &mut out);
        }
        if end < high {
            out.push(even(end, high, last.color));
        }
        return (!out.is_empty() && out.len() <= MOST_PIECES).then_some(out);
    }
    if period <= 0.0 {
        return None;
    }
    let (low, high) = (
        ((seen.0 - start) / period).floor(),
        ((seen.1 - start) / period).ceil().max(1.0),
    );
    if (high - low) * stops.len() as f64 > MOST_PIECES as f64 {
        return None;
    }
    for n in low as i64..high as i64 {
        let shift = n as f64 * period;
        if extend == ExtendMode::Reflect && n.rem_euclid(2) == 1 {
            let mirrored = |t: f64| start + end - t + shift;
            for pair in stops.windows(2).rev() {
                between(&[pair[1], pair[0]], space, mirrored, &mut out);
            }
        } else {
            for pair in stops.windows(2) {
                between(pair, space, |t| t + shift, &mut out);
            }
        }
    }
    (!out.is_empty() && out.len() <= MOST_PIECES).then_some(out)
}

fn between(
    pair: &[GradientStop],
    space: ColorSpace,
    place: impl Fn(f64) -> f64,
    out: &mut Vec<Piece>,
) {
    let (a, b) = (pair[0], pair[1]);
    let (from, to) = (place(f64::from(a.offset)), place(f64::from(b.offset)));
    // Two stops in one place are an edge, which the pieces beside it make.
    if to - from <= 1e-7 {
        return;
    }
    let even = a.color == b.color || (space == ColorSpace::Srgb && a.color.a == b.color.a);
    let steps = if even { 1 } else { STEPS };
    let mix = |n: usize| {
        let t = n as f32 / steps as f32;
        match (n, space) {
            (0, _) => a.color,
            (n, _) if n == steps => b.color,
            (_, ColorSpace::Srgb) => a.color.mix(b.color, t),
            (_, ColorSpace::Oklch) => a.color.mix_oklch(b.color, t),
        }
    };
    for n in 0..steps {
        let at = |n: usize| from + (to - from) * n as f64 / steps as f64;
        let (mut c, mut d) = (mix(n), mix(n + 1));
        // What cannot be seen has no color, so it must not tint its neighbor.
        if c.a <= 0.0 {
            c = d.with_alpha(0.0);
        } else if d.a <= 0.0 {
            d = c.with_alpha(0.0);
        }
        out.push(Piece {
            from: at(n),
            to: at(n + 1),
            a: c,
            b: d,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::LinearGradient;
    use std::sync::Arc;

    fn linear(extend: ExtendMode, stops: &[(f32, Color)]) -> Brush {
        let stops: Vec<_> = stops
            .iter()
            .map(|&(t, c)| GradientStop::new(t, c))
            .collect();
        let mut g = LinearGradient::new(Point::ZERO, Point::new(10.0, 0.0), stops);
        g.extend = extend;
        Brush::Linear(Arc::new(g))
    }

    const AREA: Rect = Rect::new(-10.0, 0.0, 45.0, 5.0);

    #[test]
    fn repeats_cover_what_is_seen_without_gaps() {
        let stops = [
            (0.0, Color::BLACK),
            (0.5, Color::WHITE),
            (1.0, Color::BLACK),
        ];
        for extend in [ExtendMode::Repeat, ExtendMode::Reflect] {
            let shade = Shade::new(&linear(extend, &stops), AREA).expect("shading");
            let (first, last) = (shade.pieces[0], shade.pieces[shade.pieces.len() - 1]);
            assert!(first.from <= -1.0 && last.to >= 3.5, "{first:?} {last:?}");
            for pair in shade.pieces.windows(2) {
                assert!((pair[0].to - pair[1].from).abs() < 1e-9);
                assert_eq!(pair[0].b, pair[1].a);
            }
        }
        let tiny = LinearGradient {
            extend: ExtendMode::Repeat,
            ..LinearGradient::new(
                Point::ZERO,
                Point::new(1e-3, 0.0),
                [
                    GradientStop::new(0.0, Color::BLACK),
                    GradientStop::new(1.0, Color::WHITE),
                ],
            )
        };
        assert!(Shade::new(&Brush::Linear(Arc::new(tiny)), AREA).is_none());
    }

    #[test]
    fn fading_out_keeps_the_color_and_edges_stay_hard() {
        let red = Color::rgb8(255, 0, 0);
        let fade = linear(ExtendMode::Pad, &[(0.0, red), (1.0, Color::TRANSPARENT)]);
        let shade = Shade::new(&fade, AREA).expect("shading");
        assert_eq!(shade.alpha(), None);
        assert!(shade.pieces.iter().all(|p| p.a.r == 1.0 && p.b.r == 1.0));
        let hard = linear(
            ExtendMode::Pad,
            &[
                (0.0, red),
                (0.5, red),
                (0.5, Color::WHITE),
                (1.0, Color::WHITE),
            ],
        );
        let shade = Shade::new(&hard, AREA).expect("shading");
        assert_eq!(shade.pieces.len(), 2);
        assert_eq!(shade.alpha(), Some(1.0));
    }
}
