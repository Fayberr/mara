use crate::pixel::{Pixel, paint};
use crate::shape::{Geometry, Round};
use crate::storage::{Cache, Surface, point};
use mara_types::{Affine, IntRect, Rect};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct PatchKey([u32; 33]);

#[derive(Debug)]
pub(crate) struct Patch {
    width: usize,
    pixels: Vec<Pixel>,
}

pub(crate) type PatchCache = Cache<PatchKey, Patch>;

pub(crate) struct Rim {
    pub widths: [f32; 4],
    pub colors: [Pixel; 4],
    pub fill: Option<Pixel>,
}

pub(crate) fn draw(
    cache: &mut PatchCache,
    outer: Geometry,
    rect: IntRect,
    rim: Rim,
    dst: &mut Surface<'_>,
) -> bool {
    let Some(outer_round) = outer.device_round() else {
        return false;
    };
    let b = outer.bounds;
    let [t, r, bottom, l] = rim.widths;
    let at = outer_round.rect;
    let px = at.x - b.x as f32;
    let py = at.y - b.y as f32;
    let x_end = b.right() as f32 - at.right();
    let y_end = b.bottom() as f32 - at.bottom();
    let [tl, tr, br, bl] = outer_round.rx;
    let width = |edge: f32, radius: f32, rim: f32| {
        ((edge + radius.max(rim)).ceil() as i32).saturating_add(1)
    };
    let left = width(px, tl.max(bl), l).min(b.width);
    let top = width(py, tl.max(tr), t).min(b.height);
    let dx = (b.width - left - width(x_end, tr.max(br), r) - 1).max(0);
    let dy = (b.height - top - width(y_end, bl.max(br), bottom) - 1).max(0);
    let (w, h) = (b.width - dx, b.height - dy);
    if i64::from(w) * i64::from(h) > 65_536 {
        return false;
    }
    let reduce = |mut round: Round| {
        round.rect = Rect::new(
            round.rect.x - b.x as f32,
            round.rect.y - b.y as f32,
            round.rect.width - dx as f32,
            round.rect.height - dy as f32,
        );
        round
    };
    let inner = reduce(outer_round.inner(rim.widths));
    let outer_round = reduce(outer_round);
    let [itl, itr, ibr, ibl] = inner.rx;
    let [iyl, iyr, iyb, iyt] = inner.ry;
    let [ot, rt, bt, lt] = rim.colors;
    let key = PatchKey([
        w as u32,
        h as u32,
        ot,
        rt,
        bt,
        lt,
        rim.fill.unwrap_or(0),
        u32::from(rim.fill.is_some()),
        t.to_bits(),
        r.to_bits(),
        bottom.to_bits(),
        l.to_bits(),
        outer_round.smoothing().to_bits(),
        tl.to_bits(),
        tr.to_bits(),
        br.to_bits(),
        bl.to_bits(),
        itl.to_bits(),
        itr.to_bits(),
        ibr.to_bits(),
        ibl.to_bits(),
        iyl.to_bits(),
        iyr.to_bits(),
        iyb.to_bits(),
        iyt.to_bits(),
        outer_round.rect.x.to_bits(),
        outer_round.rect.y.to_bits(),
        outer_round.rect.width.to_bits(),
        outer_round.rect.height.to_bits(),
        inner.rect.x.to_bits(),
        inner.rect.y.to_bits(),
        inner.rect.width.to_bits(),
        inner.rect.height.to_bits(),
    ]);
    let patch = if let Some(patch) = cache.get(&key) {
        patch
    } else {
        let mut pixels = Vec::with_capacity(w as usize * h as usize);
        let one = rim.colors == [ot; 4];
        for y in 0..h {
            for x in 0..w {
                let p = point(x, y);
                let a = outer_round.coverage(p, Affine::IDENTITY);
                let ring = (a - inner.coverage(p, Affine::IDENTITY)).max(0.0);
                let pixel = if a == 0.0 {
                    0
                } else if ring == 0.0 {
                    if a == 1.0 {
                        rim.fill.unwrap_or(0)
                    } else {
                        crate::border::compose(rim.fill, 0, a, 0.0)
                    }
                } else {
                    let color = if one {
                        ot
                    } else {
                        let weights = crate::shape_coverage::border_sectors(
                            outer_round,
                            inner,
                            p,
                            Affine::IDENTITY,
                            rim.widths,
                        );
                        crate::border::mix_rim(weights, |i| rim.colors[i])
                    };
                    crate::border::compose(rim.fill, color, a, ring)
                };
                pixels.push(pixel);
            }
        }
        let bytes = pixels.capacity() * size_of::<Pixel>();
        cache.insert(
            key,
            Patch {
                width: w as usize,
                pixels,
            },
            bytes,
        )
    };
    let x = rect.x - b.x;
    for y in rect.y..rect.bottom() {
        let y0 = y - b.y;
        let y0 = y0 - (y0 - top).max(0).min(dy);
        let start = y0 as usize * patch.width;
        let src = &patch.pixels[start..start + patch.width];
        row(dst.row_mut(rect.x, y, rect.width), src, x, left, dx);
    }
    true
}

/// Blits a compact row, repeating the stationary center texel across its
/// stretch. The prefix and suffix are contiguous and use the SIMD blend.
pub(crate) fn row(dst: &mut [Pixel], src: &[Pixel], x: i32, cut: i32, stretch: i32) {
    if stretch == 0 {
        let x = x as usize;
        crate::simd::over_span_here(dst, &src[x..x + dst.len()]);
        return;
    }
    let a = (cut - x).clamp(0, dst.len() as i32) as usize;
    let b = (cut + stretch - x).clamp(a as i32, dst.len() as i32) as usize;
    let (left, tail) = dst.split_at_mut(a);
    let (center, right) = tail.split_at_mut(b - a);
    if !left.is_empty() {
        crate::simd::over_span_here(left, &src[x as usize..x as usize + a]);
    }
    paint(center, src[cut as usize]);
    if !right.is_empty() {
        let start = (x + b as i32 - stretch) as usize;
        crate::simd::over_span_here(right, &src[start..start + right.len()]);
    }
}
