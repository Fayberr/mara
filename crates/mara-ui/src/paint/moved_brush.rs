//! Taking brushes from one coordinate system to another, for what has no transform of its
//! own: masks, and lines whose path was transformed.

use mara_scene::{Brush, ColorSpace, ExtendMode, GradientStop, Image, ImageId, ImagePattern};
use mara_types::{Affine, Color, Point, Rect};
use std::f32::consts::TAU;
use std::sync::Arc;

/// Pixels across a mask that has to be drawn as a picture.
const BAKED: u32 = 192;

/// How much larger `m` makes everything, if it changes no angles or proportions.
pub(super) fn similarity(m: Affine) -> Option<f32> {
    let [a, b, c, d, _, _] = m.0;
    let (across, down) = (a.hypot(b), c.hypot(d));
    let near = |x: f32, y: f32| (x - y).abs() <= 1e-4 * across.max(down);
    let square = near(across, down) && (a * c + b * d).abs() <= 1e-4 * across * down;
    (square && across > 0.0 && across.is_finite()).then_some(across)
}

fn is_upright(m: Affine) -> bool {
    let [a, b, c, d, _, _] = m.0;
    b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0
}

/// Whether [`transform_brush`] can keep `brush` what it is.
pub(super) fn fits(brush: &Brush, m: Affine) -> bool {
    match brush {
        Brush::Solid(_) | Brush::Image(_) => true,
        Brush::Linear(_) => m.inverse().is_some(),
        Brush::Radial(g) => is_upright(m) || (g.aspect == 1.0 && similarity(m).is_some()),
        // Mirrored, it would run the other way.
        Brush::Conic(_) => {
            let [a, b, c, d, _, _] = m.0;
            similarity(m).is_some() && a * d - b * c > 0.0
        }
    }
}

/// Puts a brush where `m` moves what it paints. Only the opacity is kept right of a round
/// gradient that `m` slants or stretches out of its form, which is all a mask needs; `within`
/// is where it is looked at, before `m`.
pub(super) fn transform_brush(brush: &mut Brush, m: Affine, within: Rect) {
    if m == Affine::IDENTITY {
        return;
    }
    if !fits(brush, m) {
        *brush = baked(brush, m, within);
        return;
    }
    let [a, b, c, d, _, _] = m.0;
    match brush {
        Brush::Solid(_) => {}
        Brush::Linear(g) => {
            let g = Arc::make_mut(g);
            let line = Point::new(g.end.x - g.start.x, g.end.y - g.start.y);
            // The lines of equal color stay lines under any transform, but the direction
            // across them is that of the inverse transpose.
            let det = a * d - b * c;
            let across = Point::new(
                (d * line.x - b * line.y) / det,
                (a * line.y - c * line.x) / det,
            );
            let length2 = line.x * line.x + line.y * line.y;
            let across2 = across.x * across.x + across.y * across.y;
            g.start = m.transform_point(g.start);
            let share = if across2 > 0.0 {
                length2 / across2
            } else {
                0.0
            };
            g.end = Point::new(g.start.x + across.x * share, g.start.y + across.y * share);
        }
        Brush::Radial(g) => {
            let g = Arc::make_mut(g);
            g.center = m.transform_point(g.center);
            let across = a.hypot(b);
            g.radius *= across;
            if let Some((from, start)) = &mut g.focus {
                *from = m.transform_point(*from);
                *start *= across;
            }
            if g.aspect != 1.0 || similarity(m).is_none() {
                g.aspect *= d / a;
            }
        }
        Brush::Conic(g) => {
            let g = Arc::make_mut(g);
            g.center = m.transform_point(g.center);
            g.start_angle += b.atan2(a);
        }
        Brush::Image(pattern) => {
            let pattern = Arc::make_mut(pattern);
            pattern.transform = m * pattern.transform;
        }
    }
}

/// The opacity of a round gradient as a picture, which can be transformed in any way.
fn baked(brush: &Brush, m: Affine, within: Rect) -> Brush {
    if within.is_empty() || !within.width.is_finite() || !within.height.is_finite() {
        return Brush::Solid(Color::TRANSPARENT);
    }
    let step = Point::new(within.width / BAKED as f32, within.height / BAKED as f32);
    let pixels: Arc<[u32]> = (0..BAKED * BAKED)
        .map(|i| {
            let at = Point::new(
                within.x + ((i % BAKED) as f32 + 0.5) * step.x,
                within.y + ((i / BAKED) as f32 + 0.5) * step.y,
            );
            let alpha = alpha_at(brush, at).clamp(0.0, 1.0);
            ((alpha * 255.0).round() as u32) * 0x0101_0101
        })
        .collect();
    let image = Image::new(ImageId::unique(), (BAKED, BAKED), 0, pixels);
    let mut pattern = ImagePattern::new(image);
    pattern.transform = m * Affine::new(step.x, 0.0, 0.0, step.y, within.x, within.y);
    Brush::Image(Arc::new(pattern))
}

/// Opacity is mixed the same way in every color space.
fn alpha_at(brush: &Brush, at: Point) -> f32 {
    place_in(brush, at).map_or(0.0, |(stops, _, t)| alpha_of(stops, t))
}

/// The stops of a gradient and where between them a point is. `None` where a gradient paints
/// nothing, and for what is no gradient.
pub(super) fn place_in(brush: &Brush, at: Point) -> Option<(&[GradientStop], ColorSpace, f32)> {
    let (stops, space, extend, t) = match brush {
        Brush::Linear(g) => {
            let (x, y) = (g.end.x - g.start.x, g.end.y - g.start.y);
            let along = (at.x - g.start.x) * x + (at.y - g.start.y) * y;
            let length2 = x * x + y * y;
            let t = if length2 > 0.0 { along / length2 } else { 1.0 };
            (&g.stops, g.space, g.extend, t)
        }
        Brush::Radial(g) if g.focus.is_some() => {
            let (t, _) = g.between_circles(at)?;
            (&g.stops, g.space, g.extend, t)
        }
        Brush::Radial(g) => {
            let (x, y) = (at.x - g.center.x, (at.y - g.center.y) / g.aspect);
            (&g.stops, g.space, g.extend, x.hypot(y) / g.radius)
        }
        Brush::Conic(g) => {
            let angle = (at.y - g.center.y).atan2(at.x - g.center.x) - g.start_angle;
            (&g.stops, g.space, g.extend, angle.rem_euclid(TAU) / TAU)
        }
        Brush::Solid(_) | Brush::Image(_) => return None,
    };
    let t = match extend {
        ExtendMode::Pad => t.clamp(0.0, 1.0),
        ExtendMode::Repeat => t.rem_euclid(1.0),
        ExtendMode::Reflect => 1.0 - (t.rem_euclid(2.0) - 1.0).abs(),
    };
    Some((stops, space, t))
}

fn alpha_of(stops: &[GradientStop], t: f32) -> f32 {
    let after = stops.partition_point(|stop| stop.offset <= t);
    let (Some(last), Some(first)) = (stops.last(), stops.first()) else {
        return 0.0;
    };
    match (
        after.checked_sub(1).and_then(|i| stops.get(i)),
        stops.get(after),
    ) {
        (Some(a), Some(b)) => {
            let share = (t - a.offset) / (b.offset - a.offset);
            a.color.a + (b.color.a - a.color.a) * share
        }
        (None, _) => first.color.a,
        (_, None) => last.color.a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::{ConicGradient, LinearGradient, RadialGradient};

    fn stops() -> [GradientStop; 2] {
        [
            GradientStop::new(0.0, Color::BLACK.with_alpha(0.0)),
            GradientStop::new(1.0, Color::BLACK),
        ]
    }

    fn linear_share(g: &LinearGradient, p: Point) -> f32 {
        let (x, y) = (g.end.x - g.start.x, g.end.y - g.start.y);
        ((p.x - g.start.x) * x + (p.y - g.start.y) * y) / (x * x + y * y)
    }

    #[test]
    fn a_linear_gradient_keeps_its_place_under_any_transform() {
        let from = Point::new(3.0, 5.0);
        let g = LinearGradient::new(from, Point::new(20.0, 40.0), stops());
        let slanted = Affine::new(1.5, 0.4, -0.8, 0.7, 12.0, -3.0);
        let mut brush = Brush::Linear(Arc::new(g.clone()));
        transform_brush(&mut brush, slanted, Rect::new(0.0, 0.0, 50.0, 50.0));
        let Brush::Linear(moved) = brush else {
            panic!("still linear");
        };
        for p in [from, Point::new(0.0, 30.0), Point::new(17.0, 9.0)] {
            let there = linear_share(&moved, slanted.transform_point(p));
            assert!((there - linear_share(&g, p)).abs() < 1e-4);
        }
    }

    #[test]
    fn round_gradients_stay_what_they_are_when_turned_and_become_pictures_when_slanted() {
        let within = Rect::new(0.0, 0.0, 40.0, 20.0);
        let center = Point::new(20.0, 10.0);
        let turn = Affine::rotate(0.5) * Affine::scale(2.0, 2.0);
        let slant = Affine::new(1.0, 0.0, 0.5, 1.0, 0.0, 0.0);
        let radial = Brush::Radial(Arc::new(RadialGradient::new(center, 10.0, stops())));
        let conic = Brush::Conic(Arc::new(ConicGradient::new(center, 0.0, stops())));

        let mut brush = radial.clone();
        transform_brush(&mut brush, turn, within);
        assert!(matches!(&brush, Brush::Radial(g) if (g.radius - 20.0).abs() < 1e-4));
        let mut brush = conic.clone();
        transform_brush(&mut brush, turn, within);
        assert!(matches!(&brush, Brush::Conic(g) if (g.start_angle - 0.5).abs() < 1e-5));

        let mut g = RadialGradient::new(center, 10.0, stops());
        g.focus = Some((Point::new(16.0, 7.0), 2.0));
        let focused = Brush::Radial(Arc::new(g));
        let at = Point::new(22.0, 13.0);
        let share = |brush: &Brush, at| place_in(brush, at).expect("inside").2;
        for m in [turn, Affine::new(3.0, 0.0, 0.0, 0.5, 4.0, 9.0)] {
            let mut brush = focused.clone();
            transform_brush(&mut brush, m, within);
            let moved = share(&brush, m.transform_point(at));
            assert!((moved - share(&focused, at)).abs() < 1e-4, "{m:?}");
        }

        for original in [radial, conic, focused] {
            let mut brush = original.clone();
            transform_brush(&mut brush, slant, within);
            let Brush::Image(pattern) = brush else {
                panic!("a picture");
            };
            let p = Point::new(26.0, 12.0);
            let pixel = pattern.transform.inverse().expect("inverse");
            let q = pixel.transform_point(slant.transform_point(p));
            let pixel = pattern.image.pixels[(q.y as u32 * BAKED + q.x as u32) as usize];
            let alpha = (pixel >> 24) as f32 / 255.0;
            assert!((alpha - alpha_at(&original, p)).abs() < 0.03);
        }
    }
}
