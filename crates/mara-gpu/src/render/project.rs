//! Projective layers: the output quad and the pixels it needs, as mara-cpu.

use mara_types::{Homography, IntRect, Point, Rect};

use super::geom::bounds;

pub(crate) struct Projection {
    pub(crate) inverse: Homography,
    /// Edge lines `(a, b, c)` with the inside positive, absent when the quad
    /// crosses the camera plane.
    pub(crate) quad: Option<[[f32; 3]; 4]>,
    pub(crate) output: IntRect,
    source: Rect,
}

impl Projection {
    pub(crate) fn new(transform: Homography, source: Rect, viewport: IntRect) -> Option<Self> {
        let inverse = transform.inverse()?;
        let corners = mapped_corners(transform, source);
        let output = corners.map_or(viewport, |points| bounds(extents(points)));
        let quad = corners.map(|points| {
            let center = extents(points).center();
            let center = transform.transform_point(source.center()).unwrap_or(center);
            std::array::from_fn(|i| {
                let (p, q) = (points[i], points[(i + 1) % 4]);
                let (a, b) = (q.y - p.y, p.x - q.x);
                let c = -a * p.x - b * p.y;
                let sign = (a * center.x + b * center.y + c).signum();
                [a * sign, b * sign, c * sign]
            })
        });
        Some(Self {
            inverse,
            quad,
            output,
            source,
        })
    }

    /// Layer pixels sampled by `output`.
    pub(crate) fn needed(&self, output: IntRect) -> IntRect {
        mapped_corners(self.inverse, Rect::from(output)).map_or_else(
            || bounds(self.source),
            |mapped| bounds(extents(mapped).outset(2.0)),
        )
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
