//! The outline of a box, with corners that may reach further across than down.

use mara_scene::{Brush, FillRule, Op, Path, PathOp, PathPaint, RectOp, Shape};
use mara_types::{Corners, Insets, Point, Rect};

/// From here on a corner bends as good as not at all, or as far in as it can.
const SHARP: f32 = 8.0;

/// A rectangle with round corners: top left, top right, bottom right, bottom left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Contour {
    pub rect: Rect,
    /// Radii across.
    pub rx: [f32; 4],
    /// Radii down.
    pub ry: [f32; 4],
    pub smoothing: f32,
    /// How each corner bends, see [`CornerShape`](crate::CornerShape); 1 for a round one.
    pub bends: [f32; 4],
    /// How far `rect` lies inside the box that `rx` and `ry` belong to, or outside it if
    /// negative. Only counts for corners that are not round: their curves move at a right angle
    /// to themselves and are then cut off at `rect`.
    pub moved: Insets,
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
            bends: [1.0; 4],
            moved: Insets::ZERO,
        }
        .fitted()
    }

    /// The same with corners of these shapes.
    pub fn bent(mut self, bends: [f32; 4]) -> Self {
        for (i, bend) in bends.into_iter().enumerate() {
            if bend >= SHARP {
                (self.rx[i], self.ry[i]) = (0.0, 0.0);
            } else if self.rx[i] > 0.0 {
                self.bends[i] = bend;
            }
        }
        self
    }

    fn is_bent(&self) -> bool {
        self.bends != [1.0; 4]
    }

    /// How far a corner reaches across and down from the corner of `rect`, at most.
    pub fn corner(&self, i: usize) -> (f32, f32) {
        if self.bends[i] == 1.0 {
            return (self.rx[i], self.ry[i]);
        }
        let (x, y) = self.sides(i);
        let more = x.abs().max(y.abs());
        (self.rx[i] + more, self.ry[i] + more)
    }

    /// The outline at `rect`, `x` and `y` times as large.
    pub fn scaled(self, rect: Rect, x: f32, y: f32) -> Self {
        let m = self.moved;
        Self {
            rect,
            rx: self.rx.map(|r| r * x),
            ry: self.ry.map(|r| r * y),
            moved: Insets::new(m.top * y, m.right * x, m.bottom * y, m.left * x),
            ..self
        }
        .fitted()
    }

    /// How far a corner has moved in from the sides of the box, across and down.
    fn sides(&self, i: usize) -> (f32, f32) {
        let m = self.moved;
        let across = if matches!(i, 0 | 3) { m.left } else { m.right };
        (across, if i < 2 { m.top } else { m.bottom })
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
        // Their radii are those of the box itself, where they have been fitted.
        if self.is_bent() && self.moved != Insets::ZERO {
            return self;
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
        let grow = |(r, bend): (f32, f32)| match (r > 0.0, bend == 1.0) {
            (true, true) => (r + by).max(0.0),
            (true, false) => r,
            (false, _) => 0.0,
        };
        let m = self.moved;
        Self {
            rect: self.rect.outset(by),
            rx: std::array::from_fn(|i| grow((self.rx[i], self.bends[i]))),
            ry: std::array::from_fn(|i| grow((self.ry[i], self.bends[i]))),
            moved: Insets::new(m.top - by, m.right - by, m.bottom - by, m.left - by),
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
            rx: std::array::from_fn(|i| match self.bends[i] == 1.0 {
                true => self.rx[i] - across[i],
                false => self.rx[i],
            }),
            ry: std::array::from_fn(|i| match self.bends[i] == 1.0 {
                true => self.ry[i] - down[i],
                false => self.ry[i],
            }),
            moved: Insets::new(
                self.moved.top + w.top,
                self.moved.right + w.right,
                self.moved.bottom + w.bottom,
                self.moved.left + w.left,
            ),
            ..self
        }
        .fitted()
    }

    /// The same as a shape of the scene, if every corner is as wide as it is high.
    pub fn shape(&self) -> Option<Shape> {
        if self.is_bent() {
            return None;
        }
        let round = (self.rx.iter().zip(&self.ry)).all(|(x, y)| (x - y).abs() <= 1e-3);
        let [a, b, c, d] = self.rx;
        round.then(|| Shape::new(self.rect, Corners::new(a, b, c, d), self.smoothing))
    }

    /// The points of a corner that is not round, from its horizontal side to its vertical one.
    fn curve(&self, i: usize) -> Vec<Point> {
        let (rx, ry, bend) = (self.rx[i], self.ry[i], self.bends[i]);
        // From here on: away from the tip of the corner of the box itself, into the box.
        let (tx, ty) = self.sides(i);
        // Where the lines that touch the curve at its ends meet: at the tip for a round
        // corner, in the middle for a straight cut, across from the tip for a scoop.
        let half = 0.5_f32.powf(0.5_f32.powf(bend.abs().min(1.0)));
        let depth = if bend >= 0.0 { 1.0 - half } else { half };
        let meet = (0.5 + (depth - 0.5) * (0.5 / (0.5_f32.sqrt() - 0.5))).clamp(0.0, 1.0);
        let away = |x: f32, y: f32| {
            let length = x.hypot(y).max(f32::MIN_POSITIVE);
            (x / length, y / length)
        };
        let from = away(meet * ry, (1.0 - meet) * rx);
        let to = away((1.0 - meet) * ry, meet * rx);
        let (from, to) = (
            Point::new(rx + ty * from.0, ty * from.1),
            Point::new(tx * to.0, ry + tx * to.1),
        );
        let mut points = Vec::new();
        if from.x > to.x && to.y > from.y {
            let place = |x: f32, y: f32| {
                Point::new(to.x + (from.x - to.x) * x, from.y + (to.y - from.y) * y)
            };
            // Further out the curve goes on straight until it meets the side.
            if from.y > ty && meet > 0.0 {
                let slope = (1.0 - meet) * rx / (meet * ry);
                points.push(Point::new(from.x + (from.y - ty) * slope, ty));
            }
            if bend.abs() <= 1e-3 {
                points.extend([from, to]);
            } else if bend <= -SHARP {
                points.extend([from, place(1.0, 1.0), to]);
            } else {
                let power = 2.0 / 2.0_f32.powf(bend.abs());
                // No further from the curve than a fiftieth of a pixel.
                let steps = (4.0 * rx.max(ry).sqrt()).ceil().clamp(8.0, 64.0) as u32;
                points.extend((0..=steps).map(|step| {
                    let angle = step as f32 / steps as f32 * std::f32::consts::FRAC_PI_2;
                    let (x, y) = match step {
                        0 => (1.0, 0.0),
                        _ if step == steps => (0.0, 1.0),
                        _ => (angle.cos().powf(power), angle.sin().powf(power)),
                    };
                    match bend > 0.0 {
                        true => place(1.0 - y, 1.0 - x),
                        false => place(x, y),
                    }
                }));
            }
            if to.x > tx && meet > 0.0 {
                let slope = (1.0 - meet) * ry / (meet * rx);
                points.push(Point::new(tx, to.y + (to.x - tx) * slope));
            }
        }
        // What lies beyond the sides is cut off.
        let cut = |points: Vec<Point>, past: &dyn Fn(Point) -> f32| {
            let mut kept: Vec<Point> = Vec::with_capacity(points.len());
            let mut last: Option<Point> = None;
            for point in points {
                let depth = past(point);
                if let Some(before) = last {
                    let other = past(before);
                    if (depth < 0.0) != (other < 0.0) {
                        let t = other / (other - depth);
                        kept.push(Point::new(
                            before.x + (point.x - before.x) * t,
                            before.y + (point.y - before.y) * t,
                        ));
                    }
                }
                if depth >= 0.0 {
                    kept.push(point);
                }
                last = Some(point);
            }
            kept
        };
        let points = cut(points, &|p| p.y - ty);
        let mut points = cut(points, &|p| p.x - tx);
        if points.is_empty() {
            points.push(Point::new(tx, ty));
        }
        let r = self.rect;
        let (left, top) = (matches!(i, 0 | 3), i < 2);
        for point in &mut points {
            let x = match left {
                true => r.x - tx + point.x,
                false => r.right() + tx - point.x,
            };
            let y = match top {
                true => r.y - ty + point.y,
                false => r.bottom() + ty - point.y,
            };
            // Corners that reach further than the inside of a thick border.
            *point = Point::new(x.clamp(r.x, r.right()), y.clamp(r.y, r.bottom()));
        }
        points
    }

    fn add_bent(&self, path: &mut Path) {
        let mut started = false;
        for i in [1, 2, 3, 0] {
            let mut points = match self.bends[i] == 1.0 {
                true => Vec::new(),
                false => self.curve(i),
            };
            // Every second corner is entered along its vertical side.
            if i % 2 == 0 {
                points.reverse();
            }
            let mut to = |path: &mut Path, point: Point| {
                if std::mem::replace(&mut started, true) {
                    path.line_to(point);
                } else {
                    path.move_to(point);
                }
            };
            if self.bends[i] != 1.0 {
                points.into_iter().for_each(|point| to(path, point));
                continue;
            }
            let [start, a, b, end] = self.arc(i);
            to(path, start);
            if self.rx[i] > 0.0 {
                path.cubic_to(a, b, end);
            }
        }
        path.close();
    }

    /// A round corner, clockwise: where it starts, its two handles and where it ends.
    fn arc(&self, i: usize) -> [Point; 4] {
        // The handles `Shape` uses, from a circular arc to a squircle.
        let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * self.smoothing.clamp(0.0, 1.0);
        let r = self.rect;
        let (vx, vy, sx, sy) = [
            (r.x, r.y, 1.0, 1.0),
            (r.right(), r.y, -1.0, 1.0),
            (r.right(), r.bottom(), -1.0, -1.0),
            (r.x, r.bottom(), 1.0, -1.0),
        ][i];
        [(1.0, 0.0), (1.0 - k, 0.0), (0.0, 1.0 - k), (0.0, 1.0)].map(|(along, across)| {
            // Every second corner is entered along its vertical side.
            let (x, y) = if i % 2 == 0 {
                (across, along)
            } else {
                (along, across)
            };
            Point::new(vx + sx * x * self.rx[i], vy + sy * y * self.ry[i])
        })
    }

    /// Clockwise from the end of the top left corner.
    pub fn add_to(&self, path: &mut Path) {
        if self.rect.is_empty() {
            return;
        }
        if self.is_bent() {
            return self.add_bent(path);
        }
        // Clockwise, the top left corner ends on the top side.
        path.move_to(self.arc(0)[3]);
        for i in [1, 2, 3, 0] {
            let [start, a, b, end] = self.arc(i);
            path.line_to(start);
            if self.rx[i] > 0.0 {
                path.cubic_to(a, b, end);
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
    fn a_straight_cut_keeps_its_distance_and_a_notch_its_corners() {
        let rect = Rect::new(0.0, 0.0, 100.0, 60.0);
        let cut = Contour::round(rect, 20.0.into(), 0.0).bent([0.0; 4]);
        let inside = |contour: Contour, x: f32, y: f32| {
            contour.path().contains(Point::new(x, y), FillRule::NonZero)
        };
        assert!(inside(cut, 10.1, 10.1) && !inside(cut, 9.9, 9.9));
        // Five pixels at a right angle to the cut.
        let step = 5.0 * 0.5_f32.sqrt();
        for (contour, at) in [
            (cut.inset(Insets::from(5.0)), 10.0 + step),
            (cut.outset(5.0), 10.0 - step),
        ] {
            assert!(inside(contour, at + 0.1, at + 0.1), "{contour:?}");
            assert!(!inside(contour, at - 0.1, at - 0.1), "{contour:?}");
        }
        assert_eq!(cut.outset(5.0).path().bounds(), Some(rect.outset(5.0)));
        let notch = Contour::round(rect, 20.0.into(), 0.0).bent([f32::NEG_INFINITY; 4]);
        assert!(!inside(notch, 19.9, 19.9) && inside(notch, 20.1, 19.9));
        let inner = notch.inset(Insets::from(5.0));
        assert!(!inside(inner, 24.9, 30.0 - 5.1) && inside(inner, 24.9, 25.1));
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
