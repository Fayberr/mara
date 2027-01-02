use crate::coverage::rasterize;
use crate::path::AlphaMask;
use crate::shape::Round;
use crate::storage::{Cache, area, intersect};
use mara_scene::{BorderStyle, FillRule, LineJoin, Path, Stroke};
use mara_types::{Affine, IntRect, Point};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    style: u8,
    box_geometry: [u32; 17],
    transform: [u32; 6],
    region: (i32, i32, i32, i32),
}

pub(crate) type PatternCache = Cache<Key, Option<Arc<Vec<u8>>>>;

pub(crate) fn cached_mask(
    cache: &mut PatternCache,
    style: BorderStyle,
    mut middle: Round,
    widths: [f32; 4],
    mut transform: Affine,
    bounds: IntRect,
    visible: IntRect,
) -> Option<AlphaMask> {
    let rect = if area(bounds) <= 128 * 1024 {
        bounds
    } else {
        const TILE: i32 = 128;
        let floor = |n: i32| n.div_euclid(TILE) * TILE;
        let ceil = |n: i32| floor(n.saturating_add(TILE - 1));
        intersect(
            bounds,
            IntRect::from_ltrb(
                floor(visible.x),
                floor(visible.y),
                ceil(visible.right()),
                ceil(visible.bottom()),
            ),
        )
    };
    let mut local = rect;
    if let [1.0, 0.0, 0.0, 1.0, x, y] = transform.0 {
        middle.rect.x += x - rect.x as f32;
        middle.rect.y += y - rect.y as f32;
        transform = Affine::IDENTITY;
        local.x = 0;
        local.y = 0;
    }
    let r = middle.rect;
    let [rx1, rx2, rx3, rx4] = middle.rx;
    let [ry1, ry2, ry3, ry4] = middle.ry;
    let [t, rt, b, l] = widths;
    let key = Key {
        style: style as u8,
        box_geometry: [
            r.x,
            r.y,
            r.width,
            r.height,
            rx1,
            rx2,
            rx3,
            rx4,
            ry1,
            ry2,
            ry3,
            ry4,
            middle.smoothing(),
            t,
            rt,
            b,
            l,
        ]
        .map(f32::to_bits),
        transform: transform.0.map(f32::to_bits),
        region: (local.x, local.y, local.width, local.height),
    };
    let alpha = if let Some(alpha) = cache.get(&key) {
        alpha.clone()
    } else {
        let alpha = mask(style, middle, widths, transform, local).map(Arc::new);
        let bytes = alpha.as_ref().map_or(0, |alpha| alpha.capacity());
        cache.insert(key, alpha.clone(), bytes);
        alpha
    };
    alpha.map(|alpha| AlphaMask::without_runs(rect, alpha))
}

fn segment_lengths(points: &[Point]) -> Vec<f64> {
    points
        .windows(2)
        .map(|p| f64::from(p[1].x - p[0].x).hypot(f64::from(p[1].y - p[0].y)))
        .collect()
}

/// Dash and gap of one side, following the proportions browsers use: short
/// dashes on wide borders, long ones on thin borders. A sharp end starts with a
/// whole dash, a round end with half a dash that its neighbor completes.
/// `None` means the side is too short to be broken up.
fn dashes(width: f64, length: f64, sharp: [bool; 2]) -> Option<(f64, f64)> {
    let (dash, gap) = if width >= 3.0 {
        (2.0 * width, width)
    } else {
        (3.0 * width, 2.0 * width)
    };
    let period = dash + gap;
    let halves = match sharp {
        [true, true] => {
            if length <= dash {
                return None;
            }
            if length <= dash + period {
                let fit = length / (dash + period);
                return Some((dash * fit, gap * fit));
            }
            // Keep the dash and pick the number of dashes whose gap is
            // closest to the wanted one.
            let fewer = ((length + gap) / period).floor();
            let gap_of = |count: f64| (length - count * dash) / (count - 1.0);
            let (wide, narrow) = (gap_of(fewer), gap_of(fewer + 1.0));
            let best = if narrow <= 0.0 || (wide - gap).abs() < (narrow - gap).abs() {
                wide
            } else {
                narrow
            };
            return Some((dash, best));
        }
        [false, false] => 0.0,
        _ => dash / period * 0.5,
    };
    let count = (length / period - halves).round().max(1.0);
    let fit = length / ((count + halves) * period);
    Some((dash * fit, gap * fit))
}

pub(crate) fn mask(
    style: BorderStyle,
    middle: Round,
    widths: [f32; 4],
    transform: Affine,
    rect: IntRect,
) -> Option<Vec<u8>> {
    let outline = outline(style, middle, widths, transform);
    rasterize(&outline, FillRule::NonZero, transform, rect)
}

/// Builds the painted bands as geometry so dots and dash ends maintain their
/// area under translation and rotation. All sides share one winding outline.
#[inline(always)]
pub(crate) fn outline(
    style: BorderStyle,
    middle: Round,
    widths: [f32; 4],
    transform: Affine,
) -> Path {
    let r = middle.rect;
    let [a, b, c, d, _, _] = transform.0.map(f64::from);
    let scale = (a * a + b * b + c * c + d * d).sqrt();
    let vertices = [
        (r.x, r.y),
        (r.right(), r.y),
        (r.right(), r.bottom()),
        (r.x, r.bottom()),
    ];
    let signs = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let smoothing = f64::from(middle.smoothing());
    let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * smoothing;
    let corner = |i: usize, t: f64| {
        let (sx, sy) = signs[i];
        let (x, y) = vertices[i];
        let (rx, ry) = (middle.rx[i], middle.ry[i]);
        let axis = |t: f64| 1.0 + ((3.0 * k - 3.0) + (2.0 - 3.0 * k) * t) * t * t;
        let (u, v) = if smoothing == 0.0 {
            let (s, c) = (t * FRAC_PI_2).sin_cos();
            (c, s)
        } else {
            (axis(t), axis(1.0 - t))
        };
        let (u, v) = if i.is_multiple_of(2) { (u, v) } else { (v, u) };
        Point::new(
            x + sx * rx * (u as f32 - 1.0),
            y + sy * ry * (v as f32 - 1.0),
        )
    };
    let steps = |corner: usize, width: f32| {
        let radius = f64::from(middle.rx[corner].max(middle.ry[corner]));
        let device_width = f64::from(width) * scale;
        // A butt end follows the local tangent. Limit the chord angle as
        // well as the sagitta so a wide dash stays square on a tight curve.
        let tangent_steps = if style == BorderStyle::Dashed {
            (device_width * device_width * 4.0).ceil() as usize
        } else {
            1
        };
        let curve_steps = (radius * scale / 0.025).sqrt().ceil() as usize;
        tangent_steps.max(curve_steps).clamp(1, 2048)
    };

    let mut outline = Path::new();
    let mut paint = |path: &Path, stroke: &Stroke| {
        if let Some(part) = crate::stroke::outline(path, stroke, transform) {
            for verb in part.verbs() {
                match *verb {
                    mara_scene::PathVerb::MoveTo(p) => outline.move_to(p),
                    mara_scene::PathVerb::LineTo(p) => outline.line_to(p),
                    mara_scene::PathVerb::Close => outline.close(),
                    // The stroker emits flattened outlines.
                    _ => continue,
                };
            }
        }
    };
    let sharp = |i: usize| middle.rx[i] <= 0.0 || middle.ry[i] <= 0.0;
    for (side, width) in widths.into_iter().enumerate() {
        if width <= 0.0 {
            continue;
        }
        let next = (side + 1) % 4;
        let (n1, n2) = (steps(side, width), steps(next, width));
        let mut points: Vec<_> = (0..=n1)
            .map(|i| corner(side, 0.5 + 0.5 * i as f64 / n1 as f64))
            .chain((0..=n2).map(|i| corner(next, 0.5 * i as f64 / n2 as f64)))
            .collect();
        let mut stroke = Stroke::new(width);
        stroke.join = LineJoin::Round;
        let mut path = Path::new();
        if style == BorderStyle::Dotted {
            let lengths = segment_lengths(&points);
            let length: f64 = lengths.iter().sum();
            stroke.cap = mara_scene::LineCap::Round;
            let count = ((length / (2.0 * f64::from(width))).round() as usize).clamp(1, 8192);
            let mut segment = 0;
            let mut covered = 0.0;
            for i in 0..=count {
                let position = i as f64 * length / count as f64;
                while segment + 1 < lengths.len() && covered + lengths[segment] < position {
                    covered += lengths[segment];
                    segment += 1;
                }
                let t = if lengths[segment] > 0.0 {
                    ((position - covered) / lengths[segment]) as f32
                } else {
                    0.0
                };
                let (p, q) = (points[segment], points[segment + 1]);
                let dot = Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t);
                path.move_to(dot).line_to(dot);
            }
        } else {
            // At a sharp corner the side reaches the outer edge of the box.
            // The square both sides share is painted once, by the top or
            // bottom side, and the dashes of both start underneath it.
            let along = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][side];
            let shift = |p: Point, by: f32| Point::new(p.x + along.0 * by, p.y + along.1 * by);
            // A sharp corner is one point, however many chords asked for it.
            points.dedup();
            let ends = [(side, (side + 3) % 4, 1.0), (next, next, -1.0)];
            let mut skipped = [0.0f32; 2];
            for (end, (vertex, other, inward)) in ends.into_iter().enumerate() {
                if !sharp(vertex) {
                    continue;
                }
                let half = widths[other] * 0.5;
                let at = if end == 0 { 0 } else { points.len() - 1 };
                let vertex = points[at];
                points[at] = shift(vertex, inward * half);
                skipped[end] = widths[other];
                if side.is_multiple_of(2) && half > 0.0 {
                    let mut square = Path::new();
                    square
                        .move_to(shift(vertex, -inward * half))
                        .line_to(points[at]);
                    paint(&square, &stroke);
                }
            }
            let length: f64 = segment_lengths(&points).iter().sum();
            let full = length + f64::from(skipped[0] + skipped[1]);
            let dashes = dashes(f64::from(width), full, [sharp(side), sharp(next)]);
            if let Some((dash, gap)) = dashes {
                stroke.dashes = [dash as f32, gap as f32].into();
                let phase = if sharp(side) {
                    f64::from(skipped[0])
                } else {
                    dash * 0.5
                };
                stroke.dash_offset = phase as f32;
            }
            path.move_to(points[0]);
            for &p in &points[1..] {
                path.line_to(p);
            }
        }
        paint(&path, &stroke);
    }
    outline
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::Shape;
    use mara_types::{Insets, Rect};

    #[test]
    fn dashed_borders_fill_every_sharp_corner() {
        let area = IntRect::new(0, 0, 120, 70);
        let shape = Shape::rect(Rect::new(0.0, 0.0, 120.0, 70.0));
        let mask = crate::coverage::rasterize_border_pattern(
            shape,
            Insets::new(12.0, 12.0, 12.0, 12.0),
            BorderStyle::Dashed,
            Affine::IDENTITY,
            area,
        )
        .expect("mask");
        let at = |x: usize, y: usize| mask[y * 120 + x];
        for (x, y) in [
            (0, 0),
            (119, 0),
            (0, 69),
            (119, 69),
            (11, 11),
            (23, 0),
            (0, 23),
        ] {
            assert_eq!(at(x, y), 255, "{x},{y}");
        }
        // Four dashes of 24 across the top, two of 24 down the sides.
        assert_eq!((at(24, 0), at(31, 0), at(32, 0)), (0, 0, 255));
        assert_eq!((at(0, 24), at(0, 45), at(0, 46)), (0, 0, 255));
    }

    #[test]
    fn dash_proportions_follow_the_width() {
        assert_eq!(dashes(12.0, 120.0, [true; 2]), Some((24.0, 8.0)));
        assert_eq!(dashes(12.0, 70.0, [true; 2]), Some((24.0, 22.0)));
        assert_eq!(dashes(12.0, 20.0, [true; 2]), None);
    }
}
