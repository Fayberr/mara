//! Rim-only grouping for non-offscreen clipped layers.
//!
//! When two or more draws inside a clipped layer overlap partial rim pixels
//! (`0 < cov < 1`), compositing each draw separately multiplies coverage twice
//! and bleeds the lower draw through the upper draw's edge. Interior pixels
//! stay untouched on the direct path (preserving LCD text and full speed);
//! only rim tiles touched by at least two draws are replayed unclipped into a
//! scratch buffer and composited once over the saved destination pixels.

use crate::CpuRenderer;
use crate::layers::{ClipContext, ClipNode, Coverage, Frame, Pass};
use crate::pixel::{byte, composite, cover_composite, scale};
use crate::round_cache::Edges;
use crate::shape::Round;
use crate::storage::{Surface, area, bounds, intersect, outset};
use mara_scene::{BlendMode, Brush, Op, PathPaint};
use mara_types::{Affine, Corners, IntRect, Rect};

const TILE: i32 = 16;

/// The new pixel in place of the one below, as far as it is let through.
const INSTEAD: [[i32; 2]; 2] = [[1, 0], [0, 0]];

/// Visits every pixel `(x, y)` in `tile` where `node`'s own coverage is
/// strictly partial (`0 < cov < 1`), in row-major order.
fn for_each_rim_pixel(tile: IntRect, node: &ClipNode<'_>, mut f: impl FnMut(i32, i32)) {
    match (&node.coverage, node.bounds) {
        (Coverage::Full, None) | (Coverage::Empty, _) => {}
        (Coverage::Path(mask), None) => {
            for y in tile.y..tile.bottom() {
                let (a0, a1) = mask.active_span(y);
                let (x0, x1) = (a0.max(tile.x), a1.min(tile.right()));
                if x0 >= x1 {
                    continue;
                }
                let (s0, s1) = mask.full_span(y);
                if s0 < s1 {
                    let left_end = s0.min(x1);
                    if x0 < left_end {
                        for (i, &a) in mask.row(x0, y, left_end - x0).iter().enumerate() {
                            if a != 0 && a != 255 {
                                f(x0 + i as i32, y);
                            }
                        }
                    }
                    let right_start = s1.max(x0);
                    if right_start < x1 {
                        for (i, &a) in mask
                            .row(right_start, y, x1 - right_start)
                            .iter()
                            .enumerate()
                        {
                            if a != 0 && a != 255 {
                                f(right_start + i as i32, y);
                            }
                        }
                    }
                } else {
                    for (i, &a) in mask.row(x0, y, x1 - x0).iter().enumerate() {
                        if a != 0 && a != 255 {
                            f(x0 + i as i32, y);
                        }
                    }
                }
            }
        }
        (Coverage::Shape(round, edges), None) => {
            for y in tile.y..tile.bottom() {
                let (a0, a1, s0, s1) = shape_spans(*round, edges.as_ref(), y);
                let (x0, x1) = (a0.max(tile.x), a1.min(tile.right()));
                if x0 >= x1 {
                    continue;
                }
                if s0 < s1 {
                    for x in x0..s0.min(x1) {
                        let c = node.cover(x, y);
                        if c > 0.0 && c < 1.0 {
                            f(x, y);
                        }
                    }
                    for x in s1.max(x0)..x1 {
                        let c = node.cover(x, y);
                        if c > 0.0 && c < 1.0 {
                            f(x, y);
                        }
                    }
                } else {
                    for x in x0..x1 {
                        let c = node.cover(x, y);
                        if c > 0.0 && c < 1.0 {
                            f(x, y);
                        }
                    }
                }
            }
        }
        _ => {
            for y in tile.y..tile.bottom() {
                for x in beside_full(tile, node, y) {
                    let c = node.cover(x, y);
                    if c > 0.0 && c < 1.0 {
                        f(x, y);
                    }
                }
            }
        }
    }
}

/// The pixels of row `y` in `tile` that `node` does not surely cover in full.
fn beside_full(tile: IntRect, node: &ClipNode<'_>, y: i32) -> impl Iterator<Item = i32> {
    let (from, to) = node.full_span(y);
    let from = from.clamp(tile.x, tile.right());
    let to = to.clamp(from, tile.right());
    (tile.x..from).chain(to..tile.right())
}

/// Returns `(active_start, active_end, solid_start, solid_end)` on row `y`.
fn shape_spans(round: Round, edges: Option<&Edges>, y: i32) -> (i32, i32, i32, i32) {
    if let Some(edges) = edges {
        let Some(row) = edges.row(y) else {
            return (0, 0, 0, 0);
        };
        let (a0, a1) = row.active_span();
        let (s0, s1) = row.solid_span();
        (a0, a1, s0, s1)
    } else {
        let b = bounds(round.rect);
        let (s0, s1) = round.solid_span(y);
        (b.x, b.right(), s0, s1)
    }
}

/// True if `tile` contains at least one pixel where `0 < node.cover < 1`.
fn has_rim_pixel(tile: IntRect, node: &ClipNode<'_>) -> bool {
    let mut found = false;
    match (&node.coverage, node.bounds) {
        (Coverage::Full, None) | (Coverage::Empty, _) => false,
        (Coverage::Path(mask), None) => {
            for y in tile.y..tile.bottom() {
                let (a0, a1) = mask.active_span(y);
                let (x0, x1) = (a0.max(tile.x), a1.min(tile.right()));
                if x0 >= x1 {
                    continue;
                }
                let (s0, s1) = mask.full_span(y);
                if s0 < s1 {
                    let left_end = s0.min(x1);
                    if x0 < left_end
                        && mask
                            .row(x0, y, left_end - x0)
                            .iter()
                            .any(|&a| a != 0 && a != 255)
                    {
                        return true;
                    }
                    let right_start = s1.max(x0);
                    if right_start < x1
                        && mask
                            .row(right_start, y, x1 - right_start)
                            .iter()
                            .any(|&a| a != 0 && a != 255)
                    {
                        return true;
                    }
                } else if mask.row(x0, y, x1 - x0).iter().any(|&a| a != 0 && a != 255) {
                    return true;
                }
            }
            false
        }
        (Coverage::Shape(round, edges), None) => {
            for y in tile.y..tile.bottom() {
                let (a0, a1, s0, s1) = shape_spans(*round, edges.as_ref(), y);
                let (x0, x1) = (a0.max(tile.x), a1.min(tile.right()));
                if x0 >= x1 {
                    continue;
                }
                if s0 < s1 {
                    for x in x0..s0.min(x1) {
                        let c = node.cover(x, y);
                        if c > 0.0 && c < 1.0 {
                            return true;
                        }
                    }
                    for x in s1.max(x0)..x1 {
                        let c = node.cover(x, y);
                        if c > 0.0 && c < 1.0 {
                            return true;
                        }
                    }
                } else {
                    for x in x0..x1 {
                        let c = node.cover(x, y);
                        if c > 0.0 && c < 1.0 {
                            return true;
                        }
                    }
                }
            }
            false
        }
        _ => {
            for y in tile.y..tile.bottom() {
                for x in beside_full(tile, node, y) {
                    let c = node.cover(x, y);
                    if c > 0.0 && c < 1.0 {
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
            found
        }
    }
}

fn is_int_rect(r: Rect) -> bool {
    r.x.is_finite()
        && r.y.is_finite()
        && r.width.is_finite()
        && r.height.is_finite()
        && r.x.fract() == 0.0
        && r.y.fract() == 0.0
        && r.width.fract() == 0.0
        && r.height.fract() == 0.0
}

fn is_zero_rim(node: &ClipNode<'_>) -> bool {
    if let Some(b) = node.bounds
        && (!b.is_rect() || !is_int_rect(b.rect))
    {
        return false;
    }
    match &node.coverage {
        Coverage::Full => node.bounds.is_none(),
        Coverage::Empty => true,
        Coverage::Shape(round, _) => round.is_rect() && is_int_rect(round.rect),
        Coverage::Path(mask) => !mask.has_rim,
    }
}

/// The tiles of the clip that have partial pixels inside `rect`. Tiles are
/// laid out on the whole clip, not on `rect`: whether draws are grouped is
/// decided per tile, and grouping rounds differently, so a partial repaint
/// has to cut the same tiles as a full one.
fn collect_candidates(
    whole: IntRect,
    rect: IntRect,
    node: &ClipNode<'_>,
    out: &mut Vec<(IntRect, u8)>,
) {
    let mut add = |tile: IntRect| {
        let part = intersect(tile, rect);
        if !part.is_empty() && has_rim_pixel(part, node) {
            out.push((tile, 0));
        }
    };
    // Small integer-aligned rounded rects only have partial pixels in their corners.
    if node.bounds.is_none()
        && let Coverage::Shape(round, _) = &node.coverage
        && is_int_rect(round.rect)
        && round.rx.iter().chain(&round.ry).all(|&r| r <= 32.0)
    {
        let r = round.rect;
        let corners = [
            Rect::new(r.x, r.y, round.rx[0], round.ry[0]),
            Rect::new(r.right() - round.rx[1], r.y, round.rx[1], round.ry[1]),
            Rect::new(
                r.right() - round.rx[2],
                r.bottom() - round.ry[2],
                round.rx[2],
                round.ry[2],
            ),
            Rect::new(r.x, r.bottom() - round.ry[3], round.rx[3], round.ry[3]),
        ];
        for c in corners {
            add(intersect(bounds(c), whole));
        }
        return;
    }
    let first = |at: i32, origin: i32| origin + (at - origin).max(0) / TILE * TILE;
    let mut y = first(rect.y, whole.y);
    while y < rect.bottom() {
        let th = TILE.min(whole.bottom() - y);
        let mut x = first(rect.x, whole.x);
        while x < rect.right() {
            let tw = TILE.min(whole.right() - x);
            add(IntRect::new(x, y, tw, th));
            x += TILE;
        }
        y += TILE;
    }
}

fn glyph_bounds(op: &mara_scene::GlyphRun, fallback: IntRect) -> IntRect {
    if op.glyphs.is_empty() || !op.size.is_finite() || op.size <= 0.0 {
        return crate::storage::EMPTY;
    }
    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for g in op.glyphs.iter() {
        min_x = min_x.min(g.x);
        min_y = min_y.min(g.y);
        max_x = max_x.max(g.x);
        max_y = max_y.max(g.y);
    }
    if !(min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite()) {
        return fallback;
    }
    let pad = op.size * 2.0;
    let local = Rect::from_ltrb(min_x - pad, min_y - pad, max_x + pad, max_y + pad);
    bounds(op.transform.transform_rect(local))
}

fn draw_bounds(op: &Op, next: Option<&Op>, rect: IntRect) -> (IntRect, usize) {
    match op {
        Op::Rect(r) => {
            if let Some(Op::Border(b)) = next
                && crate::border::shares_box(r, b)
            {
                return (bounds(b.transform.transform_rect(b.shape.rect)), 2);
            }
            (bounds(r.transform.transform_rect(r.shape.rect)), 1)
        }
        Op::Image(img) => {
            if let Some(Op::Border(b)) = next
                && crate::border::shares_shape(img.dest, img.transform, b)
            {
                return (bounds(b.transform.transform_rect(b.shape.rect)), 2);
            }
            (bounds(img.transform.transform_rect(img.dest.rect)), 1)
        }
        Op::Border(b) => (bounds(b.transform.transform_rect(b.shape.rect)), 1),
        Op::Shadow(s) => {
            let shadow_rect = |sh: &mara_scene::ShadowOp| {
                let base = bounds(sh.transform.transform_rect(sh.shape.rect));
                if sh.inset {
                    return base;
                }
                let halo = crate::blur::halo(sh.blur);
                let spread = sh.spread.max(0.0).ceil() as i32;
                let shift = sh.offset.x.abs().max(sh.offset.y.abs()).ceil() as i32;
                outset(base, halo.saturating_add(spread).saturating_add(shift))
            };
            if let Some(Op::Shadow(inner)) = next
                && crate::shadow::shares_hard_ring(s, inner)
            {
                let a = shadow_rect(s);
                let b = shadow_rect(inner);
                return (crate::storage::union(a, b), 2);
            }
            (shadow_rect(s), 1)
        }
        Op::Path(p) => {
            let Some(local) = p.path.bounds() else {
                return (crate::storage::EMPTY, 1);
            };
            let local = match &p.paint {
                PathPaint::Fill(_) => local,
                PathPaint::Stroke(s) => {
                    local.outset(s.width.max(0.0) * s.miter_limit.max(1.5) * 0.5)
                }
            };
            (bounds(p.transform.transform_rect(local)), 1)
        }
        Op::Video(v) => (bounds(v.transform.transform_rect(v.dest.rect)), 1),
        #[cfg(feature = "3d")]
        Op::Space(s) => (bounds(s.transform.transform_rect(s.dest.rect)), 1),
        Op::Glyphs(g) => (glyph_bounds(g, rect), 1),
        Op::Shader(_) => (rect, 1),
        Op::PushLayer(_) | Op::PopLayer => (rect, 1),
    }
}

fn is_fully_transparent_rect(op: &Op) -> bool {
    matches!(op, Op::Rect(r) if matches!(r.brush, Brush::Solid(c) if c.a <= 0.0)
        && r.shape.radii == Corners::ZERO && r.transform == Affine::IDENTITY)
}

impl CpuRenderer {
    /// Where the draw at `ops[i]` can paint within `rect`, and how many ops it
    /// takes. `None` at the end of the layer's content.
    fn reach(&self, ops: &[Op], start: usize, i: usize, rect: IntRect) -> Option<(IntRect, usize)> {
        let op = ops.get(i)?;
        Some(match op {
            Op::PopLayer => return None,
            Op::PushLayer(child) => {
                let end = self.plans[start + i].end - start;
                let cb = bounds(child.bounds);
                let db = if cb.is_empty() || byte(child.opacity) == 0 {
                    crate::storage::EMPTY
                } else if child.projection.is_some() {
                    rect
                } else {
                    intersect(cb, rect)
                };
                (db, end - i + 1)
            }
            _ if is_fully_transparent_rect(op) => (crate::storage::EMPTY, 1),
            _ => draw_bounds(op, ops.get(i + 1), rect),
        })
    }

    /// Draws the ops that reach the tile `pass` is clipped to, in runs.
    fn replay(
        &mut self,
        ops: &[Op],
        start: usize,
        dst: &mut Surface<'_>,
        pass: Pass<'_>,
        frame: &mut Frame<'_>,
    ) {
        // In a transparent window an earlier draw may be what allows subpixel
        // text later on, so nothing can be left out.
        if !pass.opaque {
            self.draw_ops(ops, start, dst, pass, frame);
            return;
        }
        let tile = pass.clip.rect;
        let (mut from, mut i) = (0, 0);
        while let Some((db, step)) = self.reach(ops, start, i, tile) {
            if intersect(db, tile).is_empty() {
                if from < i {
                    self.draw_ops(&ops[from..i], start + from, dst, pass, frame);
                }
                from = i + step;
            }
            i += step;
        }
        if from < i {
            self.draw_ops(&ops[from..i], start + from, dst, pass, frame);
        }
    }

    /// If at least two effective draws overlap partial rim pixels of `node`,
    /// renders the interior directly as usual and replays only those rim tiles
    /// unclipped into a scratch surface, compositing each rim pixel once over
    /// the original destination.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_rim_group(
        &mut self,
        ops: &[Op],
        start: usize,
        dst: &mut Surface<'_>,
        pass: Pass<'_>,
        (whole, rect): (IntRect, IntRect),
        node: &ClipNode<'_>,
        frame: &mut Frame<'_>,
    ) -> bool {
        if ops.len() < 2 || is_zero_rim(node) {
            return false;
        }
        let tile_base = self.rim_tiles.len();
        collect_candidates(whole, rect, node, &mut self.rim_tiles);
        if self.rim_tiles.len() == tile_base {
            return false;
        }

        // Count effective draws intersecting each candidate rim tile (saturating at 2).
        let mut i = 0;
        let mut active_tiles = 0usize;
        let total = self.rim_tiles.len() - tile_base;
        while let Some((db, step)) = self.reach(ops, start, i, whole) {
            if !db.is_empty() {
                for tile in &mut self.rim_tiles[tile_base..] {
                    if tile.1 < 2 && !intersect(tile.0, db).is_empty() {
                        tile.1 += 1;
                        if tile.1 == 2 {
                            active_tiles += 1;
                        }
                    }
                }
                if active_tiles == total {
                    break;
                }
            }
            i += step;
        }
        if active_tiles == 0 {
            self.rim_tiles.truncate(tile_base);
            return false;
        }

        // Compact to only tiles hit by >= 2 draws.
        let mut write = tile_base;
        for read in tile_base..self.rim_tiles.len() {
            let entry = self.rim_tiles[read];
            if entry.1 >= 2 {
                self.rim_tiles[write] = entry;
                write += 1;
            }
        }
        self.rim_tiles.truncate(write);
        let tile_end = write;
        // Counted over whole tiles; painted only inside `rect`.
        for tile in &mut self.rim_tiles[tile_base..tile_end] {
            tile.0 = intersect(tile.0, rect);
        }

        // Save original dst pixels at partial rim coordinates before direct drawing.
        let saved_base = self.rim_saved.len();
        let mut max_area = 0usize;
        for idx in tile_base..tile_end {
            let tile = self.rim_tiles[idx].0;
            max_area = max_area.max(area(tile));
            let dst_rect = dst.rect;
            let dst_stride = dst.stride;
            let dst_pixels = &dst.pixels;
            for_each_rim_pixel(tile, node, |x, y| {
                let off = (y - dst_rect.y) as usize * dst_stride + (x - dst_rect.x) as usize;
                self.rim_saved.push(dst_pixels[off]);
            });
        }

        // 1. Direct pass into dst (keeps interior LCD text and single-op rim fast).
        let clip = ClipContext {
            rect,
            node: Some(node),
        };
        self.draw_ops(ops, start, dst, Pass { clip, ..pass }, frame);

        // 2. Replay each multi-hit rim tile unclipped and composite rim pixels once.
        // What mixes with the pixels below needs them there, also if they are see-through.
        let blends = self.plans[start - 1].descendants.blends;
        let mut scratch = self.pool.take(max_area);
        let mut saved_idx = saved_base;
        for idx in tile_base..tile_end {
            let tile = self.rim_tiles[idx].0;
            let tile_len = area(tile);
            scratch[..tile_len].fill(0);
            if pass.opaque || blends {
                let mut si = saved_idx;
                for_each_rim_pixel(tile, node, |x, y| {
                    let off = (y - tile.y) as usize * tile.width as usize + (x - tile.x) as usize;
                    scratch[off] = self.rim_saved[si];
                    si += 1;
                });
            }
            let mut scratch_surface = Surface::packed(tile, &mut scratch[..tile_len]);
            let replay = Pass {
                clip: ClipContext::new(tile),
                background: pass.background,
                opaque: pass.opaque,
            };
            self.replay(ops, start, &mut scratch_surface, replay, frame);
            let dst_rect = dst.rect;
            let dst_stride = dst.stride;
            let dst_pixels = &mut dst.pixels;
            let scratch_view = scratch_surface.view();
            for_each_rim_pixel(tile, node, |x, y| {
                let bg = self.rim_saved[saved_idx];
                saved_idx += 1;
                let s = scratch_view.get(x, y);
                let q = byte(clip.cover(x, y));
                let off = (y - dst_rect.y) as usize * dst_stride + (x - dst_rect.x) as usize;
                dst_pixels[off] = if blends {
                    cover_composite(s, bg, INSTEAD, q)
                } else {
                    composite(scale(s, q), bg, BlendMode::Normal)
                };
            });
        }
        self.pool.give(scratch);
        self.rim_saved.truncate(saved_base);
        self.rim_tiles.truncate(tile_base);
        true
    }
}
