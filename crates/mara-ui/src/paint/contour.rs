//! The outline of a box, with corners that may reach further across than down.

use mara_scene::{Brush, FillRule, Op, Path, PathOp, PathPaint, RectOp, Shape};
use mara_types::{Corners, Insets, Point, Rect};

/// A rectangle with round corners: top left, top right, bottom right, bottom left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Contour {
    pub rect: Rect,
    /// Radii across.
    pub rx: [f32; 4],
    /// Radii down.
    pub ry: [f32; 4],
    pub smoothing: f32,
}

impl Contour {
    pub fn round(rect: Rect, radii: Corners, smoothing: f32) -> Self {
        let r = [
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left,
        ];
        Self {
            rect,
            rx: r,
            ry: r,
            smoothing,
        }
        .fitted()
    }

    /// Scales all radii by one factor where two neighbors would overlap, as CSS does.
    pub fn fitted(mut self) -> Self {
        let clean = |r: f32| if r.is_finite() { r.max(0.0) } else { 0.0 };
        self.rx = self.rx.map(clean);
        self.ry = self.ry.map(clean);
        for i in 0..4 {
            if self.rx[i] == 0.0 || self.ry[i] == 0.0 {
                (self.rx[i], self.ry[i]) = (0.0, 0.0);
            }
        }
        let (w, h) = (self.rect.width.max(0.0), self.rect.height.max(0.0));
        let ([a, b, c, d], [e, f, g, i]) = (self.rx, self.ry);
        let factor = [(w, a + b), (w, c + d), (h, e + i), (h, f + g)]
            .into_iter()
            .filter(|&(room, wanted)| wanted > room)
            .fold(1.0_f32, |least, (room, wanted)| least.min(room / wanted));
        if factor < 1.0 {
            self.rx = self.rx.map(|r| r * factor);
            self.ry = self.ry.map(|r| r * factor);
        }
        self
    }

    /// The outline `by` pixels further out, or further in if negative. Sharp corners
    /// stay sharp.
    pub fn outset(self, by: f32) -> Self {
        let grow = |r: f32| if r > 0.0 { (r + by).max(0.0) } else { 0.0 };
        Self {
            rect: self.rect.outset(by),
            rx: self.rx.map(grow),
            ry: self.ry.map(grow),
            ..self
        }
        .fitted()
    }

    /// The outline just inside a border.
    pub fn inset(self, w: Insets) -> Self {
        let (across, down) = (
            [w.left, w.right, w.right, w.left],
            [w.top, w.top, w.bottom, w.bottom],
        );
        Self {
            rect: self.rect.inset(w),
            rx: std::array::from_fn(|i| self.rx[i] - across[i]),
            ry: std::array::from_fn(|i| self.ry[i] - down[i]),
            ..self
        }
        .fitted()
    }

    /// The same as a shape of the scene, if every corner is as wide as it is high.
    pub fn shape(&self) -> Option<Shape> {
        let round = (self.rx.iter().zip(&self.ry)).all(|(x, y)| (x - y).abs() <= 1e-3);
        let [a, b, c, d] = self.rx;
        round.then(|| Shape::new(self.rect, Corners::new(a, b, c, d), self.smoothing))
    }

    /// Clockwise from the end of the top left corner.
    pub fn add_to(&self, path: &mut Path) {
        if self.rect.is_empty() {
            return;
        }
        // The handles `Shape` uses, from a circular arc to a squircle.
        let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * self.smoothing.clamp(0.0, 1.0);
        let r = self.rect;
        let corners = [
            (r.x, r.y, 1.0, 1.0),
            (r.right(), r.y, -1.0, 1.0),
            (r.right(), r.bottom(), -1.0, -1.0),
            (r.x, r.bottom(), 1.0, -1.0),
        ];
        // A point of a corner, as shares of its radii away from its tip.
        let at = |i: usize, x: f32, y: f32| {
            let (vx, vy, sx, sy) = corners[i];
            Point::new(vx + sx * x * self.rx[i], vy + sy * y * self.ry[i])
        };
        path.move_to(at(0, 1.0, 0.0));
        for i in [1, 2, 3, 0] {
            // Every second corner is entered along its vertical side.
            let turn = |along: f32, across: f32| match i % 2 {
                0 => at(i, across, along),
                _ => at(i, along, across),
            };
            path.line_to(turn(1.0, 0.0));
            if self.rx[i] > 0.0 {
                path.cubic_to(turn(1.0 - k, 0.0), turn(0.0, 1.0 - k), turn(0.0, 1.0));
            }
        }
        path.close();
    }

    pub fn path(&self) -> Path {
        let mut path = Path::new();
        self.add_to(&mut path);
        path
    }

    /// The outline filled.
    pub fn fill(&self, brush: Brush) -> Op {
        match self.shape() {
            Some(shape) => Op::Rect(RectOp::new(shape, brush)),
            None => Op::Path(PathOp::new(
                self.path(),
                PathPaint::Fill(FillRule::NonZero),
                brush,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circular_contour_is_the_shape_of_the_scene() {
        let rect = Rect::new(3.0, 5.0, 80.0, 40.0);
        let radii = Corners::new(30.0, 4.0, 0.0, 25.0);
        for smoothing in [0.0, 0.7] {
            let contour = Contour::round(rect, radii, smoothing);
            let shape = contour.shape().expect("circular corners");
            assert_eq!(
                shape.radii,
                Shape::new(rect, radii, smoothing).normalized_radii()
            );
            let (ours, theirs) = (contour.path(), shape.to_path());
            assert_eq!(ours.bounds(), theirs.bounds());
            for x in 0..80 {
                for y in 0..40 {
                    let p = Point::new(3.5 + x as f32, 5.5 + y as f32);
                    let inside = ours.contains(p, FillRule::NonZero);
                    assert_eq!(inside, theirs.contains(p, FillRule::NonZero), "{p:?}");
                }
            }
        }
    }

    #[test]
    fn unequal_borders_leave_oval_corners_inside() {
        let contour = Contour::round(Rect::new(0.0, 0.0, 100.0, 60.0), 20.0.into(), 0.0);
        let inner = contour.inset(Insets::new(5.0, 10.0, 25.0, 10.0));
        assert_eq!(inner.rx, [10.0, 10.0, 0.0, 0.0]);
        assert_eq!(inner.ry, [15.0, 15.0, 0.0, 0.0]);
        assert!(inner.shape().is_none());
        assert!(contour.outset(4.0).shape().is_some());
        assert_eq!(contour.outset(4.0).rx, [24.0; 4]);
    }
}
