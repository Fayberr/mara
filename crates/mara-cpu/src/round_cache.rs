//! Compact coverage tiles for device-aligned rounded boxes.

use crate::shape::{Geometry, Round};
use crate::storage::{Cache, point};
use mara_types::{Affine, IntRect, Rect};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Key([u32; 22]);

pub(crate) type ShapeCache = Cache<Key, Arc<Tile>>;

#[derive(Debug)]
pub(crate) struct Tile {
    pixels: Vec<f32>,
    width: usize,
    runs: Vec<Run>,
}

#[derive(Clone, Copy, Debug)]
struct Run {
    left: i32,
    right: i32,
    area: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Edges {
    bounds: IntRect,
    cut: (i32, i32),
    repeat: (i32, i32),
    tile: Arc<Tile>,
}

impl Edges {
    pub fn new(cache: &mut ShapeCache, geom: Geometry) -> Option<Self> {
        let Some(round) = geom.device_round() else {
            return Self::transformed(cache, geom);
        };
        if round.is_rect() {
            return None;
        }
        let bounds = geom.bounds;
        let r = round.rect;
        let [left, top, right, bottom] = [
            r.x - bounds.x as f32,
            r.y - bounds.y as f32,
            bounds.right() as f32 - r.right(),
            bounds.bottom() as f32 - r.bottom(),
        ];
        let [tl, tr, br, bl] = round.rx;
        let [vl, vr, vb, vt] = round.ry;
        let margin = |edge: f32, radii: f32, size: i32| {
            (edge + radii).ceil().max(0.0).min(size as f32) as i32
        };
        let l = margin(left, tl.max(bl), bounds.width);
        let t = margin(top, vl.max(vr), bounds.height);
        let r = margin(right, tr.max(br), bounds.width);
        let b = margin(bottom, vb.max(vt), bounds.height);
        // Between the corner extents, one column or row represents the
        // entire straight section, including its fractional outer edge.
        let dx = bounds
            .width
            .saturating_sub(l)
            .saturating_sub(r)
            .saturating_sub(1)
            .max(0);
        let dy = bounds
            .height
            .saturating_sub(t)
            .saturating_sub(b)
            .saturating_sub(1)
            .max(0);
        let (w, h) = (bounds.width - dx, bounds.height - dy);
        let (cut_x, cut_y) = (
            if dx > 0 { l } else { w / 2 },
            if dy > 0 { t } else { h / 2 },
        );
        let mut compact = round;
        compact.rect = Rect::from_ltrb(left, top, w as f32 - right, h as f32 - bottom);
        Self::cached(
            cache,
            bounds,
            (cut_x, cut_y),
            (dx, dy),
            (w, h),
            compact,
            Affine::IDENTITY,
        )
    }

    fn transformed(cache: &mut ShapeCache, geom: Geometry) -> Option<Self> {
        let bounds = geom.bounds;
        let mut transform = geom.transform;
        transform.0[4] -= bounds.x as f32;
        transform.0[5] -= bounds.y as f32;
        Self::cached(
            cache,
            bounds,
            (bounds.width / 2, bounds.height / 2),
            (0, 0),
            (bounds.width, bounds.height),
            geom.round,
            transform,
        )
    }

    fn cached(
        cache: &mut ShapeCache,
        bounds: IntRect,
        cut: (i32, i32),
        repeat: (i32, i32),
        (w, h): (i32, i32),
        compact: Round,
        transform: Affine,
    ) -> Option<Self> {
        // A single large or rotated box should leave room for the common
        // smaller shapes in the cache.
        if i64::from(w) * i64::from(h) > 32_768 {
            return None;
        }
        let [a, b, c, d, x, y] = transform.0;
        let [tl, tr, br, bl] = compact.rx;
        let [vl, vr, vb, vt] = compact.ry;
        let key = Key([
            w as u32,
            h as u32,
            cut.0 as u32,
            compact.rect.x.to_bits(),
            compact.rect.y.to_bits(),
            compact.rect.width.to_bits(),
            compact.rect.height.to_bits(),
            compact.smoothing().to_bits(),
            tl.to_bits(),
            tr.to_bits(),
            br.to_bits(),
            bl.to_bits(),
            vl.to_bits(),
            vr.to_bits(),
            vb.to_bits(),
            vt.to_bits(),
            a.to_bits(),
            b.to_bits(),
            c.to_bits(),
            d.to_bits(),
            x.to_bits(),
            y.to_bits(),
        ]);
        let tile = if let Some(tile) = cache.get(&key) {
            Arc::clone(tile)
        } else {
            let inverse = transform.inverse()?;
            let tile = Arc::new(Tile::new(compact, inverse, w, h, cut.0));
            let bytes = tile.pixels.capacity() * size_of::<f32>()
                + tile.runs.capacity() * size_of::<Run>()
                + size_of::<Tile>();
            cache.insert(key, Arc::clone(&tile), bytes);
            tile
        };
        Some(Self {
            bounds,
            cut,
            repeat,
            tile,
        })
    }

    pub fn bounds(&self) -> IntRect {
        self.bounds
    }

    pub fn at(&self, x: i32, y: i32) -> f32 {
        if !(self.bounds.x..self.bounds.right()).contains(&x) {
            return 0.0;
        }
        self.row(y).map_or(0.0, |row| row.at(x))
    }

    pub fn row(&self, y: i32) -> Option<Row<'_>> {
        let y = y.checked_sub(self.bounds.y)?;
        if y >= self.bounds.height || y < 0 {
            return None;
        }
        let y = collapse(y, self.cut.1, self.repeat.1);
        let start = y * self.tile.width;
        Some(Row {
            cover: &self.tile.pixels[start..start + self.tile.width],
            start_x: self.bounds.x,
            cut: self.cut.0,
            repeat: self.repeat.0,
            run: self.tile.runs[y],
        })
    }
}

fn collapse(value: i32, cut: i32, repeat: i32) -> usize {
    (value - (value - cut).clamp(0, repeat)) as usize
}

pub(crate) struct Row<'a> {
    cover: &'a [f32],
    start_x: i32,
    cut: i32,
    repeat: i32,
    run: Run,
}

impl Row<'_> {
    pub fn at(&self, x: i32) -> f32 {
        self.cover[collapse(x - self.start_x, self.cut, self.repeat)]
    }

    /// The stationary center run, including fractional straight edges.
    pub fn center(&self) -> (i32, i32, f32) {
        (
            self.start_x + self.run.left,
            self.start_x + self.run.right + self.repeat,
            self.run.area,
        )
    }
}

impl Tile {
    fn new(round: Round, inverse: Affine, w: i32, h: i32, cut: i32) -> Self {
        let rect = round.rect;
        let symmetric_x = inverse == Affine::IDENTITY
            && rect.x + rect.right() == w as f32
            && round.rx[0] == round.rx[1]
            && round.rx[2] == round.rx[3]
            && round.ry[0] == round.ry[1]
            && round.ry[2] == round.ry[3];
        let symmetric_y = inverse == Affine::IDENTITY
            && rect.y + rect.bottom() == h as f32
            && round.rx[0] == round.rx[3]
            && round.rx[1] == round.rx[2]
            && round.ry[0] == round.ry[3]
            && round.ry[1] == round.ry[2];
        let mut pixels = Vec::with_capacity(w as usize * h as usize);
        let mut runs = Vec::with_capacity(h as usize);
        for y in 0..h {
            for x in 0..w {
                let xx = if symmetric_x { x.min(w - x - 1) } else { x };
                let yy = if symmetric_y { y.min(h - y - 1) } else { y };
                let area = if (xx, yy) == (x, y) {
                    round.coverage(inverse.transform_point(point(x, y)), inverse)
                } else {
                    pixels[(yy * w + xx) as usize]
                };
                pixels.push(area);
            }
            let start = (y * w) as usize;
            let row = &pixels[start..start + w as usize];
            let area = row[cut as usize];
            let left = row[..cut as usize]
                .iter()
                .rposition(|&a| a != area)
                .map_or(0, |i| i + 1);
            let right = row[cut as usize + 1..]
                .iter()
                .position(|&a| a != area)
                .map_or(w as usize, |i| cut as usize + 1 + i);
            runs.push(Run {
                left: left as i32,
                right: right as i32,
                area,
            });
        }
        Self {
            pixels,
            width: w as usize,
            runs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::byte;
    use mara_scene::Shape;
    use mara_types::Corners;

    #[test]
    fn cached_tiles_match_analytic_coverage() {
        let mut cache = ShapeCache::new(1024 * 1024);
        for size in [(9.3, 5.8), (31.7, 18.3), (145.0, 87.0)] {
            for radii in [Corners::from(5.5), Corners::new(0.0, 2.0, 19.0, 7.0)] {
                for smooth in [0.0, 0.75, 1.0] {
                    let shape = Shape::new(Rect::new(2.25, 4.5, size.0, size.1), radii, smooth);
                    for transform in [
                        Affine::IDENTITY,
                        Affine::translate(26.0, 9.0),
                        Affine::translate(111.25, 77.5) * Affine::rotate(0.19),
                    ] {
                        let geom = Geometry::new(shape, transform).expect("fixture geometry");
                        let edges = Edges::new(&mut cache, geom).expect("fixture tile");
                        let r = geom.bounds;
                        for y in r.y..r.bottom() {
                            for x in r.x..r.right() {
                                let exact = byte(geom.cover(point(x, y)));
                                let cached = byte(edges.at(x, y));
                                assert!(
                                    cached.abs_diff(exact) <= 1,
                                    "{x},{y}: {cached} vs {exact} for {shape:?} with {transform:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
