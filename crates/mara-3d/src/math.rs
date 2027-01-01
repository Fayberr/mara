//! Places, turns and the matrices made of them. X points right, y up, and z toward the viewer.

use mara_ui::Animatable;
use std::ops::{Add, Mul, Neg, Sub};

/// A place or a direction. Everything that takes one also takes `(x, y, z)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const ONE: Self = Self::new(1.0, 1.0, 1.0);
    /// Up.
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// The same direction with length 1, or `other` if it has none.
    pub fn unit_or(self, other: Self) -> Self {
        let length = self.length();
        if length > 1e-12 && length.is_finite() {
            self * (1.0 / length)
        } else {
            other
        }
    }

    pub(crate) fn min(self, o: Self) -> Self {
        Self::new(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }

    pub(crate) fn max(self, o: Self) -> Self {
        Self::new(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }

    pub(crate) fn times(self, o: Self) -> Self {
        Self::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }

    pub(crate) fn array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
}

impl From<(f32, f32, f32)> for Vec3 {
    fn from((x, y, z): (f32, f32, f32)) -> Self {
        Self::new(x, y, z)
    }
}

impl From<[f32; 3]> for Vec3 {
    fn from([x, y, z]: [f32; 3]) -> Self {
        Self::new(x, y, z)
    }
}

/// The same in all three directions, for sizes.
impl From<f32> for Vec3 {
    fn from(v: f32) -> Self {
        Self::new(v, v, v)
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, by: f32) -> Self {
        Self::new(self.x * by, self.y * by, self.z * by)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        self * -1.0
    }
}

impl Animatable for Vec3 {
    fn to_numbers(&self) -> Vec<f32> {
        self.array().to_vec()
    }

    fn from_numbers(n: &[f32]) -> Self {
        Self::new(n[0], n[1], n[2])
    }
}

/// How something is turned. `a * b` turns by `b` first, then by `a`.
///
/// To move a turn smoothly, animate its angle: `turn_rx(move || Turn::y(angle.get()))`.
///
/// ```
/// use mara_3d::{Turn, Vec3};
///
/// // A quarter turn around the upright axis brings what points right to the back.
/// let turned = Turn::y(90.0).apply(Vec3::new(1.0, 0.0, 0.0));
/// assert!((turned - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-6);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

impl Default for Turn {
    fn default() -> Self {
        Self::NONE
    }
}

impl Turn {
    pub const NONE: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    /// From the four numbers of a quaternion, which may have any length.
    #[cfg(feature = "gltf")]
    pub(crate) fn from_numbers([x, y, z, w]: [f32; 4]) -> Self {
        let length = (x * x + y * y + z * z + w * w).sqrt();
        if !(length > 1e-10 && length.is_finite()) {
            return Self::NONE;
        }
        let by = 1.0 / length;
        Self {
            x: x * by,
            y: y * by,
            z: z * by,
            w: w * by,
        }
    }

    #[cfg(feature = "gltf")]
    pub(crate) fn numbers(self) -> [f32; 4] {
        [self.x, self.y, self.z, self.w]
    }

    /// Around `axis` by `degrees`, counterclockwise seen from where the axis points to.
    pub fn around(axis: impl Into<Vec3>, degrees: f32) -> Self {
        let (sin, cos) = (degrees.to_radians() * 0.5).sin_cos();
        let axis = axis.into().unit_or(Vec3::Y) * sin;
        Self {
            x: axis.x,
            y: axis.y,
            z: axis.z,
            w: cos,
        }
    }

    /// Nodding: around the axis that points right.
    pub fn x(degrees: f32) -> Self {
        Self::around((1.0, 0.0, 0.0), degrees)
    }

    /// Like a turntable: around the upright axis.
    pub fn y(degrees: f32) -> Self {
        Self::around((0.0, 1.0, 0.0), degrees)
    }

    /// Like a wheel seen from the front: around the axis toward the viewer.
    pub fn z(degrees: f32) -> Self {
        Self::around((0.0, 0.0, 1.0), degrees)
    }

    /// Where `v` is after the turn.
    pub fn apply(self, v: Vec3) -> Vec3 {
        let axis = Vec3::new(self.x, self.y, self.z);
        let t = axis.cross(v) * 2.0;
        v + t * self.w + axis.cross(t)
    }
}

impl Mul for Turn {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
    }
}

/// Place, turn and size together: three columns and an origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
    pub at: Vec3,
}

impl Placed {
    pub const HERE: Self = Self {
        x: Vec3::new(1.0, 0.0, 0.0),
        y: Vec3::new(0.0, 1.0, 0.0),
        z: Vec3::new(0.0, 0.0, 1.0),
        at: Vec3::ZERO,
    };

    pub fn new(at: Vec3, turn: Turn, size: Vec3) -> Self {
        Self {
            x: turn.apply(Self::HERE.x) * size.x,
            y: turn.apply(Self::HERE.y) * size.y,
            z: turn.apply(Self::HERE.z) * size.z,
            at,
        }
    }

    pub fn direction(&self, v: Vec3) -> Vec3 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }

    pub fn point(&self, v: Vec3) -> Vec3 {
        self.direction(v) + self.at
    }

    /// `inner` seen from outside of `self`.
    pub fn then(&self, inner: &Self) -> Self {
        Self {
            x: self.direction(inner.x),
            y: self.direction(inner.y),
            z: self.direction(inner.z),
            at: self.point(inner.at),
        }
    }

    /// Maps back, unless everything is pressed flat.
    pub fn inverse(&self) -> Option<Self> {
        let (a, b, c) = (
            self.y.cross(self.z),
            self.z.cross(self.x),
            self.x.cross(self.y),
        );
        let volume = self.x.dot(a);
        if volume == 0.0 || !volume.is_finite() {
            return None;
        }
        let by = 1.0 / volume;
        let (a, b, c) = (a * by, b * by, c * by);
        let back = Self {
            x: Vec3::new(a.x, b.x, c.x),
            y: Vec3::new(a.y, b.y, c.y),
            z: Vec3::new(a.z, b.z, c.z),
            at: Vec3::ZERO,
        };
        Some(Self {
            at: -back.direction(self.at),
            ..back
        })
    }
}

/// A full matrix in columns, for what the camera and the sun see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mat4(pub [[f32; 4]; 4]);

impl Mat4 {
    /// From the world to the view of somebody at `eye` who looks along `-back`.
    pub fn view(eye: Vec3, back: Vec3, up: Vec3) -> Self {
        let back = back.unit_or(Vec3::new(0.0, 0.0, 1.0));
        let side = Vec3::new(1.0, 0.0, 0.0);
        // Looking straight up or down, any side will do.
        let right = up
            .cross(back)
            .unit_or(side.cross(back).cross(side).unit_or(side));
        let right = if right.dot(back).abs() > 1e-3 {
            side
        } else {
            right
        };
        let up = back.cross(right);
        let column = |x: f32, y: f32, z: f32, w| [x, y, z, w];
        Self([
            column(right.x, up.x, back.x, 0.0),
            column(right.y, up.y, back.y, 0.0),
            column(right.z, up.z, back.z, 0.0),
            column(-right.dot(eye), -up.dot(eye), -back.dot(eye), 1.0),
        ])
    }

    /// Depth from 0 at `near` to 1 at `far`. `slope` is half the height seen at distance 1.
    pub fn perspective(slope: f32, aspect: f32, near: f32, far: f32) -> Self {
        let y = 1.0 / slope;
        let z = far / (near - far);
        Self([
            [y / aspect, 0.0, 0.0, 0.0],
            [0.0, y, 0.0, 0.0],
            [0.0, 0.0, z, -1.0],
            [0.0, 0.0, z * near, 0.0],
        ])
    }

    /// The same without perspective, for `half` the width and the height seen.
    pub fn flat(half: (f32, f32), near: f32, far: f32) -> Self {
        let z = 1.0 / (near - far);
        Self([
            [1.0 / half.0, 0.0, 0.0, 0.0],
            [0.0, 1.0 / half.1, 0.0, 0.0],
            [0.0, 0.0, z, 0.0],
            [0.0, 0.0, z * near, 1.0],
        ])
    }

    pub fn apply(&self, v: [f32; 4]) -> [f32; 4] {
        std::array::from_fn(|row| (0..4).map(|column| self.0[column][row] * v[column]).sum())
    }

    /// Applies `inner` first.
    pub fn then(&self, inner: &Self) -> Self {
        Self(inner.0.map(|column| self.apply(column)))
    }

    pub fn numbers(&self) -> impl Iterator<Item = f32> + '_ {
        self.0.iter().flatten().copied()
    }
}

/// The smallest upright box around something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Around {
    pub min: Vec3,
    pub max: Vec3,
}

impl Around {
    pub const NOTHING: Self = Self {
        min: Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        max: Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
    };

    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x
    }

    pub fn add(&mut self, point: Vec3) {
        self.min = self.min.min(point);
        self.max = self.max.max(point);
    }

    pub fn join(&mut self, other: &Self) {
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }

    pub fn middle(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// The box around this one after it was placed.
    pub fn placed(&self, place: &Placed) -> Self {
        let mut out = Self::NOTHING;
        if self.is_empty() {
            return out;
        }
        for i in 0..8 {
            let pick = |bit: u32, a: f32, b: f32| if i >> bit & 1 == 0 { a } else { b };
            out.add(place.point(Vec3::new(
                pick(0, self.min.x, self.max.x),
                pick(1, self.min.y, self.max.y),
                pick(2, self.min.z, self.max.z),
            )));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec3, b: impl Into<Vec3>) {
        let b = b.into();
        assert!((a - b).length() < 1e-5, "{a:?} {b:?}");
    }

    #[test]
    fn turns_follow_the_right_hand_and_their_order() {
        near(Turn::x(90.0).apply(Vec3::Y), (0.0, 0.0, 1.0));
        near(
            Turn::z(90.0).apply(Vec3::new(1.0, 0.0, 0.0)),
            (0.0, 1.0, 0.0),
        );
        let both = Turn::y(90.0) * Turn::z(90.0);
        near(both.apply(Vec3::new(1.0, 0.0, 0.0)), (0.0, 1.0, 0.0));
        let other = Turn::z(90.0) * Turn::y(90.0);
        near(other.apply(Vec3::new(1.0, 0.0, 0.0)), (0.0, 0.0, -1.0));
        assert_eq!(Turn::around(Vec3::ZERO, 0.0), Turn::NONE);
    }

    #[test]
    fn placing_scales_then_turns_then_moves_and_can_be_undone() {
        let place = Placed::new(
            Vec3::new(10.0, 0.0, 0.0),
            Turn::z(90.0),
            Vec3::new(2.0, 3.0, 1.0),
        );
        near(place.point(Vec3::new(1.0, 0.0, 0.0)), (10.0, 2.0, 0.0));
        near(place.point(Vec3::new(0.0, 1.0, 0.0)), (7.0, 0.0, 0.0));
        let outer = Placed::new(Vec3::Y, Turn::x(40.0), Vec3::from(0.5));
        let both = outer.then(&place);
        let point = Vec3::new(0.3, -2.0, 5.0);
        near(both.point(point), outer.point(place.point(point)));
        near(
            both.inverse().expect("not flat").point(both.point(point)),
            point,
        );
        let pressed = Placed::new(Vec3::ZERO, Turn::NONE, Vec3::new(1.0, 0.0, 1.0));
        assert_eq!(pressed.inverse(), None);
    }

    #[test]
    fn projections_keep_depth_between_zero_and_one() {
        let at = |m: &Mat4, z: f32| {
            let [_, y, z, w] = m.apply([0.0, 1.0, z, 1.0]);
            (y / w, z / w)
        };
        let deep = Mat4::perspective(0.5, 2.0, 1.0, 11.0);
        let flat = Mat4::flat((4.0, 2.0), 1.0, 11.0);
        for m in [&deep, &flat] {
            assert!(at(m, -1.0).1.abs() < 1e-6);
            assert!((at(m, -11.0).1 - 1.0).abs() < 1e-6);
        }
        // One unit up fills the half height at distance 2 with a slope of one half.
        assert!((at(&deep, -2.0).0 - 1.0).abs() < 1e-6);
        assert!((at(&flat, -2.0).0 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn looking_straight_down_still_has_a_side() {
        for back in [Vec3::Y, -Vec3::Y] {
            let view = Mat4::view(back * 5.0, back, Vec3::Y);
            let [x, y, z, _] = view.apply([0.0, 0.0, 0.0, 1.0]);
            assert!(x.abs() < 1e-5 && y.abs() < 1e-5 && (z + 5.0).abs() < 1e-5);
            let sides = [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]].map(|v| view.apply(v));
            for [x, y, z, _] in sides {
                assert!((Vec3::new(x, y, z).length() - 1.0).abs() < 1e-5);
            }
        }
    }
}
