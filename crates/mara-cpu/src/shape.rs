use crate::storage::bounds;
use mara_scene::Shape;
use mara_types::{Affine, Corners, IntRect, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Round {
    pub rect: Rect,
    pub rx: [f32; 4],
    pub ry: [f32; 4],
    smooth: f32,
}

impl Round {
    pub fn new(shape: Shape) -> Self {
        let c = shape.normalized_radii();
        let radii = [c.top_left, c.top_right, c.bottom_right, c.bottom_left];
        Self {
            rect: shape.rect,
            rx: radii,
            ry: radii,
            smooth: if shape.smoothing.is_nan() {
                0.0
            } else {
                shape.smoothing.clamp(0.0, 1.0)
            },
        }
    }

    /// The shape of a backdrop, whose corners can be oval.
    pub fn backdrop(backdrop: &mara_scene::Backdrop) -> Self {
        let (rx, ry) = backdrop.normalized_radii();
        Self {
            rx,
            ry,
            ..Self::new(backdrop.shape)
        }
    }

    pub fn smoothing(self) -> f32 {
        self.smooth
    }

    pub fn inner(self, [t, r, b, l]: [f32; 4]) -> Self {
        let mut inner = Self {
            rect: self.rect.inset(mara_types::Insets::new(t, r, b, l)),
            rx: std::array::from_fn(|i| (self.rx[i] - [l, r, r, l][i]).max(0.0)),
            ry: std::array::from_fn(|i| (self.ry[i] - [t, t, b, b][i]).max(0.0)),
            smooth: self.smooth,
        };
        let [a, b, c, d] = inner.rx;
        let [e, f, g, h] = inner.ry;
        let scale = 1.0_f32
            .min(inner.rect.width / (a + b))
            .min(inner.rect.width / (c + d))
            .min(inner.rect.height / (e + h))
            .min(inner.rect.height / (f + g))
            .max(0.0);
        inner.rx = inner.rx.map(|v| v * scale);
        inner.ry = inner.ry.map(|v| v * scale);
        inner
    }

    pub fn is_rect(self) -> bool {
        self.rx == [0.0; 4] || self.ry == [0.0; 4]
    }

    pub fn contains_round(self, inner: Self) -> bool {
        self == inner
            || (self.is_rect()
                && self.rect.x <= inner.rect.x
                && self.rect.y <= inner.rect.y
                && self.rect.right() >= inner.rect.right()
                && self.rect.bottom() >= inner.rect.bottom())
    }

    /// The one corner containing this sample, in coordinates measured out from its center.
    pub fn corner(self, p: Point) -> Option<(usize, f32, f32)> {
        let r = self.rect;
        let (l, t, r, b) = (p.x - r.x, p.y - r.y, r.right() - p.x, r.bottom() - p.y);
        if l < self.rx[0] && t < self.ry[0] && self.rx[0] * self.ry[0] > 0.0 {
            Some((0, self.rx[0] - l, self.ry[0] - t))
        } else if r < self.rx[1] && t < self.ry[1] && self.rx[1] * self.ry[1] > 0.0 {
            Some((1, self.rx[1] - r, self.ry[1] - t))
        } else if r < self.rx[2] && b < self.ry[2] && self.rx[2] * self.ry[2] > 0.0 {
            Some((2, self.rx[2] - r, self.ry[2] - b))
        } else if l < self.rx[3] && b < self.ry[3] && self.rx[3] * self.ry[3] > 0.0 {
            Some((3, self.rx[3] - l, self.ry[3] - b))
        } else {
            None
        }
    }

    pub fn distance(self, p: Point) -> f32 {
        if let Some(corner) = self.corner(p) {
            return self.corner_distance(corner);
        }
        let r = self.rect;
        (r.y - p.y)
            .max(p.x - r.right())
            .max(p.y - r.bottom())
            .max(r.x - p.x)
    }

    fn corner_distance(self, (i, x, y): (usize, f32, f32)) -> f32 {
        let (rx, ry) = (self.rx[i], self.ry[i]);
        if self.smooth == 0.0 && rx == ry {
            return (x * x + y * y).sqrt() - rx;
        }

        // Intersect a radial line with the cubic and use its tangent plane
        // for the glass profile's distance field.
        let (u, v) = (x / rx, y / ry);
        let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * self.smooth;
        let axis = |t: f32| 1.0 + (3.0 * k - 3.0) * t * t + (2.0 - 3.0 * k) * t * t * t;
        let tangent = |t: f32| t * ((6.0 * k - 6.0) + (6.0 - 9.0 * k) * t);
        let mut t = v / (u + v);
        for _ in 0..5 {
            let f = axis(1.0 - t) * u - axis(t) * v;
            let derivative = -tangent(1.0 - t) * u - tangent(t) * v;
            t = (t - f / derivative).clamp(0.0, 1.0);
        }
        let (dx, dy) = (-tangent(t) * rx, -tangent(1.0 - t) * ry);
        let length = (dx * dx + dy * dy).sqrt().max(f32::MIN_POSITIVE);
        ((x - axis(t) * rx) * dy + (y - axis(1.0 - t) * ry) * dx) / length
    }

    pub fn coverage(self, p: Point, inverse: Affine) -> f32 {
        if self.rect.is_empty() {
            return 0.0;
        }
        crate::shape_coverage::cover(self, p, inverse)
    }

    pub fn solid_span(self, y: i32) -> (i32, i32) {
        let y = y as f32;
        let r = self.rect;
        if y < r.y || y + 1.0 > r.bottom() {
            return (0, 0);
        }
        let top = y - r.y;
        let bottom = r.bottom() - y - 1.0;
        let corner = |i: usize, depth: f32| if depth < self.ry[i] { self.rx[i] } else { 0.0 };
        (
            (r.x + corner(0, top).max(corner(3, bottom))).ceil() as i32,
            (r.right() - corner(1, top).max(corner(2, bottom))).floor() as i32,
        )
    }
}

/// Area of a unit pixel clipped by a line, obtained by convolving the two
/// uniform projected axes. This also handles edge angles near 0 and 90 degrees.
pub(crate) fn half_plane(distance: f32, x: f32, y: f32) -> f32 {
    let (a, b) = (x.max(y), x.min(y));
    let t = (a + b) * 0.5 - distance.abs();
    let tail = if a == 0.0 || t <= 0.0 {
        0.0
    } else if t < b {
        t * t / (2.0 * a * b)
    } else {
        (t - b * 0.5) / a
    };
    if distance <= 0.0 { 1.0 - tail } else { tail }
}

/// `shape` where it lands on the device, and by how much it grew, if `transform`
/// only moves it and scales both axes alike. Such a box keeps upright edges, so
/// its rows can be filled in one go, as those of a box that did not move.
pub(crate) fn placed(mut shape: Shape, transform: Affine) -> Option<(Shape, f32)> {
    let [scale, b, c, d, x, y] = transform.0;
    if b != 0.0 || c != 0.0 || scale != d || scale <= 0.0 {
        return None;
    }
    let r = shape.rect;
    shape.rect = Rect::new(
        r.x * scale + x,
        r.y * scale + y,
        r.width * scale,
        r.height * scale,
    );
    shape.radii = Corners {
        top_left: shape.radii.top_left * scale,
        top_right: shape.radii.top_right * scale,
        bottom_right: shape.radii.bottom_right * scale,
        bottom_left: shape.radii.bottom_left * scale,
    };
    Some((shape, scale))
}

#[derive(Clone, Copy)]
pub(crate) struct Geometry {
    pub round: Round,
    pub inverse: Affine,
    pub transform: Affine,
    pub bounds: IntRect,
}

impl Geometry {
    pub fn new(shape: Shape, transform: Affine) -> Option<Self> {
        Self::from_round(Round::new(shape), transform)
    }

    pub fn from_round(round: Round, transform: Affine) -> Option<Self> {
        let inverse = transform.inverse()?;
        let bounds = bounds(transform.transform_rect(round.rect));
        (!round.rect.is_empty() && !bounds.is_empty()).then_some(Self {
            round,
            inverse,
            transform,
            bounds,
        })
    }

    pub fn device_round(self) -> Option<Round> {
        let [a, b, c, d, x, y] = self.inverse.0;
        if a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 {
            let mut round = self.round;
            round.rect = round.rect.translate(Point::new(-x, -y));
            Some(round)
        } else {
            None
        }
    }

    #[inline]
    pub fn cover(self, p: Point) -> f32 {
        self.round
            .coverage(self.inverse.transform_point(p), self.inverse)
    }
}
