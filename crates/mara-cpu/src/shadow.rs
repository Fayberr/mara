use crate::blur::{blur, halo, sigma};
use crate::pixel::{byte, channels, over, pack, paint, scale};
use crate::round_cache::{Edges, ShapeCache};
use crate::shadow_box::cut;
use crate::shape::{Geometry, Round, placed};
use crate::storage::{Cache, Pool, area, bounds, intersect, outset, point};
use mara_scene::{ShadowOp, Shape};
use mara_types::{Affine, Corners, IntRect, Point, Rect};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ShadowKey([u32; 10]);

#[derive(Debug)]
pub(crate) struct ShadowMask {
    rect: IntRect,
    alpha: Vec<u8>,
}

pub(crate) type ShadowCache = Cache<ShadowKey, ShadowMask>;

#[derive(Clone, Copy)]
struct Axis {
    origin: f32,
    keep: f32,
    removed: f32,
}

impl Axis {
    fn new(origin: f32, size: f32, first_radius: f32, last_radius: f32, margin: i32) -> Self {
        let keep = first_radius.ceil() + margin as f32 + 2.0;
        let removed = (size - keep - last_radius.ceil() - margin as f32 - 3.0)
            .floor()
            .max(0.0);
        Self {
            origin: origin.floor(),
            keep,
            removed,
        }
    }

    fn map(self, p: f32) -> f32 {
        let p = p - self.origin;
        p - (p - self.keep).max(0.0).min(self.removed)
    }
    #[inline]
    fn aligned(self, p: i32) -> i32 {
        let p = p.saturating_sub(self.origin as i32);
        p - p
            .saturating_sub(self.keep as i32)
            .max(0)
            .min(self.removed as i32)
    }
}

impl ShadowMask {
    #[inline]
    fn row(&self, y: i32) -> &[u8] {
        if (self.rect.y..self.rect.bottom()).contains(&y) {
            let start = (y - self.rect.y) as usize * self.rect.width as usize;
            &self.alpha[start..start + self.rect.width as usize]
        } else {
            &[]
        }
    }

    #[inline]
    fn get(&self, x: i32, y: i32) -> u8 {
        if (self.rect.x..self.rect.right()).contains(&x)
            && (self.rect.y..self.rect.bottom()).contains(&y)
        {
            self.alpha
                [(y - self.rect.y) as usize * self.rect.width as usize + (x - self.rect.x) as usize]
        } else {
            0
        }
    }

    #[inline]
    fn sample(&self, x: f32, y: f32) -> u8 {
        let (x, y) = (x - 0.5, y - 0.5);
        let (i, j) = (x.floor() as i32, y.floor() as i32);
        let (u, v) = (x - i as f32, y - j as f32);
        let lerp = |a: u8, b: u8| f32::from(a) * (1.0 - u) + f32::from(b) * u;
        (lerp(self.get(i, j), self.get(i + 1, j)) * (1.0 - v)
            + lerp(self.get(i, j + 1), self.get(i + 1, j + 1)) * v
            + 0.5) as u8
    }
}

fn spread_shape(shape: Shape, offset: Point, amount: f32) -> Shape {
    let c = shape.normalized_radii();
    let radius = |r: f32| {
        if amount > 0.0 && r < amount {
            // CSS shadow spread leaves a sharp corner sharp, easing in the
            // radii of corners that were smaller than the spread.
            r + amount * (1.0 - (1.0 - r / amount).powi(3))
        } else {
            (r + amount).max(0.0)
        }
    };
    Shape::new(
        shape.rect.translate(offset).outset(amount),
        Corners::new(
            radius(c.top_left),
            radius(c.top_right),
            radius(c.bottom_right),
            radius(c.bottom_left),
        ),
        shape.smoothing,
    )
}

fn make_mask(
    round: Round,
    rect: IntRect,
    sigma: f32,
    rounds: &mut ShapeCache,
    pool: &mut Pool,
) -> ShadowMask {
    let mut pixels = pool.take(area(rect));
    pixels.fill(0);
    let coverage = intersect(rect, bounds(round.rect));
    // Often those of the box itself, which are at hand.
    let edges =
        Geometry::from_round(round, Affine::IDENTITY).and_then(|geom| Edges::new(rounds, geom));
    for y in coverage.y..coverage.bottom() {
        let index = (y - rect.y) as usize * rect.width as usize + (coverage.x - rect.x) as usize;
        let row = &mut pixels[index..index + coverage.width as usize];
        let edge = edges.as_ref().and_then(|edges| edges.row(y));
        let (l, r) = edge
            .as_ref()
            .map_or_else(|| round.solid_span(y), |row| row.solid_span());
        let left = (l - coverage.x).clamp(0, coverage.width) as usize;
        let right = (r - coverage.x).clamp(left as i32, coverage.width) as usize;
        let (start, tail) = row.split_at_mut(left);
        let (middle, end) = tail.split_at_mut(right - left);
        middle.fill(0xff000000);
        for (start_x, span) in [(coverage.x, start), (coverage.x + right as i32, end)] {
            for (i, dst) in span.iter_mut().enumerate() {
                let x = start_x + i as i32;
                let area = edge.as_ref().map_or_else(
                    || round.coverage(point(x, y), Affine::IDENTITY),
                    |row| row.at(x),
                );
                *dst = u32::from(byte(area)) << 24;
            }
        }
    }
    blur(rect, &mut pixels, sigma, false, pool);
    let alpha = pixels.iter().map(|p| (p >> 24) as u8).collect();
    pool.give(pixels);
    ShadowMask { rect, alpha }
}

/// True when `outer` and `inner` are two concentric hard outer spread shadows
/// cast by the same shape and transform, so they can be drawn as one surface
/// without the outer band leaking through the inner corner.
pub(crate) fn shares_hard_ring(outer: &ShadowOp, inner: &ShadowOp) -> bool {
    !outer.inset
        && !inner.inset
        && outer.blur == 0.0
        && inner.blur == 0.0
        && outer.offset == Point::ZERO
        && inner.offset == Point::ZERO
        && outer.spread > inner.spread
        && inner.spread > 0.0
        && outer.shape == inner.shape
        && outer.transform == inner.transform
}

impl crate::CpuRenderer {
    /// Composites two concentric hard outer spread shadows in one pass so the
    /// outer band never leaks under the inner band's anti-aliased inner edge.
    pub(crate) fn shadow_ring(
        &mut self,
        outer: &ShadowOp,
        inner: &ShadowOp,
        covered: bool,
        dst: &mut crate::storage::Surface<'_>,
        context: crate::ClipContext<'_>,
    ) {
        let (transform, shape) = match outer.transform.0 {
            [1.0, 0.0, 0.0, 1.0, x, y] => {
                let mut shape = outer.shape;
                shape.rect = shape.rect.translate(Point::new(x, y));
                (Affine::IDENTITY, shape)
            }
            _ => (outer.transform, outer.shape),
        };
        let Some(original) = Geometry::new(shape, transform) else {
            return;
        };
        let inner_round = Round::new(spread_shape(shape, Point::ZERO, inner.spread));
        let outer_round = Round::new(spread_shape(shape, Point::ZERO, outer.spread));
        let visible = intersect(
            bounds(transform.transform_rect(outer_round.rect)),
            context.rect,
        );
        let inner_color = channels(inner.color.to_premul_bgra8());
        let outer_color = channels(outer.color.to_premul_bgra8());
        if visible.is_empty() || (inner_color[3] == 0.0 && outer_color[3] == 0.0) {
            return;
        }
        let inverse = original.inverse;
        let base_edges = Edges::new(&mut self.rounds, original);
        let inner_edges = Geometry::from_round(inner_round, transform)
            .and_then(|geom| Edges::new(&mut self.rounds, geom));
        let outer_edges = Geometry::from_round(outer_round, transform)
            .and_then(|geom| Edges::new(&mut self.rounds, geom));

        for y in visible.y..visible.bottom() {
            let (left, right) = if inverse == Affine::IDENTITY {
                original.round.solid_span(y)
            } else {
                (0, 0)
            };
            let left = left.saturating_sub(visible.x).clamp(0, visible.width) as usize;
            let right = right
                .saturating_sub(visible.x)
                .clamp(left as i32, visible.width) as usize;
            let row = dst.row_mut(visible.x, y, visible.width);
            let (start, tail) = row.split_at_mut(left);
            let end = &mut tail[right - left..];
            for (start_x, span) in [(visible.x, start), (visible.x + right as i32, end)] {
                for (i, dst) in span.iter_mut().enumerate() {
                    let x = start_x + i as i32;
                    let p = point(x, y);
                    let local = inverse.transform_point(p);
                    let c0 = if x < original.bounds.x
                        || x >= original.bounds.right()
                        || y < original.bounds.y
                        || y >= original.bounds.bottom()
                    {
                        0.0
                    } else {
                        base_edges
                            .as_ref()
                            .map_or_else(|| original.cover(p), |e| e.at(x, y))
                    };
                    if c0 == 1.0 {
                        continue;
                    }
                    let c0 = cut(c0, covered);
                    let c1 = inner_edges
                        .as_ref()
                        .map_or_else(|| inner_round.coverage(local, inverse), |e| e.at(x, y));
                    let c2 = outer_edges
                        .as_ref()
                        .map_or_else(|| outer_round.coverage(local, inverse), |e| e.at(x, y));
                    let a_inner = (c1 - c0).max(0.0);
                    let a_outer = (c2 - c1).max(0.0);
                    if a_inner == 0.0 && a_outer == 0.0 {
                        continue;
                    }
                    let mask = context.cover(x, y);
                    let w_in = a_inner * mask;
                    let w_out = a_outer * mask;
                    let src = pack([
                        inner_color[0] * w_in + outer_color[0] * w_out,
                        inner_color[1] * w_in + outer_color[1] * w_out,
                        inner_color[2] * w_in + outer_color[2] * w_out,
                        inner_color[3] * w_in + outer_color[3] * w_out,
                    ]);
                    *dst = over(src, *dst);
                }
            }
        }
    }

    pub(crate) fn shadow(
        &mut self,
        op: &ShadowOp,
        covered: bool,
        dst: &mut crate::storage::Surface<'_>,
        context: crate::ClipContext<'_>,
    ) {
        let (transform, shape) = match op.transform.0 {
            [1.0, 0.0, 0.0, 1.0, x, y] => {
                let mut shape = op.shape;
                shape.rect = shape.rect.translate(Point::new(x, y));
                (Affine::IDENTITY, shape)
            }
            _ => (op.transform, op.shape),
        };
        let Some(original) = Geometry::new(shape, transform) else {
            return;
        };
        let inverse = original.inverse;
        let sigma = sigma(op.blur * 0.5);
        let padding = halo(sigma);
        let spread = if op.inset { -op.spread } else { op.spread };
        let spread_shape = spread_shape(shape, op.offset, spread);
        let mut round = Round::new(spread_shape);
        let visible = if op.inset {
            original.bounds
        } else {
            bounds(transform.transform_rect(round.rect.outset(padding as f32)))
        };
        let visible = intersect(visible, context.rect);
        let color = op.color.to_premul_bgra8();
        if visible.is_empty() || color >> 24 == 0 || (!op.inset && spread_shape.rect.is_empty()) {
            return;
        }

        let hard = sigma == 0.0 || spread_shape.rect.is_empty();
        if hard && shape == spread_shape {
            return;
        }
        let x_axis = Axis::new(
            round.rect.x,
            round.rect.width,
            round.rx[0].max(round.rx[3]),
            round.rx[1].max(round.rx[2]),
            padding,
        );
        let y_axis = Axis::new(
            round.rect.y,
            round.rect.height,
            round.ry[0].max(round.ry[1]),
            round.ry[3].max(round.ry[2]),
            padding,
        );
        let original_round = round;
        round.rect = Rect::new(
            round.rect.x - x_axis.origin,
            round.rect.y - y_axis.origin,
            round.rect.width - x_axis.removed,
            round.rect.height - y_axis.removed,
        );

        let mask_rect = outset(bounds(round.rect), padding);
        let mut fallback = None;
        let mask = if hard {
            None
        } else if area(mask_rect) > 2 * 1024 * 1024 {
            // An unusually large corner may leave no straight section to
            // compress. Keep only the mask window whose pixels can be sampled.
            let local = inverse.transform_rect(Rect::from(visible));
            let (x0, x1) = (x_axis.map(local.x), x_axis.map(local.right()));
            let (y0, y1) = (y_axis.map(local.y), y_axis.map(local.bottom()));
            let needed = outset(
                bounds(Rect::from_ltrb(x0 - 1.0, y0 - 1.0, x1 + 1.0, y1 + 1.0)),
                padding,
            );
            let clipped = intersect(mask_rect, needed);
            let _ = fallback.insert(make_mask(
                round,
                clipped,
                sigma,
                &mut self.rounds,
                &mut self.pool,
            ));
            fallback.as_ref()
        } else {
            let r = round.rect;
            let [tl, tr, br, bl] = round.rx;
            let key = ShadowKey(
                [
                    r.x,
                    r.y,
                    r.width,
                    r.height,
                    tl,
                    tr,
                    br,
                    bl,
                    shape.smoothing,
                    sigma,
                ]
                .map(f32::to_bits),
            );
            if self.shadows.get(&key).is_none() {
                let mask = make_mask(round, mask_rect, sigma, &mut self.rounds, &mut self.pool);
                let bytes = mask.alpha.capacity();
                Some(self.shadows.insert(key, mask, bytes))
            } else {
                self.shadows.get(&key)
            }
        };

        // A soft shadow of a growing box keeps the mask of its full size. The box
        // itself has upright edges all the same, so its inside is skipped by rows.
        let original = placed(shape, transform)
            .filter(|_| !hard)
            .and_then(|(shape, _)| Geometry::new(shape, Affine::IDENTITY))
            .unwrap_or(original);
        let edges = Edges::new(&mut self.rounds, original);
        if let Some(mask) = mask.filter(|_| inverse == Affine::IDENTITY && context.node.is_none()) {
            let mut work = AlignedShadow {
                dst,
                mask,
                visible,
                axes: [x_axis, y_axis],
                original,
                edges,
                color,
                covered,
            };
            work.draw(op.inset);
            return;
        }

        // Each pixel receives a single shadow sample. The original contour
        // clips it even if the caller paints a translucent fill afterward.
        for y in visible.y..visible.bottom() {
            let (left, right) = if !op.inset && original.inverse == Affine::IDENTITY {
                original.round.solid_span(y)
            } else {
                (0, 0)
            };
            let left = left.saturating_sub(visible.x).clamp(0, visible.width) as usize;
            let right = right
                .saturating_sub(visible.x)
                .clamp(left as i32, visible.width) as usize;
            let row = dst.row_mut(visible.x, y, visible.width);
            let (start, tail) = row.split_at_mut(left);
            let end = &mut tail[right - left..];
            let aligned = inverse == Affine::IDENTITY;
            let mapped_y = y_axis.map(y as f32 + 0.5).floor() as i32;
            // Beside the box and inside the clips the mask is all there is.
            let (full_from, full_to) = context.full_span(y);
            let beside = |from: i32, to: i32| {
                let (from, to) = (from.max(full_from), to.min(full_to));
                (from, to.max(from))
            };
            let bare = if op.inset || !aligned || mask.is_none() {
                [(0, 0); 2]
            } else if (original.bounds.y..original.bounds.bottom()).contains(&y) {
                [
                    beside(visible.x, original.bounds.x.min(visible.right())),
                    beside(original.bounds.right().max(visible.x), visible.right()),
                ]
            } else {
                [beside(visible.x, visible.right()), (0, 0)]
            };
            for (start_x, span) in [(visible.x, start), (visible.x + right as i32, end)] {
                if let Some(mask) = mask {
                    for (from, to) in bare {
                        let from = (from - start_x).clamp(0, span.len() as i32);
                        let to = (to - start_x).clamp(from, span.len() as i32);
                        apply_patch(
                            &mut span[from as usize..to as usize],
                            mask.row(y_axis.aligned(y)),
                            start_x + from,
                            (x_axis.origin as i32).saturating_add(mask.rect.x),
                            (x_axis.origin as i32).saturating_add(x_axis.keep as i32),
                            x_axis.removed as i32,
                            color,
                        );
                    }
                }
                for (i, dst) in span.iter_mut().enumerate() {
                    let x = start_x + i as i32;
                    if bare.iter().any(|&(from, to)| x >= from && x < to) {
                        continue;
                    }
                    let p = point(x, y);
                    let local = inverse.transform_point(p);
                    let clip = if x < original.bounds.x
                        || x >= original.bounds.right()
                        || y < original.bounds.y
                        || y >= original.bounds.bottom()
                    {
                        0.0
                    } else {
                        edges
                            .as_ref()
                            .map_or_else(|| original.cover(p), |edges| edges.at(x, y))
                    };
                    let clip = cut(clip, covered);
                    let side = if op.inset { clip } else { 1.0 - clip };
                    if side == 0.0 {
                        continue;
                    }
                    let coverage = match mask {
                        Some(mask) if aligned => {
                            f32::from(mask.get(x_axis.map(local.x).floor() as i32, mapped_y))
                                / 255.0
                        }
                        Some(mask) => {
                            f32::from(mask.sample(x_axis.map(local.x), y_axis.map(local.y))) / 255.0
                        }
                        None => original_round.coverage(local, inverse),
                    };
                    let coverage = if hard {
                        // A hard shadow and its occluding shape share one
                        // pixel footprint. Subtract their geometric overlap.
                        let overlap =
                            if coverage == 0.0 || coverage == 1.0 || clip == 0.0 || clip == 1.0 {
                                coverage.min(clip)
                            } else {
                                crate::shape_coverage::intersection(
                                    original.round,
                                    original_round,
                                    local,
                                    inverse,
                                )
                            };
                        (if op.inset { clip } else { coverage } - overlap).max(0.0)
                    } else {
                        (if op.inset { 1.0 - coverage } else { coverage }) * side
                    };
                    let clips = if x >= full_from && x < full_to {
                        1.0
                    } else {
                        context.cover(x, y)
                    };
                    *dst = over(scale(color, byte(coverage * clips)), *dst);
                }
            }
        }
    }
}

struct AlignedShadow<'a, 'b> {
    dst: &'a mut crate::storage::Surface<'b>,
    mask: &'a ShadowMask,
    visible: IntRect,
    axes: [Axis; 2],
    original: Geometry,
    edges: Option<Edges>,
    color: u32,
    covered: bool,
}

impl AlignedShadow<'_, '_> {
    fn draw(&mut self, inset: bool) {
        let [xa, ya] = self.axes;
        let width = self.visible.width;
        for y in self.visible.y..self.visible.bottom() {
            let edge_row = self.edges.as_ref().and_then(|edges| edges.row(y));
            let alpha = self.mask.row(ya.aligned(y));
            let x0 = (xa.origin as i32).saturating_add(self.mask.rect.x);
            let start_repeat = (xa.origin as i32).saturating_add(xa.keep as i32);
            let repeat = xa.removed as i32;
            let apply = |row: &mut [u32], x: i32| {
                apply_patch(row, alpha, x, x0, start_repeat, repeat, self.color);
            };
            let (left, right) = if inset {
                (0, 0)
            } else {
                let run = edge_row.as_ref().map(|edge| edge.center());
                match run {
                    Some((left, right, 1.0)) => (left, right),
                    _ => self.original.round.solid_span(y),
                }
            };
            let left = left.saturating_sub(self.visible.x).clamp(0, width) as usize;
            let right = right
                .saturating_sub(self.visible.x)
                .clamp(left as i32, width) as usize;
            let row = self.dst.row_mut(self.visible.x, y, width);
            let (start, tail) = row.split_at_mut(left);
            let end = &mut tail[right - left..];
            let y_intersects = (self.original.bounds.y..self.original.bounds.bottom()).contains(&y);
            for (start_x, span) in [
                (self.visible.x, start),
                (self.visible.x + right as i32, end),
            ] {
                let left = (self.original.bounds.x - start_x).clamp(0, span.len() as i32) as usize;
                let right = (self.original.bounds.right() - start_x)
                    .clamp(left as i32, span.len() as i32) as usize;
                let step = |x: i32| {
                    alpha
                        .get((xa.aligned(x) - self.mask.rect.x) as usize)
                        .copied()
                        .unwrap_or(0)
                };
                if !y_intersects {
                    apply(span, start_x);
                    continue;
                }
                let (outside_left, rest) = span.split_at_mut(left);
                let (edge, outside_right) = rest.split_at_mut(right - left);
                if !inset {
                    apply(outside_left, start_x);
                    apply(outside_right, start_x + right as i32);
                }
                for (i, dst) in edge.iter_mut().enumerate() {
                    let x = start_x + (i + left) as i32;
                    let shape = edge_row
                        .as_ref()
                        .map_or_else(|| self.original.cover(point(x, y)), |edge| edge.at(x));
                    let mask = f32::from(step(x));
                    let alpha = if inset {
                        (255.0 - mask) * shape
                    } else {
                        mask * (1.0 - cut(shape, self.covered))
                    };
                    *dst = over(scale(self.color, (alpha + 0.5) as u8), *dst);
                }
            }
        }
    }
}

fn apply_patch(row: &mut [u32], alpha: &[u8], x: i32, x0: i32, cut: i32, stretch: i32, color: u32) {
    if alpha.is_empty() || row.is_empty() {
        return;
    }
    let draw = |dst: &mut [u32], source: i32| {
        let start = 0_i32.saturating_sub(source).clamp(0, dst.len() as i32) as usize;
        let end = (alpha.len() as i32)
            .saturating_sub(source)
            .clamp(start as i32, dst.len() as i32) as usize;
        if start == end {
            return;
        }
        let offset = (source + start as i32) as usize;
        let mut pixels = [0; 128];
        for (out, mask) in dst[start..end]
            .chunks_mut(128)
            .zip(alpha[offset..offset + end - start].chunks(128))
        {
            for (p, &a) in pixels.iter_mut().zip(mask) {
                *p = scale(color, a);
            }
            crate::simd::over_span(out, &pixels[..out.len()]);
        }
    };
    if stretch == 0 {
        draw(row, x - x0);
        return;
    }
    let l = cut.saturating_sub(x).clamp(0, row.len() as i32) as usize;
    let r = cut
        .saturating_add(stretch)
        .saturating_sub(x)
        .clamp(l as i32, row.len() as i32) as usize;
    let (left, rest) = row.split_at_mut(l);
    let (center, right) = rest.split_at_mut(r - l);
    draw(left, x - x0);
    if !center.is_empty() {
        paint(
            center,
            scale(color, alpha.get((cut - x0) as usize).copied().unwrap_or(0)),
        );
    }
    draw(right, x + r as i32 - stretch - x0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CpuRenderer, Damage, Target};
    use mara_scene::{GlyphKey, GlyphSource, Op, RectOp, Scene};
    use mara_types::Color;

    struct NoGlyphs;

    impl GlyphSource for NoGlyphs {
        fn rasterize(&mut self, _key: &GlyphKey) -> Option<mara_scene::GlyphBitmap> {
            None
        }
    }

    #[test]
    fn focus_ring_has_no_outer_bleed_at_inner_corner() {
        for (name, bg, inner, outer) in [
            (
                "light",
                Color::hex(0xebdfcf),
                Color::WHITE,
                Color::hex(0x1e3a8a),
            ),
            (
                "dark",
                Color::hex(0x4a3f32),
                Color::BLACK,
                Color::hex(0xadc6ff),
            ),
        ] {
            for scale in [1.0_f32, 1.25_f32, 1.5_f32, 2.0_f32] {
                let (w, h) = ((64.0 * scale).ceil() as u32, (64.0 * scale).ceil() as u32);
                let shape = Shape::rounded(
                    Rect::new(12.0 * scale, 12.0 * scale, 40.0 * scale, 40.0 * scale),
                    20.0 * scale,
                );
                let mut scene = Scene::new((w, h), bg);
                let mut outer_op = ShadowOp::new(shape, outer, Point::ZERO, 0.0);
                outer_op.spread = 3.0 * scale;
                let mut inner_op = ShadowOp::new(shape, inner, Point::ZERO, 0.0);
                inner_op.spread = 1.0 * scale;
                scene.push(Op::Shadow(outer_op));
                scene.push(Op::Shadow(inner_op));

                let mut pixels = vec![0u32; (w * h) as usize];
                let mut renderer = CpuRenderer::new();
                {
                    let mut target = Target::new(&mut pixels, w, h);
                    renderer.render(&scene, &Damage::Full, &mut NoGlyphs, &mut target);
                }

                // The interior must stay completely untouched (bg color).
                let center = pixels[(h / 2 * w + w / 2) as usize];
                assert_eq!(
                    center,
                    bg.to_premul_bgra8(),
                    "{name} {scale}x: interior changed"
                );

                // Inside the inner spread boundary (distance < 0.75 * scale from base),
                // every pixel must be a pure blend of `bg` and `inner` with zero `outer` leak.
                let base_r = 20.0 * scale;
                let cx = 32.0 * scale;
                let cy = 32.0 * scale;
                let bg_c = [
                    (bg.r * 255.0).round() as i32,
                    (bg.g * 255.0).round() as i32,
                    (bg.b * 255.0).round() as i32,
                ];
                let in_c = [
                    (inner.r * 255.0).round() as i32,
                    (inner.g * 255.0).round() as i32,
                    (inner.b * 255.0).round() as i32,
                ];
                let max_b = bg_c[2].max(in_c[2]);
                let min_b = bg_c[2].min(in_c[2]);
                for y in 0..h {
                    for x in 0..w {
                        let dx = x as f32 + 0.5 - cx;
                        let dy = y as f32 + 0.5 - cy;
                        let dist = (dx * dx + dy * dy).sqrt();
                        if dist >= base_r - 1.0 && dist <= base_r + 0.25 * scale {
                            let p = pixels[(y * w + x) as usize];
                            let b = (p & 0xff) as i32;
                            if name == "dark" {
                                assert!(
                                    b <= max_b + 1,
                                    "{name} {scale}x: light-blue bleed at ({x},{y}) dist={dist:.2}: b={b} > {max_b}"
                                );
                            } else {
                                assert!(
                                    b >= min_b - 1,
                                    "{name} {scale}x: dark-blue bleed at ({x},{y}) dist={dist:.2}: b={b} < {min_b}"
                                );
                            }
                        }
                    }
                }
                // Also verify with a painted interior control on top that rendering runs cleanly.
                scene.push(Op::Rect(RectOp::new(shape, bg)));
                let mut target = Target::new(&mut pixels, w, h);
                renderer.render(&scene, &Damage::Full, &mut NoGlyphs, &mut target);
            }
        }
    }

    #[test]
    fn nothing_shines_through_between_a_box_and_its_shadow() {
        let (red, blue) = (Color::hex(0xff0000), Color::hex(0x0000ff));
        for scale in [1.0_f32, 1.25] {
            let shape = Shape::rounded(Rect::new(10.3, 10.0, 40.0, 40.0), 14.0 * scale);
            let mut scene = Scene::new((64, 64), Color::WHITE);
            for spread in [6.0, 3.0] {
                let mut op = ShadowOp::new(shape, red, Point::ZERO, 0.0);
                op.spread = spread * scale;
                scene.push(Op::Shadow(op));
            }
            scene.push(Op::Rect(RectOp::new(shape, blue)));
            let mut pixels = vec![0u32; 64 * 64];
            let mut target = Target::new(&mut pixels, 64, 64);
            CpuRenderer::new().render(&scene, &Damage::Full, &mut NoGlyphs, &mut target);
            // White has green, the box and its shadow have none.
            for y in 12..48 {
                for x in 12..48 {
                    let green = pixels[y * 64 + x] >> 8 & 0xff;
                    assert!(green <= 1, "{scale}: fringe {green} at {x},{y}");
                }
            }
        }
    }
}
