use crate::shape::Round;
use crate::storage::bounds;
use mara_types::{Affine, Homography, IntRect, Point, Rect};

#[derive(Clone, Copy)]
struct Line {
    x: f32,
    y: f32,
    offset: f32,
}

impl Line {
    fn at(self, p: Point) -> f32 {
        self.x * p.x + self.y * p.y + self.offset
    }
}

pub(crate) struct Projection {
    inverse: Homography,
    quad: Option<[Line; 4]>,
    pub output: IntRect,
    source: Rect,
}

impl Projection {
    pub fn new(transform: Homography, source: Rect, viewport: IntRect) -> Option<Self> {
        let inverse = transform.inverse()?;
        let quad = mapped_corners(transform, source);
        let output = quad.map_or(viewport, |points| bounds(extents(points)));
        let quad = quad.map(|points| {
            let center = extents(points).center();
            let center = transform.transform_point(source.center()).unwrap_or(center);
            std::array::from_fn(|i| {
                let (p, q) = (points[i], points[(i + 1) % 4]);
                let (a, b) = (q.y - p.y, p.x - q.x);
                let c = -a * p.x - b * p.y;
                let sign = (a * center.x + b * center.y + c).signum();
                Line {
                    x: a * sign,
                    y: b * sign,
                    offset: c * sign,
                }
            })
        });
        Some(Self {
            inverse,
            quad,
            output,
            source,
        })
    }

    pub fn needed(&self, output: IntRect) -> IntRect {
        mapped_corners(self.inverse, Rect::from(output)).map_or_else(
            || bounds(self.source),
            |mapped| bounds(extents(mapped).outset(2.0)),
        )
    }

    pub fn sample(&self, p: Point) -> Option<(Point, f32)> {
        let coverage = self.quad.map(|quad| pixel_area(p, quad));
        if coverage == Some(0.0) {
            return None;
        }
        let src = self.inverse.transform_point(p)?;
        let coverage = coverage.unwrap_or_else(|| {
            // If the quad intersects the camera plane, use the local
            // inverse Jacobian to antialias the visible source edges.
            let [a, b, _, d, e, _, g, h, i] = self.inverse.0;
            let w = g * p.x + h * p.y + i;
            let j = Affine::new(
                (a - g * src.x) / w,
                (d - g * src.y) / w,
                (b - h * src.x) / w,
                (e - h * src.y) / w,
                0.0,
                0.0,
            );
            Round::new(self.source.into()).coverage(src, j)
        });
        (coverage > 0.0).then_some((
            Point::new(
                src.x.clamp(self.source.x, self.source.right()),
                src.y.clamp(self.source.y, self.source.bottom()),
            ),
            coverage,
        ))
    }
}

fn mapped_corners(transform: Homography, r: Rect) -> Option<[Point; 4]> {
    let source = [
        r.origin(),
        Point::new(r.right(), r.y),
        Point::new(r.right(), r.bottom()),
        Point::new(r.x, r.bottom()),
    ];
    let [_, _, _, _, _, _, g, h, i] = transform.0;
    let w = source.map(|p| g * p.x + h * p.y + i);
    if !w.iter().all(|w| *w > 0.0) && !w.iter().all(|w| *w < 0.0) {
        return None;
    }
    let [a, b, c, d] = source.map(|p| transform.transform_point(p));
    Some([a?, b?, c?, d?])
}

fn extents(points: [Point; 4]) -> Rect {
    let (mut l, mut t, mut r, mut b) = (points[0].x, points[0].y, points[0].x, points[0].y);
    for p in &points[1..] {
        l = l.min(p.x);
        t = t.min(p.y);
        r = r.max(p.x);
        b = b.max(p.y);
    }
    Rect::from_ltrb(l, t, r, b)
}

fn pixel_area(p: Point, quad: [Line; 4]) -> f32 {
    let local = quad.map(|line| Line {
        offset: line.at(p),
        ..line
    });
    let mut interior = true;
    for line in local {
        let r = (line.x.abs() + line.y.abs()) * 0.5;
        if line.offset <= -r {
            return 0.0;
        }
        interior &= line.offset >= r;
    }
    if interior {
        return 1.0;
    }

    let mut points = [Point::ZERO; 8];
    points[..4].copy_from_slice(&[
        Point::new(-0.5, -0.5),
        Point::new(0.5, -0.5),
        Point::new(0.5, 0.5),
        Point::new(-0.5, 0.5),
    ]);
    let mut len = 4;
    for line in local {
        let mut next = [Point::ZERO; 8];
        let mut count = 0;
        let mut a = points[len - 1];
        let mut da = line.at(a);
        for b in points[..len].iter().copied() {
            let db = line.at(b);
            if (da >= 0.0) != (db >= 0.0) {
                let t = da / (da - db);
                next[count] = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                count += 1;
            }
            if db >= 0.0 {
                next[count] = b;
                count += 1;
            }
            a = b;
            da = db;
        }
        if count < 3 {
            return 0.0;
        }
        points = next;
        len = count;
    }
    let mut a = points[len - 1];
    let mut area = 0.0;
    for b in points[..len].iter().copied() {
        area += a.x * b.y - a.y * b.x;
        a = b;
    }
    (area.abs() * 0.5).clamp(0.0, 1.0)
}
