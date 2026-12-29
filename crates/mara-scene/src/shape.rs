use crate::Path;
use mara_types::{Corners, Point, Rect};

/// A rectangular shape with individual corner radii and smoothing in 0..=1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radii: Corners,
    pub smoothing: f32,
}

impl Shape {
    pub const fn new(rect: Rect, radii: Corners, smoothing: f32) -> Self {
        Self {
            rect,
            radii,
            smoothing,
        }
    }

    pub const fn rect(rect: Rect) -> Self {
        Self::new(rect, Corners::ZERO, 0.0)
    }

    pub fn rounded(rect: Rect, radii: impl Into<Corners>) -> Self {
        Self::new(rect, radii.into(), 0.0)
    }

    /// Scales all radii by the same factor when two adjacent corners would overlap.
    pub fn normalized_radii(self) -> Corners {
        if self.rect.is_empty() {
            return Corners::ZERO;
        }
        let Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        } = self.radii;
        let [tl, tr, br, bl] = [top_left, top_right, bottom_right, bottom_left].map(|r| {
            if r.is_finite() {
                f64::from(r.max(0.0))
            } else {
                0.0
            }
        });
        let (width, height) = (f64::from(self.rect.width), f64::from(self.rect.height));
        let scale = 1.0_f64
            .min(width / (tl + tr))
            .min(width / (bl + br))
            .min(height / (tl + bl))
            .min(height / (tr + br));
        Corners::new(
            (tl * scale) as f32,
            (tr * scale) as f32,
            (br * scale) as f32,
            (bl * scale) as f32,
        )
    }

    /// Builds the shared clockwise outline for circular through squircle corners.
    pub fn to_path(self) -> Path {
        let mut path = Path::new();
        if self.rect.is_empty() {
            return path;
        }

        let [tl, tr, br, bl] = self.corners();
        let k = self.corner_control();
        let start = tl.end();
        path.move_to(start);
        let mut current = start;
        for corner in [tr, br, bl, tl] {
            let from = corner.start();
            if from != current && from != start {
                path.line_to(from);
            }
            if corner.radius > 0.0 {
                path.cubic_to(
                    corner.first_control(k),
                    corner.second_control(k),
                    corner.end(),
                );
            }
            current = corner.end();
        }
        path.close();
        path
    }

    /// Tests against the same Bézier outline used by `to_path`.
    pub fn contains(self, point: Point) -> bool {
        if !self.rect.contains(point) {
            return false;
        }
        self.corners()
            .into_iter()
            .all(|corner| corner.contains(point, self.corner_control()))
    }

    fn corner_control(self) -> f32 {
        const CIRCLE: f32 = 0.552_284_8;
        // A cubic with this handle passes through the fourth-power superellipse at 45°.
        const SQUIRCLE: f32 = 0.909_057_1;
        let smoothing = if self.smoothing.is_nan() {
            0.0
        } else {
            self.smoothing.clamp(0.0, 1.0)
        };
        CIRCLE + (SQUIRCLE - CIRCLE) * smoothing
    }

    fn corners(self) -> [Corner; 4] {
        let Rect { x: l, y: t, .. } = self.rect;
        let (r, b) = (self.rect.right(), self.rect.bottom());
        let Corners {
            top_left: tl,
            top_right: tr,
            bottom_right: br,
            bottom_left: bl,
        } = self.normalized_radii();
        [
            Corner::new(l, t, tl, 1.0, 1.0, true),
            Corner::new(r, t, tr, -1.0, 1.0, false),
            Corner::new(r, b, br, -1.0, -1.0, true),
            Corner::new(l, b, bl, 1.0, -1.0, false),
        ]
    }
}

impl From<Rect> for Shape {
    fn from(rect: Rect) -> Self {
        Self::rect(rect)
    }
}

struct Corner {
    vertex: Point,
    radius: f32,
    in_x: f32,
    in_y: f32,
    start_on_vertical: bool,
}

impl Corner {
    fn new(x: f32, y: f32, radius: f32, in_x: f32, in_y: f32, start_on_vertical: bool) -> Self {
        Self {
            vertex: Point::new(x, y),
            radius,
            in_x,
            in_y,
            start_on_vertical,
        }
    }

    fn point(&self, x: f32, y: f32) -> Point {
        Point::new(
            self.vertex.x + x * self.in_x * self.radius,
            self.vertex.y + y * self.in_y * self.radius,
        )
    }

    fn oriented_point(&self, along: f32, across: f32) -> Point {
        if self.start_on_vertical {
            self.point(across, along)
        } else {
            self.point(along, across)
        }
    }

    fn start(&self) -> Point {
        self.oriented_point(1.0, 0.0)
    }

    fn first_control(&self, k: f32) -> Point {
        self.oriented_point(1.0 - k, 0.0)
    }

    fn second_control(&self, k: f32) -> Point {
        self.oriented_point(0.0, 1.0 - k)
    }

    fn end(&self) -> Point {
        self.oriented_point(0.0, 1.0)
    }

    fn contains(&self, point: Point, k: f32) -> bool {
        let x = (point.x - self.vertex.x) * self.in_x;
        let y = (point.y - self.vertex.y) * self.in_y;
        if x >= self.radius || y >= self.radius {
            return true;
        }

        // In corner-local coordinates the curve is monotone in both axes.
        let (x, y) = (x / self.radius, y / self.radius);
        let cubic_axis = |t: f32| (1.0 + (3.0 * (1.0 - k) - 1.0) * t) * (1.0 - t).powi(2);
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..24 {
            let mid = (lo + hi) * 0.5;
            if cubic_axis(mid) > x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        y >= cubic_axis(1.0 - (lo + hi) * 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PathVerb;

    #[test]
    fn squircle_path_matches_hit_boundary() {
        let rect = Rect::new(0.0, 0.0, 100.0, 80.0);
        for (smoothing, diagonal) in [
            (0.0, 20.0 * (1.0 - 0.5_f32.sqrt())),
            (1.0, 20.0 * (1.0 - 0.5_f32.powf(0.25))),
        ] {
            let shape = Shape::new(rect, 20.0.into(), smoothing);
            let path = shape.to_path();
            assert_eq!(
                path.verbs().first(),
                Some(&PathVerb::MoveTo(Point::new(20.0, 0.0)))
            );
            assert_eq!(path.verbs().last(), Some(&PathVerb::Close));
            let segments: Vec<_> = path
                .verbs()
                .iter()
                .filter_map(|verb| match *verb {
                    PathVerb::CubicTo(a, b, c) => Some((a, b, c)),
                    _ => None,
                })
                .collect();
            assert_eq!(segments.len(), 4);
            let (a, b, end) = segments[0];
            let dy = (a.y * 3.0 + b.y * 3.0 + end.y) / 8.0;
            assert!((dy - diagonal).abs() < 0.001);
            for point in [
                Point::new(diagonal + 0.01, diagonal + 0.01),
                Point::new(100.0 - diagonal - 0.01, diagonal + 0.01),
                Point::new(diagonal + 0.01, 80.0 - diagonal - 0.01),
            ] {
                assert!(shape.contains(point));
            }
            assert!(!shape.contains(Point::new(diagonal - 0.01, diagonal - 0.01)));
        }
    }

    #[test]
    fn normalization_scales_all_corners_together() {
        let shape = Shape::rounded(
            Rect::new(0.0, 0.0, 60.0, 20.0),
            Corners::new(20.0, 10.0, 30.0, 0.0),
        );
        assert_eq!(shape.normalized_radii(), Corners::new(10.0, 5.0, 15.0, 0.0));
        assert!(shape.contains(Point::new(0.0, 19.0)));
        assert!(!shape.contains(Point::new(0.0, 0.0)));
        assert_eq!(shape.to_path().bounds(), Some(shape.rect));
    }

    #[test]
    fn rect_and_circle_are_closed_outlines() {
        let rect = Rect::new(1.0, 2.0, 3.0, 4.0);
        assert_eq!(
            Path::rect(rect).verbs(),
            &[
                PathVerb::MoveTo(rect.origin()),
                PathVerb::LineTo(Point::new(4.0, 2.0)),
                PathVerb::LineTo(Point::new(4.0, 6.0)),
                PathVerb::LineTo(Point::new(1.0, 6.0)),
                PathVerb::Close,
            ]
        );
        let circle = Path::circle(Point::new(3.0, 2.0), 5.0);
        assert_eq!(circle.verbs().len(), 6);
        assert_eq!(circle.bounds(), Some(Rect::new(-2.0, -3.0, 10.0, 10.0)));
        assert!(Path::circle(Point::ZERO, -1.0).is_empty());
    }
}
