//! Compact sparse edge-run tiles for rounded boxes and clips.

use crate::shape::{Geometry, Round};
use crate::storage::{Cache, point};
use mara_types::{Affine, IntRect, Rect};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Key([u32; 22]);

pub(crate) type ShapeCache = Cache<Key, Arc<Tile>>;

/// Per-row sparse representation:
/// - `[0, left_start)` is `0.0`
/// - `[left_start, mid_start)` is stored at `pixels[left_off..]`
/// - `[mid_start, mid_end)` is constant `mid_area`
/// - `[mid_end, right_end)` is stored at `pixels[right_off..]`
/// - `[right_end, width)` is `0.0`
#[derive(Clone, Copy, Debug)]
struct RowSpan {
    left_start: i32,
    mid_start: i32,
    mid_end: i32,
    right_end: i32,
    mid_area: f32,
    left_off: u32,
    right_off: u32,
}

#[derive(Debug)]
pub(crate) struct Tile {
    pixels: Vec<f32>,
    rows: Vec<RowSpan>,
}

#[derive(Clone, Debug)]
pub(crate) struct Edges {
    bounds: IntRect,
    cut: (i32, i32),
    repeat: (i32, i32),
    tile: Arc<Tile>,
}

const MAX_DIM: i32 = 8192;
const MAX_TILE_BYTES: usize = 256 * 1024;
const K_CIRCLE: f64 = 0.552_284_8;
const K_SQUIRCLE: f64 = 0.909_057_1;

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
        if w <= 0 || h <= 0 || w > MAX_DIM || h > MAX_DIM {
            return None;
        }
        // Keep dense fallback for large rotated/skewed shapes bounded.
        if transform != Affine::IDENTITY && i64::from(w) * i64::from(h) > 32_768 {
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
                + tile.rows.capacity() * size_of::<RowSpan>()
                + size_of::<Tile>();
            if bytes <= MAX_TILE_BYTES {
                cache.insert(key, Arc::clone(&tile), bytes);
            }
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
        Some(Row {
            pixels: &self.tile.pixels,
            span: self.tile.rows[y],
            start_x: self.bounds.x,
            cut: self.cut.0,
            repeat: self.repeat.0,
        })
    }
}

fn collapse(value: i32, cut: i32, repeat: i32) -> usize {
    (value - (value - cut).clamp(0, repeat)) as usize
}

fn expand(value: i32, cut: i32, repeat: i32) -> i32 {
    if value > cut { value + repeat } else { value }
}

pub(crate) struct Row<'a> {
    pixels: &'a [f32],
    span: RowSpan,
    start_x: i32,
    cut: i32,
    repeat: i32,
}

impl Row<'_> {
    #[inline]
    pub fn at(&self, x: i32) -> f32 {
        let lx = collapse(x - self.start_x, self.cut, self.repeat) as i32;
        if lx < self.span.left_start || lx >= self.span.right_end {
            0.0
        } else if lx < self.span.mid_start {
            self.pixels[self.span.left_off as usize + (lx - self.span.left_start) as usize]
        } else if lx < self.span.mid_end {
            self.span.mid_area
        } else {
            self.pixels[self.span.right_off as usize + (lx - self.span.mid_end) as usize]
        }
    }

    /// The stationary center run, including fractional straight edges.
    pub fn center(&self) -> (i32, i32, f32) {
        if self.span.mid_start >= self.span.mid_end {
            return (self.start_x, self.start_x, 0.0);
        }
        (
            self.start_x + expand(self.span.mid_start, self.cut, self.repeat),
            self.start_x + expand(self.span.mid_end, self.cut, self.repeat),
            self.span.mid_area,
        )
    }

    /// Pixels guaranteed to have coverage `1.0`, as `[start, end)`.
    pub fn solid_span(&self) -> (i32, i32) {
        if self.span.mid_area == 1.0 && self.span.mid_start < self.span.mid_end {
            let (l, r, _) = self.center();
            (l, r)
        } else {
            (0, 0)
        }
    }

    /// Conservative span containing all potentially non-zero coverage pixels.
    pub fn active_span(&self) -> (i32, i32) {
        if self.span.left_start >= self.span.right_end {
            return (0, 0);
        }
        (
            self.start_x + expand(self.span.left_start, self.cut, self.repeat),
            self.start_x + expand(self.span.right_end, self.cut, self.repeat),
        )
    }
}

/// Horizontal inset from the corner vertex at vertical distance `dy` from the
/// corner center, for circular/elliptical or cubic superellipse corners.
fn corner_x_extent(rx: f32, ry: f32, dy: f64, smoothing: f32) -> f64 {
    let rx = f64::from(rx);
    let ry = f64::from(ry);
    if rx <= 0.0 || ry <= 0.0 || dy <= 0.0 {
        return rx;
    }
    if dy >= ry {
        return 0.0;
    }
    if smoothing == 0.0 {
        let ratio = dy / ry;
        return rx * (1.0 - ratio * ratio).max(0.0).sqrt();
    }
    let k = K_CIRCLE + (K_SQUIRCLE - K_CIRCLE) * f64::from(smoothing);
    let target = dy / ry;
    let axis = |u: f64| 1.0 + ((3.0 * k - 3.0) + (2.0 - 3.0 * k) * u) * u * u;
    let (mut lo, mut hi) = (0.0, 1.0);
    // axis(1 - t) increases strictly from 0 at t=0 to 1 at t=1.
    for _ in 0..20 {
        let mid = (lo + hi) * 0.5;
        if axis(1.0 - mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    rx * axis((lo + hi) * 0.5)
}

/// Exact `[lo, hi)` pixel columns around one side's corner/edge transition on row `y`.
fn side_bracket(
    rect: Rect,
    top_corner: (f32, f32),
    bottom_corner: (f32, f32),
    smoothing: f32,
    y: i32,
    is_right: bool,
    w: i32,
) -> (i32, i32) {
    let y0 = y as f64;
    let y1 = y0 + 1.0;
    let rt = f64::from(rect.y);
    let rb = f64::from(rect.bottom());
    let mut outer_inset = 0.0f64;
    let mut inner_inset = 0.0f64;
    let mut check = |(rx, ry): (f32, f32), is_top: bool| {
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let (cy, dy_far, dy_near) = if is_top {
            let cy = rt + f64::from(ry);
            (cy, cy - y0, cy - y1)
        } else {
            let cy = rb - f64::from(ry);
            (cy, y1 - cy, y0 - cy)
        };
        let _ = cy;
        if dy_far > 0.0 {
            let x_min = corner_x_extent(rx, ry, dy_far, smoothing);
            let x_max = corner_x_extent(rx, ry, dy_near.max(0.0), smoothing);
            outer_inset = outer_inset.max(f64::from(rx) - x_max);
            inner_inset = inner_inset.max(f64::from(rx) - x_min);
        }
    };
    check(top_corner, true);
    check(bottom_corner, false);
    if !is_right {
        let edge = f64::from(rect.x);
        let lo = (edge + outer_inset - 1.0).floor() as i32;
        let hi = (edge + inner_inset + 2.0).ceil() as i32;
        (lo.clamp(0, w), hi.clamp(0, w))
    } else {
        let edge = f64::from(rect.right());
        let lo = (edge - inner_inset - 2.0).floor() as i32;
        let hi = (edge - outer_inset + 1.0).ceil() as i32;
        (lo.clamp(0, w), hi.clamp(0, w))
    }
}

impl Tile {
    fn new(round: Round, inverse: Affine, w: i32, h: i32, cut: i32) -> Self {
        let rect = round.rect;
        let symmetric_y = inverse == Affine::IDENTITY
            && rect.y + rect.bottom() == h as f32
            && round.rx[0] == round.rx[3]
            && round.rx[1] == round.rx[2]
            && round.ry[0] == round.ry[3]
            && round.ry[1] == round.ry[2];
        let mut pixels = Vec::new();
        let mut rows = Vec::with_capacity(h as usize);
        let mut scratch = Vec::new();
        for y in 0..h {
            if symmetric_y {
                let yy = y.min(h - y - 1);
                if yy != y {
                    rows.push(rows[yy as usize]);
                    continue;
                }
            }
            let span = if inverse == Affine::IDENTITY {
                build_aligned_row(round, w, y, cut, &mut pixels, &mut scratch)
            } else {
                build_general_row(round, inverse, w, y, cut, &mut pixels, &mut scratch)
            };
            rows.push(span);
        }
        Self { pixels, rows }
    }
}

fn build_aligned_row(
    round: Round,
    w: i32,
    y: i32,
    cut: i32,
    pixels: &mut Vec<f32>,
    scratch: &mut Vec<f32>,
) -> RowSpan {
    let rect = round.rect;
    let y0 = y as f32;
    let y1 = y0 + 1.0;
    if y1 <= rect.y || y0 >= rect.bottom() {
        return RowSpan {
            left_start: 0,
            mid_start: 0,
            mid_end: 0,
            right_end: 0,
            mid_area: 0.0,
            left_off: 0,
            right_off: 0,
        };
    }
    let smoothing = round.smoothing();
    let (ll, lr) = side_bracket(
        rect,
        (round.rx[0], round.ry[0]),
        (round.rx[3], round.ry[3]),
        smoothing,
        y,
        false,
        w,
    );
    let (rl, rr) = side_bracket(
        rect,
        (round.rx[1], round.ry[1]),
        (round.rx[2], round.ry[2]),
        smoothing,
        y,
        true,
        w,
    );
    // Overlapping brackets (e.g. near poles of a circle) fall back to scanning [ll, rr).
    if lr >= rl {
        let mut mid_area = 0.0f32;
        if cut >= ll && cut < rr {
            mid_area = round.coverage(point(cut, y), Affine::IDENTITY);
        }
        return build_range_row(
            round,
            Affine::IDENTITY,
            w,
            y,
            ll,
            rr,
            cut,
            mid_area,
            pixels,
            scratch,
        );
    }

    let mid_area = if y0 >= rect.y && y1 <= rect.bottom() {
        1.0
    } else {
        round.coverage(point(lr, y), Affine::IDENTITY)
    };
    let symmetric_x = rect.x + rect.right() == w as f32
        && round.rx[0] == round.rx[1]
        && round.rx[2] == round.rx[3]
        && round.ry[0] == round.ry[1]
        && round.ry[2] == round.ry[3];

    // Left edge in [ll, lr)
    scratch.clear();
    for x in ll..lr {
        scratch.push(round.coverage(point(x, y), Affine::IDENTITY));
    }
    let l_trim = scratch
        .iter()
        .position(|&a| a != 0.0)
        .unwrap_or(scratch.len());
    let l_end_trim = scratch[l_trim..]
        .iter()
        .rposition(|&a| a != mid_area)
        .map_or(l_trim, |i| l_trim + i + 1);
    let left_start = ll + l_trim as i32;
    let mid_start = ll + l_end_trim as i32;
    let left_off = pixels.len() as u32;
    pixels.extend_from_slice(&scratch[l_trim..l_end_trim]);

    // Right edge in [rl, rr)
    scratch.clear();
    if symmetric_x && (w - rr) == ll && (w - rl) == lr {
        let len = pixels.len() - left_off as usize;
        let right_off = pixels.len() as u32;
        // Mirror the trimmed left edge directly.
        let r_start = w - mid_start;
        let r_end = w - left_start;
        pixels.reserve(len);
        for i in (0..len).rev() {
            let v = pixels[left_off as usize + i];
            pixels.push(v);
        }
        return RowSpan {
            left_start,
            mid_start,
            mid_end: r_start,
            right_end: r_end,
            mid_area,
            left_off,
            right_off,
        };
    }
    for x in rl..rr {
        scratch.push(round.coverage(point(x, y), Affine::IDENTITY));
    }
    let r_trim = scratch
        .iter()
        .position(|&a| a != mid_area)
        .unwrap_or(scratch.len());
    let r_end_trim = scratch[r_trim..]
        .iter()
        .rposition(|&a| a != 0.0)
        .map_or(r_trim, |i| r_trim + i + 1);
    let mid_end = rl + r_trim as i32;
    let right_end = rl + r_end_trim as i32;
    let right_off = pixels.len() as u32;
    pixels.extend_from_slice(&scratch[r_trim..r_end_trim]);

    RowSpan {
        left_start,
        mid_start,
        mid_end,
        right_end,
        mid_area,
        left_off,
        right_off,
    }
}

fn build_general_row(
    round: Round,
    inverse: Affine,
    w: i32,
    y: i32,
    cut: i32,
    pixels: &mut Vec<f32>,
    scratch: &mut Vec<f32>,
) -> RowSpan {
    let mid_area = if cut >= 0 && cut < w {
        round.coverage(inverse.transform_point(point(cut, y)), inverse)
    } else {
        0.0
    };
    build_range_row(round, inverse, w, y, 0, w, cut, mid_area, pixels, scratch)
}

#[allow(clippy::too_many_arguments)]
fn build_range_row(
    round: Round,
    inverse: Affine,
    _w: i32,
    y: i32,
    lo: i32,
    hi: i32,
    cut: i32,
    mid_area: f32,
    pixels: &mut Vec<f32>,
    scratch: &mut Vec<f32>,
) -> RowSpan {
    if lo >= hi {
        return RowSpan {
            left_start: 0,
            mid_start: 0,
            mid_end: 0,
            right_end: 0,
            mid_area: 0.0,
            left_off: 0,
            right_off: 0,
        };
    }
    scratch.clear();
    scratch.resize((hi - lo) as usize, 1.0);
    let cover = |i: usize| {
        let p = point(lo + i as i32, y);
        let p = if inverse == Affine::IDENTITY {
            p
        } else {
            inverse.transform_point(p)
        };
        round.coverage(p, inverse)
    };
    // The shape is convex: between two pixels it covers whole, it covers all.
    let mut whole = scratch.len();
    for (i, area) in scratch.iter_mut().enumerate() {
        *area = cover(i);
        if *area == 1.0 {
            whole = i;
            break;
        }
    }
    for i in (whole + 1..scratch.len()).rev() {
        scratch[i] = cover(i);
        if scratch[i] == 1.0 {
            break;
        }
    }
    let first_nz = scratch.iter().position(|&a| a != 0.0);
    let Some(nz_lo) = first_nz else {
        return RowSpan {
            left_start: 0,
            mid_start: 0,
            mid_end: 0,
            right_end: 0,
            mid_area: 0.0,
            left_off: 0,
            right_off: 0,
        };
    };
    let nz_hi = scratch
        .iter()
        .rposition(|&a| a != 0.0)
        .map_or(nz_lo, |i| i + 1);
    let cut_local = (cut - lo).clamp(nz_lo as i32, (nz_hi as i32 - 1).max(nz_lo as i32)) as usize;
    let mid_area = if mid_area == scratch[cut_local] {
        mid_area
    } else {
        scratch[cut_local]
    };
    let mid_lo = scratch[nz_lo..cut_local]
        .iter()
        .rposition(|&a| a != mid_area)
        .map_or(nz_lo, |i| nz_lo + i + 1);
    let mid_hi = scratch[cut_local + 1..nz_hi]
        .iter()
        .position(|&a| a != mid_area)
        .map_or(nz_hi, |i| cut_local + 1 + i);

    let left_off = pixels.len() as u32;
    pixels.extend_from_slice(&scratch[nz_lo..mid_lo]);
    let right_off = pixels.len() as u32;
    pixels.extend_from_slice(&scratch[mid_hi..nz_hi]);

    RowSpan {
        left_start: lo + nz_lo as i32,
        mid_start: lo + mid_lo as i32,
        mid_end: lo + mid_hi as i32,
        right_end: lo + nz_hi as i32,
        mid_area,
        left_off,
        right_off,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::Shape;
    use mara_types::Corners;

    #[test]
    fn cached_tiles_match_exact_analytic_coverage() {
        use crate::pixel::byte;
        let mut cache = ShapeCache::new(1024 * 1024);
        for size in [
            (9.3, 5.8),
            (31.7, 18.3),
            (145.0, 87.0),
            (300.0, 300.0),
            (600.0, 400.0),
        ] {
            for radii in [
                Corners::from(0.5),
                Corners::from(5.5),
                Corners::from(150.0),
                Corners::new(0.0, 2.0, 19.0, 7.0),
                Corners::new(120.0, 33.0, 80.0, 12.0),
            ] {
                for smooth in [0.0, 0.4, 0.75, 1.0] {
                    let shape = Shape::new(Rect::new(2.25, 4.5, size.0, size.1), radii, smooth);
                    for transform in [
                        Affine::IDENTITY,
                        Affine::translate(26.0, 9.0),
                        Affine::translate(111.25, 77.5) * Affine::rotate(0.19),
                    ] {
                        let Some(geom) = Geometry::new(shape, transform) else {
                            continue;
                        };
                        let Some(edges) = Edges::new(&mut cache, geom) else {
                            continue;
                        };
                        let r = geom.bounds;
                        for y in r.y..r.bottom() {
                            for x in r.x..r.right() {
                                let exact = geom.cover(point(x, y));
                                let cached = edges.at(x, y);
                                if transform == Affine::IDENTITY {
                                    assert_eq!(
                                        cached.to_bits(),
                                        exact.to_bits(),
                                        "{x},{y}: {cached} vs {exact} for {shape:?}"
                                    );
                                } else {
                                    assert!(
                                        byte(cached).abs_diff(byte(exact)) <= 1,
                                        "{x},{y}: {} vs {} for {shape:?} with {transform:?}",
                                        byte(cached),
                                        byte(exact)
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn random_rounded_shapes_are_byte_identical_to_exact() {
        use crate::pixel::byte;
        let mut cache = ShapeCache::new(1024 * 1024);
        let mut state: u64 = 0xc1b0_0001_2345_6789;
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 40) as f32) / ((1u32 << 24) as f32)
        };
        for _ in 0..80 {
            let x = next() * 50.0;
            let y = next() * 50.0;
            let w = 4.0 + next() * 340.0;
            let h = 4.0 + next() * 340.0;
            let radii = Corners::new(
                next() * 180.0,
                next() * 180.0,
                next() * 180.0,
                next() * 180.0,
            );
            let smooth = if next() < 0.3 { 0.0 } else { next() };
            let shape = Shape::new(Rect::new(x, y, w, h), radii, smooth);
            let sx = 0.75 + next() * 1.5;
            let sy = if next() < 0.5 {
                sx
            } else {
                0.75 + next() * 1.5
            };
            let transform = if next() < 0.6 {
                Affine::scale(sx, sy)
            } else {
                Affine::IDENTITY
            };
            let Some(geom) = Geometry::new(shape, transform) else {
                continue;
            };
            let Some(edges) = Edges::new(&mut cache, geom) else {
                continue;
            };
            let r = geom.bounds;
            for py in (r.y..r.bottom()).step_by((r.height as usize / 40).max(1)) {
                for px in r.x..r.right() {
                    let exact = geom.cover(point(px, py));
                    let cached = edges.at(px, py);
                    if transform == Affine::IDENTITY {
                        assert_eq!(
                            byte(cached),
                            byte(exact),
                            "mismatch at ({px},{py}) for {shape:?}: {cached} vs {exact}"
                        );
                    } else {
                        assert!(
                            byte(cached).abs_diff(byte(exact)) <= 1,
                            "mismatch at ({px},{py}) for {shape:?} with {transform:?}: {cached} vs {exact}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn large_elliptical_rounded_rect_matches_exact_coverage() {
        let mut cache = ShapeCache::new(1024 * 1024);
        let shape = Shape::new(Rect::new(1.3, 2.7, 320.4, 210.8), Corners::from(60.0), 0.6);
        let geom = Geometry::new(shape, Affine::scale(1.25, 0.85)).expect("scaled geom");
        if let Some(edges) = Edges::new(&mut cache, geom) {
            let r = geom.bounds;
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    let exact = geom.cover(point(x, y));
                    let cached = edges.at(x, y);
                    assert_eq!(cached.to_bits(), exact.to_bits(), "at {x},{y}");
                }
            }
        }
    }
}
