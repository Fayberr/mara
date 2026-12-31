use crate::Image;
use mara_types::{Affine, Color, Point};
use std::sync::Arc;

/// Paint in the local coordinates of the operation that uses it.
#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(Color),
    Linear(Arc<LinearGradient>),
    Radial(Arc<RadialGradient>),
    Conic(Arc<ConicGradient>),
    Image(Arc<ImagePattern>),
}

impl From<Color> for Brush {
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

/// The interpolation space for gradient stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    /// Premultiplied sRGB.
    #[default]
    Srgb,
    Oklch,
}

/// Behavior outside the gradient or image's base interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ExtendMode {
    #[default]
    Pad,
    Repeat,
    Reflect,
}

/// A gradient stop at a normalized position along the gradient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}

impl GradientStop {
    pub const fn new(offset: f32, color: Color) -> Self {
        Self { offset, color }
    }
}

/// A gradient from start at offset 0 to end at offset 1.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearGradient {
    pub start: Point,
    pub end: Point,
    /// Stops in nondecreasing offset order.
    pub stops: Arc<[GradientStop]>,
    pub space: ColorSpace,
    pub extend: ExtendMode,
}

impl LinearGradient {
    pub fn new(start: Point, end: Point, stops: impl Into<Arc<[GradientStop]>>) -> Self {
        Self {
            start,
            end,
            stops: stops.into(),
            space: ColorSpace::Srgb,
            extend: ExtendMode::Pad,
        }
    }
}

/// A gradient from the center, or from a circle of its own, at offset 0 to the radius at
/// offset 1.
#[derive(Clone, Debug, PartialEq)]
pub struct RadialGradient {
    pub center: Point,
    /// Horizontal radius at offset 1.
    pub radius: f32,
    /// Vertical radius divided by horizontal radius (`1.0` for a circle).
    pub aspect: f32,
    /// The center and horizontal radius of the circle at offset 0, when that is not just the
    /// center. It has the same aspect. If neither circle lies within the other, nothing is
    /// painted outside the cone that touches both.
    pub focus: Option<(Point, f32)>,
    /// Stops in nondecreasing offset order.
    pub stops: Arc<[GradientStop]>,
    pub space: ColorSpace,
    pub extend: ExtendMode,
}

impl RadialGradient {
    /// A circular radial gradient.
    pub fn new(center: Point, radius: f32, stops: impl Into<Arc<[GradientStop]>>) -> Self {
        Self {
            center,
            radius,
            aspect: 1.0,
            focus: None,
            stops: stops.into(),
            space: ColorSpace::Srgb,
            extend: ExtendMode::Pad,
        }
    }

    /// An elliptical radial gradient with separate horizontal and vertical radii.
    pub fn ellipse(
        center: Point,
        radius_x: f32,
        radius_y: f32,
        stops: impl Into<Arc<[GradientStop]>>,
    ) -> Self {
        let aspect = if radius_x > 0.0 && radius_x.is_finite() {
            radius_y / radius_x
        } else {
            1.0
        };
        Self {
            center,
            radius: radius_x,
            aspect,
            focus: None,
            stops: stops.into(),
            space: ColorSpace::Srgb,
            extend: ExtendMode::Pad,
        }
    }
}

impl RadialGradient {
    /// Whether the gradient has a color everywhere.
    pub fn fills(&self) -> bool {
        let Some((from, start)) = self.focus else {
            return true;
        };
        let (x, y) = (
            self.center.x - from.x,
            (self.center.y - from.y) / self.aspect,
        );
        // Not at the very edge, where rounding decides.
        x.hypot(y) < (self.radius - start).abs() * 0.999
    }

    /// Where a point lies between the circle of [`focus`](Self::focus) and the end circle, and
    /// how fast that changes across and down. `None` where the gradient paints nothing.
    ///
    /// Of the circles between the two, and beyond them, that go through the point, it is the
    /// one furthest along, as on the web.
    pub fn between_circles(&self, at: Point) -> Option<(f32, Point)> {
        let (from, start) = self.focus?;
        let shape = CirclePair::new(self, from, start)?;
        shape.at(at.x - from.x, (at.y - from.y) / self.aspect)
    }
}

/// Two circles, seen from the center of the first with the aspect taken out.
struct CirclePair {
    x: f32,
    y: f32,
    start: f32,
    grow: f32,
    aspect: f32,
}

impl CirclePair {
    fn new(g: &RadialGradient, from: Point, start: f32) -> Option<Self> {
        let pair = Self {
            x: g.center.x - from.x,
            y: (g.center.y - from.y) / g.aspect,
            start,
            grow: g.radius - start,
            aspect: g.aspect,
        };
        let sound = start >= 0.0 && g.radius >= 0.0 && g.aspect > 0.0;
        (sound && pair.size() > 0.0 && pair.size().is_finite()).then_some(pair)
    }

    fn size(&self) -> f32 {
        self.x * self.x + self.y * self.y + self.grow * self.grow
    }

    /// Solves `|p - t * center| = start + t * grow` for the largest `t` with a radius.
    /// `two_circles` in common.wgsl is the same.
    fn at(&self, x: f32, y: f32) -> Option<(f32, Point)> {
        let a = self.x * self.x + self.y * self.y - self.grow * self.grow;
        let b = x * self.x + y * self.y + self.start * self.grow;
        let c = x * x + y * y - self.start * self.start;
        let disc = b * b - a * c;
        if disc < 0.0 {
            return None;
        }
        let root = disc.sqrt();
        let q = if b < 0.0 { b - root } else { b + root };
        let near = if q == 0.0 { 0.0 } else { c / q };
        // One circle touching the other from inside leaves a single answer.
        let far = if a.abs() <= 1e-6 * self.size() {
            near
        } else {
            q / a
        };
        let radius = |t: f32| self.start + t * self.grow;
        let t = [near.max(far), near.min(far)]
            .into_iter()
            .find(|&t| radius(t) >= 0.0)?;
        let (ex, ey) = (x - self.x * t, y - self.y * t);
        let run = ex * self.x + ey * self.y + radius(t) * self.grow;
        let share = if run == 0.0 { 0.0 } else { 1.0 / run };
        Some((t, Point::new(ex * share, ey * share / self.aspect)))
    }
}

/// A gradient sweeping clockwise once around its center.
#[derive(Clone, Debug, PartialEq)]
pub struct ConicGradient {
    pub center: Point,
    /// Offset-zero angle in radians, measured clockwise from the positive x axis.
    pub start_angle: f32,
    /// Stops in nondecreasing offset order.
    pub stops: Arc<[GradientStop]>,
    pub space: ColorSpace,
    pub extend: ExtendMode,
}

impl ConicGradient {
    pub fn new(center: Point, start_angle: f32, stops: impl Into<Arc<[GradientStop]>>) -> Self {
        Self {
            center,
            start_angle,
            stops: stops.into(),
            space: ColorSpace::Srgb,
            extend: ExtendMode::Pad,
        }
    }
}

/// Image sampling quality.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sampling {
    Nearest,
    #[default]
    Linear,
}

/// Paint sampled from an image, with independent horizontal and vertical extension.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePattern {
    pub image: Image,
    /// Maps image pixel coordinates into the operation's local space.
    pub transform: Affine,
    pub extend_x: ExtendMode,
    pub extend_y: ExtendMode,
    pub quality: Sampling,
}

impl ImagePattern {
    pub fn new(image: Image) -> Self {
        Self {
            image,
            transform: Affine::IDENTITY,
            extend_x: ExtendMode::Pad,
            extend_y: ExtendMode::Pad,
            quality: Sampling::Linear,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(from: (f32, f32), start: f32, radius: f32, aspect: f32) -> RadialGradient {
        let mut g = RadialGradient::ellipse(Point::new(40.0, 30.0), radius, radius * aspect, []);
        g.focus = Some((Point::new(from.0, from.1), start));
        g
    }

    #[test]
    fn a_point_lies_on_the_circle_it_is_said_to_and_the_slope_is_how_it_changes() {
        for (from, start, radius, aspect, all) in [
            ((30.0, 26.0), 0.0, 25.0, 1.0, true),
            ((30.0, 26.0), 5.0, 25.0, 0.5, true),
            ((45.0, 30.0), 25.0, 10.0, 1.0, true),
            // Touching from inside.
            ((30.0, 30.0), 0.0, 10.0, 1.0, false),
            // Apart, and as large as each other.
            ((5.0, 30.0), 4.0, 12.0, 1.0, false),
            ((10.0, 20.0), 8.0, 8.0, 1.0, false),
        ] {
            let g = pair(from, start, radius, aspect);
            assert_eq!(g.fills(), all, "{from:?} {start} {radius}");
            let mut missing = 0;
            for i in 0..400 {
                let at = Point::new((i % 20) as f32 * 4.3, (i / 20) as f32 * 3.1);
                let Some((t, slope)) = g.between_circles(at) else {
                    missing += 1;
                    continue;
                };
                let (cx, cy) = (from.0 + (40.0 - from.0) * t, from.1 + (30.0 - from.1) * t);
                let r = start + (radius - start) * t;
                let apart = (at.x - cx).hypot((at.y - cy) / aspect);
                assert!(
                    r >= 0.0 && (apart - r).abs() <= 1e-2 * (1.0 + r),
                    "{at:?} {t}"
                );
                let next = |x, y| g.between_circles(Point::new(at.x + x, at.y + y));
                let steps = [(next(0.02, 0.0), slope.x), (next(0.0, 0.02), slope.y)];
                for (next, slope) in steps {
                    // Not at the apex or along the edge of the cone, where it changes at once.
                    if let Some((next, _)) = next
                        && slope.abs() < 0.3
                        && t.abs() < 5.0
                    {
                        assert!(((next - t) / 0.02 - slope).abs() < 0.05, "{at:?} {slope}");
                    }
                }
            }
            assert_eq!(missing == 0, all, "{from:?} {missing}");
        }
    }

    #[test]
    fn circles_that_make_no_gradient_paint_nothing() {
        let at = Point::new(41.0, 32.0);
        for g in [
            pair((40.0, 30.0), 10.0, 10.0, 1.0),
            pair((30.0, 30.0), -1.0, 10.0, 1.0),
            pair((30.0, 30.0), 0.0, f32::NAN, 1.0),
            pair((30.0, 30.0), 0.0, 10.0, 0.0),
        ] {
            assert!(g.between_circles(at).is_none() && !g.fills(), "{g:?}");
        }
    }
}
