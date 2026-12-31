use crate::{Point, Rect};
use std::ops::Mul;

/// A 2D affine transform in CSS order: a, b, c, d, e, f.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub [f32; 6]);

impl Affine {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub const fn new(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Self {
        Self([a, b, c, d, e, f])
    }

    pub const fn translate(x: f32, y: f32) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    pub const fn scale(x: f32, y: f32) -> Self {
        Self::new(x, 0.0, 0.0, y, 0.0, 0.0)
    }

    /// Positive angles in radians turn clockwise in y-down coordinates.
    pub fn rotate(radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::new(cos, sin, -sin, cos, 0.0, 0.0)
    }

    /// Shears x by `tan(x_radians) * y` and y by `tan(y_radians) * x`.
    pub fn skew(x_radians: f32, y_radians: f32) -> Self {
        Self::new(1.0, y_radians.tan(), x_radians.tan(), 1.0, 0.0, 0.0)
    }

    /// Applies this transform followed by the supplied transform.
    pub fn then(self, next: Self) -> Self {
        next * self
    }

    pub fn transform_point(self, point: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point::new(a * point.x + c * point.y + e, b * point.x + d * point.y + f)
    }

    /// Returns the axis-aligned bounds of the transformed corners.
    pub fn transform_rect(self, rect: Rect) -> Rect {
        let [a, b, c, d, _, _] = self.0;
        let origin = self.transform_point(rect.origin());
        let (xx, xy) = (a * rect.width, b * rect.width);
        let (yx, yy) = (c * rect.height, d * rect.height);
        Rect::new(
            origin.x + xx.min(0.0) + yx.min(0.0),
            origin.y + xy.min(0.0) + yy.min(0.0),
            xx.abs() + yx.abs(),
            xy.abs() + yy.abs(),
        )
    }

    /// Returns the inverse when its coefficients are finite and representable.
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0.map(f64::from);
        let det = a * d - b * c;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let inverse =
            [d, -b, -c, a, c * f - d * e, b * e - a * f].map(|value| (value / det) as f32);
        inverse
            .iter()
            .all(|value| value.is_finite())
            .then_some(Self(inverse))
    }
}

impl Default for Affine {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mul for Affine {
    type Output = Self;

    /// Matrix product, applying the right-hand transform first.
    fn mul(self, rhs: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = rhs.0;
        Self::new(
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        )
    }
}

/// A row-major projective matrix acting on the homogeneous vector (x, y, 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Homography(pub [f32; 9]);

impl Homography {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

    pub const fn new(matrix: [f32; 9]) -> Self {
        Self(matrix)
    }

    /// Projects a point, returning `None` at the horizon or for non-finite results.
    pub fn transform_point(self, point: Point) -> Option<Point> {
        let [a, b, c, d, e, f, g, h, i] = self.0.map(f64::from);
        let (x, y) = (f64::from(point.x), f64::from(point.y));
        let w = g * x + h * y + i;
        if w == 0.0 || !w.is_finite() {
            return None;
        }
        let point = Point::new(
            ((a * x + b * y + c) / w) as f32,
            ((d * x + e * y + f) / w) as f32,
        );
        (point.x.is_finite() && point.y.is_finite()).then_some(point)
    }

    /// Applies this projection followed by the supplied projection.
    pub fn then(self, next: Self) -> Self {
        next * self
    }

    /// Returns the inverse when its coefficients are finite and representable.
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f, g, h, i] = self.0.map(f64::from);
        let adjugate = [
            e * i - f * h,
            c * h - b * i,
            b * f - c * e,
            f * g - d * i,
            a * i - c * g,
            c * d - a * f,
            d * h - e * g,
            b * g - a * h,
            a * e - b * d,
        ];
        let det = a * adjugate[0] + b * adjugate[3] + c * adjugate[6];
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let inverse = adjugate.map(|value| (value / det) as f32);
        inverse
            .iter()
            .all(|value| value.is_finite())
            .then_some(Self(inverse))
    }
}

impl Default for Homography {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl From<Affine> for Homography {
    fn from(transform: Affine) -> Self {
        let [a, b, c, d, e, f] = transform.0;
        Self([a, c, e, b, d, f, 0.0, 0.0, 1.0])
    }
}

impl Mul for Homography {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        Self(std::array::from_fn(|index| {
            let row = index / 3 * 3;
            let col = index % 3;
            (0..3).map(|k| self.0[row + k] * rhs.0[k * 3 + col]).sum()
        }))
    }
}

/// Builds a 3D transform for a flat layer starting at z = 0.
///
/// Model operations apply in call order. Perspective is the final camera projection,
/// independent of when its distance is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform3d {
    model: [[f32; 4]; 4],
    inverse_distance: f32,
}

impl Transform3d {
    pub const fn new() -> Self {
        Self {
            model: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            inverse_distance: 0.0,
        }
    }

    /// Places the camera at a positive z distance in pixels.
    /// A non-positive or non-finite distance selects orthographic projection.
    pub fn perspective(mut self, distance: f32) -> Self {
        self.inverse_distance = if distance > 0.0 && distance.is_finite() {
            distance.recip()
        } else {
            0.0
        };
        self
    }

    /// Rotates about the x axis in radians.
    pub fn rotate_x(self, radians: f32) -> Self {
        self.rotate_axes(1, 2, radians)
    }

    /// Rotates about the y axis in radians.
    pub fn rotate_y(self, radians: f32) -> Self {
        self.rotate_axes(2, 0, radians)
    }

    /// Rotates about the z axis in radians.
    pub fn rotate_z(self, radians: f32) -> Self {
        self.rotate_axes(0, 1, radians)
    }

    fn rotate_axes(mut self, a: usize, b: usize, radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        for col in 0..4 {
            let (x, y) = (self.model[a][col], self.model[b][col]);
            self.model[a][col] = cos * x - sin * y;
            self.model[b][col] = sin * x + cos * y;
        }
        self
    }

    pub fn translate(mut self, x: f32, y: f32, z: f32) -> Self {
        self.model[0][3] += x;
        self.model[1][3] += y;
        self.model[2][3] += z;
        self
    }

    pub fn scale(mut self, x: f32, y: f32, z: f32) -> Self {
        for (row, factor) in self.model.iter_mut().zip([x, y, z]) {
            for value in row {
                *value *= factor;
            }
        }
        self
    }

    /// Restricts the model and camera to input points on the layer's z = 0 plane.
    pub fn to_homography(self) -> Homography {
        self.project_at(Point::ZERO)
    }

    /// Projects onto z = 0 with the camera offset from the model origin.
    pub fn project_at(self, offset: Point) -> Homography {
        let [x, y, z, _] = self.model;
        let p = self.inverse_distance;
        let w = [-z[0] * p, -z[1] * p, -z[3] * p];
        Homography([
            x[0] + offset.x * w[0],
            x[1] + offset.x * w[1],
            x[3] + offset.x * w[2],
            y[0] + offset.y * w[0],
            y[1] + offset.y * w[1],
            y[3] + offset.y * w[2],
            w[0],
            w[1],
            1.0 + w[2],
        ])
    }

    /// Whether the model plane's front faces away from the camera at `offset`.
    pub fn is_back_facing(self, offset: Point) -> bool {
        let [x, y, z, _] = self.model;
        // The inverse transpose gives the direction of the front even if the
        // model includes a reflection across x or y. Its third column is the
        // cross product of the model's first two columns, divided by det.
        let nx = y[0] * z[1] - z[0] * y[1];
        let ny = z[0] * x[1] - x[0] * z[1];
        let nz = x[0] * y[1] - y[0] * x[1];
        let determinant = nx * x[2] + ny * y[2] + nz * z[2];
        let towards_camera = nz
            + self.inverse_distance * (nx * (offset.x - x[3]) + ny * (offset.y - y[3]) - nz * z[3]);
        (determinant > 0.0 && towards_camera < 0.0) || (determinant < 0.0 && towards_camera > 0.0)
    }
}

impl Default for Transform3d {
    fn default() -> Self {
        Self::new()
    }
}

impl From<Transform3d> for Homography {
    fn from(transform: Transform3d) -> Self {
        transform.to_homography()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_3;

    fn assert_point(actual: Point, expected: Point) {
        assert!(
            (actual.x - expected.x).abs() < 0.0001,
            "{actual:?} != {expected:?}"
        );
        assert!(
            (actual.y - expected.y).abs() < 0.0001,
            "{actual:?} != {expected:?}"
        );
    }

    #[test]
    fn affine_inverse_and_order() {
        let point = Point::new(1.5, 6.0);
        let affine = Affine::scale(2.0, 3.0).then(Affine::translate(5.0, -4.0));
        assert_point(affine.transform_point(point), Point::new(8.0, 14.0));
        let affine = affine.then(Affine::rotate(FRAC_PI_3));
        assert_point(
            affine
                .inverse()
                .expect("invertible")
                .transform_point(affine.transform_point(point)),
            point,
        );
        assert!(Affine::scale(0.0, 1.0).inverse().is_none());
    }

    #[test]
    fn shifted_camera_changes_view_without_moving_the_hinge() {
        let tilt = Transform3d::new().rotate_y(FRAC_PI_3).perspective(100.0);
        let offset = Point::new(0.0, 20.0);
        let matrix = tilt.project_at(offset);
        assert_point(
            matrix.transform_point(Point::ZERO).expect("hinge"),
            Point::ZERO,
        );
        let point = Point::new(30.0, 0.0);
        let w = 1.0 + point.x * FRAC_PI_3.sin() / 100.0;
        assert_point(
            matrix.transform_point(point).expect("front"),
            Point::new(15.0 / w, offset.y * (1.0 - w.recip())),
        );

        assert!(!tilt.is_back_facing(offset));
        assert!(tilt.rotate_y(FRAC_PI_3).is_back_facing(offset));
        assert!(!tilt.scale(-1.0, 1.0, 1.0).is_back_facing(offset));
    }

    #[test]
    fn perspective_rotation_projects_and_inverts() {
        let point = Point::new(30.0, 20.0);
        let projection = Transform3d::new()
            .perspective(100.0)
            .rotate_y(FRAC_PI_3)
            .translate(4.0, 0.0, 10.0)
            .to_homography();
        let w = 1.0 - (10.0 - point.x * FRAC_PI_3.sin()) / 100.0;
        let mapped = projection
            .transform_point(point)
            .expect("in front of camera");
        assert_point(mapped, Point::new((19.0) / w, 20.0 / w));
        let back = projection
            .inverse()
            .expect("invertible")
            .transform_point(mapped);
        assert_point(back.expect("finite result"), point);

        let at_camera = Transform3d::new().translate(0.0, 0.0, 4.0).perspective(4.0);
        assert_eq!(at_camera.to_homography().transform_point(point), None);
    }
}
