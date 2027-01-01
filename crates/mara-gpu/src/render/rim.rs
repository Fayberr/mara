//! Bounded rim-tile grouping for non-offscreen clipped layers on the GPU.
//!
//! When two or more draws inside a clipped layer overlap partial rim pixels,
//! the layer is partitioned into disjoint rects: full interior strips draw
//! directly with the parent's clip only (preserving LCD text), single-op rim
//! tiles draw directly with the layer's clip, and multi-op rim tiles are
//! drawn unclipped and put under the clip once, as a whole. `rim_atlas.rs`
//! draws those tiles before the frame; one it leaves out is drawn here, into a
//! small pooled texture of its own, and composited via `Builtin::Composite`.
//! Both textures count against one budget of 1 MB. A layer over the tile or
//! memory cap is drawn directly.

use std::rc::Rc;

use mara_cpu::coverage::{shape_tile_kind, shares_box};
use mara_scene::{Brush, Clip, GlyphSource, Layer, Op, PathPaint, Shape};
use mara_types::{Affine, Corners, IntRect, Rect};

use super::draw::{byte, shares_hard_ring};
use super::encode::Surface;
use super::filter::halo as blur_halo;
use super::geom::{EMPTY, bounds, corners, intersect, outset, union, xywh};
use super::layers::{COVER_MODES, push_vec4};
use super::records::NONE;
use super::{Context, Renderer, path};
use crate::device::{Blend, Device, Draw, GpuError, Pipeline};
use crate::shader::Builtin;

const TILE: i32 = 64;
pub(super) const RIM_TILE_MAX: i32 = 128;
const RIM_MAX_TILES: usize = 64;
pub(super) const RIM_BUDGET: u64 = 1024 * 1024;

#[derive(Clone, Copy)]
pub(super) struct Cell {
    pub(super) rect: IntRect,
    /// `1` = full interior, `2` = rim.
    pub(super) kind: u8,
    pub(super) hits: u8,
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

pub(super) fn glyph_bounds(op: &mara_scene::GlyphRun, fallback: IntRect) -> IntRect {
    if op.glyphs.is_empty() || !op.size.is_finite() || op.size <= 0.0 {
        return EMPTY;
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
                && shares_box(r.shape, r.transform, b)
            {
                return (bounds(b.transform.transform_rect(b.shape.rect)), 2);
            }
            (bounds(r.transform.transform_rect(r.shape.rect)), 1)
        }
        Op::Image(img) => {
            if let Some(Op::Border(b)) = next
                && shares_box(img.dest, img.transform, b)
                && !b.brushes.iter().any(|br| matches!(br, Brush::Image(_)))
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
                let halo = blur_halo(sh.blur);
                let spread = sh.spread.max(0.0).ceil() as i32;
                let shift = sh.offset.x.abs().max(sh.offset.y.abs()).ceil() as i32;
                outset(base, halo.saturating_add(spread).saturating_add(shift))
            };
            if let Some(Op::Shadow(inner)) = next
                && shares_hard_ring(s, inner)
            {
                return (union(shadow_rect(s), shadow_rect(inner)), 2);
            }
            (shadow_rect(s), 1)
        }
        Op::Path(p) => {
            let Some(local) = p.path.bounds() else {
                return (EMPTY, 1);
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
        Op::Shader(_) | Op::PushLayer(_) | Op::PopLayer => (rect, 1),
        // `mara-scene/3d` can be unified on without `mara-gpu/3d`; `space` is skipped then.
        #[cfg(not(feature = "3d"))]
        #[allow(unreachable_patterns)]
        _ => (EMPTY, 1),
    }
}

fn is_transparent_rect(op: &Op) -> bool {
    matches!(op, Op::Rect(r) if matches!(r.brush, Brush::Solid(c) if c.a <= 0.0)
        && r.shape.radii == Corners::ZERO && r.transform == Affine::IDENTITY)
}

/// Disjoint 9-slice partition of a rounded or sharp rect with radii up to
/// `TILE`: corner cells, edge strips as thin as the pixels they cut, and the
/// full interior. `None` when no pixel is cut or the radii are larger.
fn shape_nine_slice(shape: Shape, rect: IntRect) -> Option<Vec<Cell>> {
    let c = shape.normalized_radii();
    let radii = [c.top_left, c.top_right, c.bottom_right, c.bottom_left];
    if radii.iter().any(|&r| r > TILE as f32 || !r.is_finite()) {
        return None;
    }
    let r = shape.rect;
    let cut = [r.x, r.y, r.right(), r.bottom()].map(|v| v.fract() != 0.0);
    let [cut_left, cut_top, cut_right, cut_bottom] = cut;
    if radii.iter().all(|&r| r <= 0.0) && !cut.contains(&true) {
        return None;
    }
    let b = bounds(r);
    let (x0, x3, y0, y3) = (b.x, b.right(), b.y, b.bottom());
    // How far the partly covered pixels of a side reach inwards.
    let near = |edge: f32, radius: f32, cut: bool, side: i32| {
        if radius > 0.0 {
            (edge + radius).ceil() as i32 - side
        } else {
            i32::from(cut)
        }
    };
    let far = |edge: f32, radius: f32, cut: bool, side: i32| {
        if radius > 0.0 {
            side - (edge - radius).floor() as i32
        } else {
            i32::from(cut)
        }
    };
    let x1 = (x0 + near(r.x, c.top_left.max(c.bottom_left), cut_left, x0)).min(x3);
    let x2 = (x3 - far(r.right(), c.top_right.max(c.bottom_right), cut_right, x3)).max(x1);
    let y1 = (y0 + near(r.y, c.top_left.max(c.top_right), cut_top, y0)).min(y3);
    let y2 = (y3
        - far(
            r.bottom(),
            c.bottom_left.max(c.bottom_right),
            cut_bottom,
            y3,
        ))
    .max(y1);

    let mut cells = Vec::with_capacity(9);
    // Long strips are cut so that each piece fits a tile.
    let mut push = |r: IntRect, rim: bool| {
        let clipped = intersect(r, rect);
        if clipped.is_empty() {
            return;
        }
        let kind = if rim { 2 } else { 1 };
        let step = if rim { RIM_TILE_MAX } else { i32::MAX };
        let mut y = clipped.y;
        while y < clipped.bottom() {
            let height = step.min(clipped.bottom() - y);
            let mut x = clipped.x;
            while x < clipped.right() {
                let width = step.min(clipped.right() - x);
                cells.push(Cell {
                    rect: IntRect::new(x, y, width, height),
                    kind,
                    hits: 0,
                });
                x += width;
            }
            y += height;
        }
    };
    let corner = |radius: f32, a: bool, b: bool| radius > 0.0 || a || b;

    push(
        IntRect::from_ltrb(x0, y0, x1, y1),
        corner(c.top_left, cut_left, cut_top),
    );
    push(IntRect::from_ltrb(x1, y0, x2, y1), cut_top);
    push(
        IntRect::from_ltrb(x2, y0, x3, y1),
        corner(c.top_right, cut_right, cut_top),
    );
    push(IntRect::from_ltrb(x0, y1, x1, y2), cut_left);
    push(IntRect::from_ltrb(x1, y1, x2, y2), false);
    push(IntRect::from_ltrb(x2, y1, x3, y2), cut_right);
    push(
        IntRect::from_ltrb(x0, y2, x1, y3),
        corner(c.bottom_left, cut_left, cut_bottom),
    );
    push(IntRect::from_ltrb(x1, y2, x2, y3), cut_bottom);
    push(
        IntRect::from_ltrb(x2, y2, x3, y3),
        corner(c.bottom_right, cut_right, cut_bottom),
    );
    Some(cells)
}

fn push_row_cells(
    cells: &mut Vec<Cell>,
    y: i32,
    th: i32,
    rect: IntRect,
    mut classify: impl FnMut(IntRect) -> u8,
) {
    let mut run_full: Option<IntRect> = None;
    let mut x = rect.x;
    while x < rect.right() {
        let tw = TILE.min(rect.right() - x);
        let tile = IntRect::new(x, y, tw, th);
        let kind = classify(tile);
        if kind == 1 {
            run_full = Some(run_full.map_or(tile, |r| union(r, tile)));
        } else {
            if let Some(full) = run_full.take() {
                cells.push(Cell {
                    rect: full,
                    kind: 1,
                    hits: 0,
                });
            }
            if kind == 2 {
                cells.push(Cell {
                    rect: tile,
                    kind: 2,
                    hits: 0,
                });
            }
        }
        x += tw;
    }
    if let Some(full) = run_full {
        cells.push(Cell {
            rect: full,
            kind: 1,
            hits: 0,
        });
    }
}

impl<D: Device> Renderer<D> {
    fn build_rim_cells(
        &mut self,
        layer: &Layer,
        rect: IntRect,
        edges: Option<Rect>,
    ) -> Result<Option<Vec<Cell>>, GpuError> {
        match (&layer.clip, edges) {
            // Fractional layer bounds with no clip: only the outer pixels are partial.
            (None, Some(edges)) => Ok(shape_nine_slice(Shape::rect(edges), rect)),
            (None, None) => Ok(None),
            (Some(Clip::Shape(shape)), None) => {
                if let Some(cells) = shape_nine_slice(*shape, rect) {
                    return Ok(Some(cells));
                }
                let round_rect = shape.rect;
                if shape.normalized_radii() == Corners::ZERO && is_int_rect(round_rect) {
                    return Ok(None);
                }
                let mut cells = Vec::new();
                let mut y = rect.y;
                while y < rect.bottom() {
                    let th = TILE.min(rect.bottom() - y);
                    push_row_cells(&mut cells, y, th, rect, |t| {
                        shape_tile_kind(*shape, None, t)
                    });
                    y += th;
                }
                Ok(cells.iter().any(|c| c.kind == 2).then_some(cells))
            }
            (Some(Clip::Shape(shape)), Some(edges)) => {
                if shape.rect == edges
                    && let Some(cells) = shape_nine_slice(*shape, rect)
                {
                    return Ok(Some(cells));
                }
                let mut cells = Vec::new();
                let mut y = rect.y;
                while y < rect.bottom() {
                    let th = TILE.min(rect.bottom() - y);
                    push_row_cells(&mut cells, y, th, rect, |t| {
                        shape_tile_kind(*shape, Some(edges), t)
                    });
                    y += th;
                }
                Ok(cells.iter().any(|c| c.kind == 2).then_some(cells))
            }
            (Some(Clip::Path(shape, rule)), edges) => {
                let key = path::path_key(shape, &PathPaint::Fill(*rule), Affine::IDENTITY, rect);
                if key.rect.is_empty() {
                    return Ok(None);
                }
                let Some(_) = self.cached(|atlases, device| atlases.coverage(device, &key))? else {
                    return Ok(None);
                };
                let Some(summary) = self.atlases.mask_tiles.get(&key).cloned() else {
                    return Ok(None);
                };
                if !summary.has_rim() && edges.is_none() {
                    return Ok(None);
                }
                let mut cells = Vec::new();
                let aligned_y = |y: i32| {
                    let rel = y - summary.rect.y;
                    summary.rect.y + rel.div_euclid(TILE) * TILE
                };
                let aligned_x = |x: i32| {
                    let rel = x - summary.rect.x;
                    summary.rect.x + rel.div_euclid(TILE) * TILE
                };
                let edge_round = edges.map(Shape::rect);
                let mut gy = aligned_y(rect.y);
                while gy < rect.bottom() {
                    let mut run_full: Option<IntRect> = None;
                    let mut gx = aligned_x(rect.x);
                    while gx < rect.right() {
                        let tile = intersect(IntRect::new(gx, gy, TILE, TILE), rect);
                        if !tile.is_empty() {
                            let mut kind = summary.kind_of(tile);
                            if kind == 1
                                && let Some(e) = edge_round
                                && shape_tile_kind(e, None, tile) != 1
                            {
                                kind = shape_tile_kind(e, None, tile);
                            }
                            if kind == 1 {
                                run_full = Some(run_full.map_or(tile, |r| union(r, tile)));
                            } else {
                                if let Some(full) = run_full.take() {
                                    cells.push(Cell {
                                        rect: full,
                                        kind: 1,
                                        hits: 0,
                                    });
                                }
                                if kind == 2 {
                                    cells.push(Cell {
                                        rect: tile,
                                        kind: 2,
                                        hits: 0,
                                    });
                                }
                            }
                        }
                        gx += TILE;
                    }
                    if let Some(full) = run_full {
                        cells.push(Cell {
                            rect: full,
                            kind: 1,
                            hits: 0,
                        });
                    }
                    gy += TILE;
                }
                Ok(cells.iter().any(|c| c.kind == 2).then_some(cells))
            }
        }
    }

    fn rim_cells_with_hits(
        &mut self,
        layer: &Layer,
        ops: &[Op],
        start: usize,
        rect: IntRect,
        edges: Option<Rect>,
    ) -> Result<Option<Vec<Cell>>, GpuError> {
        let Some(mut cells) = self.build_rim_cells(layer, rect, edges)? else {
            return Ok(None);
        };

        // Count effective draws intersecting each rim cell (saturating at 2).
        let rim_total = cells.iter().filter(|c| c.kind == 2).count();
        let mut active_rim = 0usize;
        let mut i = 0;
        while let Some(op) = ops.get(i) {
            let (db, step) = match op {
                Op::PopLayer => break,
                Op::PushLayer(child) => {
                    let end = self.plans[start + i].end - start;
                    let cb = bounds(child.bounds);
                    let db = if cb.is_empty() || byte(child.opacity) == 0 {
                        EMPTY
                    } else if child.projection.is_some() {
                        rect
                    } else {
                        intersect(cb, rect)
                    };
                    (db, end - i + 1)
                }
                _ if is_transparent_rect(op) => (EMPTY, 1),
                _ => draw_bounds(op, ops.get(i + 1), rect),
            };
            if !db.is_empty() {
                for cell in &mut cells {
                    if cell.kind == 2 && cell.hits < 2 && !intersect(cell.rect, db).is_empty() {
                        cell.hits += 1;
                        if cell.hits == 2 {
                            active_rim += 1;
                        }
                    }
                }
                if active_rim == rim_total {
                    break;
                }
            }
            i += step;
        }
        if active_rim == 0 || active_rim > RIM_MAX_TILES {
            return Ok(None);
        }
        Ok(Some(cells))
    }

    /// The cells of a layer of which `rect` is drawn, computed once per frame.
    ///
    /// They are laid out and counted over the whole layer, so that a part
    /// drawn again takes the same way, pixel for pixel, as the full picture.
    pub(super) fn rim_cells(
        &mut self,
        layer: &Layer,
        ops: &[Op],
        start: usize,
        rect: IntRect,
        edges: Option<Rect>,
    ) -> Result<Option<Rc<[Cell]>>, GpuError> {
        let whole = intersect(bounds(layer.bounds), union(self.viewport, rect));
        if let Some(cells) = self.rim_atlas.cells.get(&(start, whole)) {
            return Ok(cells.clone());
        }
        let cells: Option<Rc<[Cell]>> = self
            .rim_cells_with_hits(layer, ops, start, whole, edges)?
            .map(Rc::from);
        self.rim_atlas.cells.insert((start, whole), cells.clone());
        Ok(cells)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn try_rim_group(
        &mut self,
        layer: &Layer,
        ops: &[Op],
        start: usize,
        context: Context,
        rect: IntRect,
        edges: Option<Rect>,
        glyphs: &mut dyn GlyphSource,
    ) -> Result<bool, GpuError> {
        let Some(cells) = self.rim_cells(layer, ops, start, rect, edges)? else {
            return Ok(false);
        };
        // The cells that are being drawn, cut to `rect`.
        let drawn = || {
            cells.iter().filter_map(|&cell| {
                let cut = intersect(cell.rect, rect);
                (!cut.is_empty()).then_some(Cell { rect: cut, ..cell })
            })
        };

        let self_node = self.clip_record(context.node, layer.clip.as_ref(), rect, edges)?;
        let need_fallback = drawn()
            .any(|c| c.kind == 2 && c.hits >= 2 && self.rim_atlas.slot(start, c.rect).is_none());

        let fallback_tex = if need_fallback {
            let (mut max_w, mut max_h) = (0i32, 0i32);
            for cell in drawn() {
                if cell.kind == 2
                    && cell.hits >= 2
                    && self.rim_atlas.slot(start, cell.rect).is_none()
                {
                    max_w = max_w.max(cell.rect.width);
                    max_h = max_h.max(cell.rect.height);
                }
            }
            if max_w > RIM_TILE_MAX || max_h > RIM_TILE_MAX {
                return Ok(false);
            }
            let alloc_w = (max_w as u32).max(1).next_multiple_of(64);
            let alloc_h = (max_h as u32).max(1).next_multiple_of(64);
            let tile_bytes = u64::from(alloc_w) * u64::from(alloc_h) * 4;
            if self.rim_live_bytes + tile_bytes > RIM_BUDGET {
                return Ok(false);
            }
            let (tex, tw, th) = self
                .pool
                .take(&mut self.device, max_w as u32, max_h as u32)?;
            let leased = u64::from(tw) * u64::from(th) * 4;
            self.rim_live_bytes += leased;
            Some((tex, tw, th, leased))
        } else {
            None
        };

        let result = (|| -> Result<(), GpuError> {
            for cell in drawn() {
                if cell.kind == 1 {
                    let inner = Context {
                        surface: context.surface,
                        clip: cell.rect,
                        node: context.node,
                        opaque: context.opaque,
                    };
                    self.draw_ops(ops, start, inner, glyphs)?;
                } else if cell.hits == 1 {
                    let inner = Context {
                        surface: context.surface,
                        clip: cell.rect,
                        node: self_node,
                        opaque: context.opaque,
                    };
                    self.draw_ops(ops, start, inner, glyphs)?;
                } else if cell.hits >= 2 {
                    if let Some(slot) = self.rim_atlas.slot(start, cell.rect) {
                        self.emit_rim_tile(cell.rect, slot, self_node, context.surface)?;
                    } else if let Some((rim_tex, tex_w, tex_h, _)) = fallback_tex {
                        let rim_surface = Surface {
                            texture: rim_tex,
                            x: cell.rect.x,
                            y: cell.rect.y,
                            width: tex_w,
                            height: tex_h,
                        };
                        let blends = self.plans[start - 1].descendants.blends;
                        if context.opaque || blends {
                            self.enc.copy(
                                context.surface.texture,
                                rim_tex,
                                context.surface.scissor(cell.rect),
                                [0, 0],
                            );
                        } else {
                            self.enc.clear(rim_surface, [0.0; 4]);
                        }
                        let inner = Context {
                            surface: rim_surface,
                            clip: cell.rect,
                            node: NONE,
                            opaque: context.opaque,
                        };
                        self.draw_ops(ops, start, inner, glyphs)?;
                        self.composite_rim_tile(
                            cell.rect,
                            rim_tex,
                            self_node,
                            layer.bounds,
                            context.surface,
                            blends,
                        )?;
                    }
                }
            }
            Ok(())
        })();

        if let Some((rim_tex, _, _, leased)) = fallback_tex {
            self.rim_live_bytes = self.rim_live_bytes.saturating_sub(leased);
            self.pool.give(rim_tex);
        }
        result?;
        Ok(true)
    }

    fn composite_rim_tile(
        &mut self,
        tile: IntRect,
        rim_tex: crate::device::TexId,
        self_node: u32,
        layer_bounds: Rect,
        parent: Surface,
        blends: bool,
    ) -> Result<(), GpuError> {
        // Drawn on a copy of what is below, the tile takes its place as far as the clip lets
        // it. That needs another copy to mix with.
        let below = if blends {
            let copy = self.offscreen(tile)?;
            let from = parent.scissor(tile);
            self.enc.copy(parent.texture, copy.texture, from, [0, 0]);
            Some(copy.texture)
        } else {
            None
        };
        let mut params = Vec::with_capacity(16 * 16);
        push_vec4(&mut params, corners(tile));
        push_vec4(&mut params, xywh(tile));
        push_vec4(&mut params, [tile.x as f32, tile.y as f32, 0.0, 0.0]);
        for _ in 0..3 {
            push_vec4(&mut params, [0.0; 4]);
        }
        for _ in 0..4 {
            push_vec4(&mut params, [0.0; 4]);
        }
        push_vec4(
            &mut params,
            [
                layer_bounds.x,
                layer_bounds.y,
                layer_bounds.width,
                layer_bounds.height,
            ],
        );
        let ids = match blends {
            true => [COVER_MODES, NONE, self_node, NONE],
            false => [0, self_node, NONE, NONE],
        };
        for id in ids {
            params.extend_from_slice(&id.to_le_bytes());
        }
        push_vec4(&mut params, [1.0, 0.0, 0.0, 0.0]);
        push_vec4(&mut params, [0.0; 4]);
        push_vec4(&mut params, [0.0; 4]);
        // Only the tile, nothing of what was there.
        push_vec4(&mut params, [1.0, 0.0, 0.0, 0.0]);

        self.enc.target(parent);
        let params = self.enc.frame.block(&params);
        self.enc.draw(Draw {
            pipeline: Pipeline::Builtin(Builtin::Composite),
            blend: match blends {
                true => Blend::Replace,
                false => Blend::Over,
            },
            textures: [
                None,
                Some(self.atlases.mask.texture),
                None,
                Some(rim_tex),
                below,
            ],
            params: Some(params),
            app: None,
            instances: 0..1,
            scissor: parent.scissor(tile),
        });
        if let Some(below) = below {
            self.pool.give(below);
        }
        Ok(())
    }
}
