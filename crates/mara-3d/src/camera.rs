//! Where a scene is seen from.

use crate::math::{Mat4, Vec3};
use mara_ui::Animatable;

/// Where the viewer is and what they look at.
///
/// ```
/// use mara_3d::Camera;
///
/// let deep = Camera::new((3.0, 2.0, 4.0), (0.0, 0.0, 0.0)).angle(35.0);
/// // Without perspective: what is 2 high fills the element, near or far.
/// let flat = Camera::new((3.0, 2.0, 4.0), (0.0, 0.0, 0.0)).flat(2.0);
/// # assert_ne!(deep, flat);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub at: Vec3,
    pub target: Vec3,
    /// What points up in the picture.
    pub up: Vec3,
    pub view: View,
    /// Nothing nearer than the first or farther than the second is drawn.
    pub range: (f32, f32),
}

/// How a camera turns distance into size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    /// Farther things look smaller. The angle in degrees from the bottom to the top.
    Deep(f32),
    /// Sizes stay. The height seen.
    Flat(f32),
}

impl Default for Camera {
    fn default() -> Self {
        Self::new((3.0, 2.0, 4.0), Vec3::ZERO)
    }
}

impl Camera {
    /// At `at`, looking at `target`, with an angle of 40 degrees.
    pub fn new(at: impl Into<Vec3>, target: impl Into<Vec3>) -> Self {
        Self {
            at: at.into(),
            target: target.into(),
            up: Vec3::Y,
            view: View::Deep(40.0),
            range: (0.1, 1000.0),
        }
    }

    /// How much of the surroundings is seen from the bottom to the top, in degrees.
    pub fn angle(mut self, degrees: f32) -> Self {
        self.view = View::Deep(degrees);
        self
    }

    /// No perspective, for plans and boards. `height` is what is seen from the bottom to the top.
    pub fn flat(mut self, height: f32) -> Self {
        self.view = View::Flat(height);
        self
    }

    pub fn up(mut self, up: impl Into<Vec3>) -> Self {
        self.up = up.into();
        self
    }

    /// Draws only what is between these distances.
    pub fn range(mut self, near: f32, far: f32) -> Self {
        self.range = (near, far);
        self
    }

    /// From the world to clip space, for a picture `aspect` times as wide as high.
    pub(crate) fn matrix(&self, aspect: f32) -> Mat4 {
        let view = Mat4::view(self.at, self.at - self.target, self.up);
        let (near, far) = self.range;
        let lens = match self.view {
            View::Deep(_) => {
                let near = near.max(1e-4);
                Mat4::perspective(self.slope(), aspect, near, far.max(near * 1.001))
            }
            View::Flat(height) => {
                let half = height.abs().max(1e-6) * 0.5;
                Mat4::flat((half * aspect, half), near, far.max(near + 1e-3))
            }
        };
        lens.then(&view)
    }

    /// Half the height seen at distance 1.
    fn slope(&self) -> f32 {
        match self.view {
            View::Deep(degrees) => (degrees.clamp(1.0, 170.0).to_radians() * 0.5).tan(),
            View::Flat(_) => 0.0,
        }
    }

    /// The line of sight through a point of the picture, `(-1, -1)` being its bottom left and
    /// `(1, 1)` its top right: where it starts and its direction.
    pub(crate) fn ray(&self, x: f32, y: f32, aspect: f32) -> (Vec3, Vec3) {
        let view = Mat4::view(self.at, self.at - self.target, self.up).0;
        let axis = |row: usize| Vec3::new(view[0][row], view[1][row], view[2][row]);
        let (right, up, ahead) = (axis(0), axis(1), -axis(2));
        match self.view {
            View::Deep(_) => {
                let slope = self.slope();
                let toward = ahead + right * (x * slope * aspect) + up * (y * slope);
                (self.at, toward.unit_or(ahead))
            }
            View::Flat(height) => {
                let half = height.abs() * 0.5;
                (
                    self.at + right * (x * half * aspect) + up * (y * half),
                    ahead,
                )
            }
        }
    }
}

/// Moves straight from one place to the other. Between a deep and a flat view it jumps.
impl Animatable for Camera {
    fn to_numbers(&self) -> Vec<f32> {
        let (kind, view) = match self.view {
            View::Deep(angle) => (0.0, angle),
            View::Flat(height) => (1.0, height),
        };
        let mut out = Vec::with_capacity(13);
        out.extend(self.at.array());
        out.extend(self.target.array());
        out.extend(self.up.array());
        out.extend([view, self.range.0, self.range.1, kind]);
        out
    }

    fn from_numbers(n: &[f32]) -> Self {
        Self {
            at: Vec3::new(n[0], n[1], n[2]),
            target: Vec3::new(n[3], n[4], n[5]),
            up: Vec3::new(n[6], n[7], n[8]),
            view: if n[12] < 0.5 {
                View::Deep(n[9])
            } else {
                View::Flat(n[9])
            },
            range: (n[10], n[11]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_sight_hits_what_the_matrix_puts_there() {
        for camera in [
            Camera::new((3.0, 2.0, 4.0), (0.5, 0.0, 0.0)).angle(50.0),
            Camera::new((3.0, 2.0, 4.0), (0.5, 0.0, 0.0)).flat(5.0),
        ] {
            let aspect = 1.6;
            for (x, y) in [(0.0, 0.0), (-0.7, 0.3), (0.9, -1.0)] {
                let (from, toward) = camera.ray(x, y, aspect);
                let p = from + toward * 7.0;
                let [cx, cy, cz, w] = camera.matrix(aspect).apply([p.x, p.y, p.z, 1.0]);
                assert!((cx / w - x).abs() < 1e-4 && (cy / w - y).abs() < 1e-4);
                assert!((0.0..1.0).contains(&(cz / w)));
            }
        }
    }

    #[test]
    fn a_camera_survives_becoming_numbers() {
        for camera in [
            Camera::default().angle(33.0),
            Camera::default().flat(7.0).range(1.0, 2.0),
        ] {
            assert_eq!(Camera::from_numbers(&camera.to_numbers()), camera);
        }
    }
}
