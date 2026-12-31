//! All rim tiles of a frame that need no pixels from below, drawn into one
//! pooled texture before the frame, in one pass per nesting level.
//!
//! [`Renderer::prepare_rim_atlas`] walks the scene as the drawing does and
//! lists every tile that several draws share. A tile keeps its device
//! coordinates: only the origin of its draws changes inside the atlas pass, so
//! it gets exactly the pixels it would get on its own. A tile holding a nested
//! clip reads that clip's tiles, so it goes one level up. The frame then draws
//! each tile as one quad under the layer's clip.
//!
//! A tile is left out, and drawn on its own as `rim.rs` does, when subpixel
//! text in it needs the pixels below, or when the atlas is full.

use std::collections::HashMap;
use std::rc::Rc;

use mara_scene::{Brush, GlyphFormat, GlyphRun, GlyphSource, Op, RectOp};
use mara_types::{Affine, IntRect, Point, Rect};

use super::draw::{FORMAT_BGRA, KIND_GLYPH, Raster, byte, glyph_key, image_opaque_rect, raster};
use super::encode::Surface;
use super::geom::{bounds, intersect};
use super::records::NONE;
use super::rim::{Cell, RIM_BUDGET, RIM_TILE_MAX, glyph_bounds};
use super::{Context, Renderer};
use crate::device::{Device, GpuError, Instance, TexId};

/// What the atlases of a frame may take. The rest of the rim budget stays free
/// for tiles drawn on their own, up to four nested.
const ATLAS_BUDGET: u64 = RIM_BUDGET - 4 * (RIM_TILE_MAX * RIM_TILE_MAX * 4) as u64;
const SIDES: [u32; 8] = [64, 128, 192, 256, 320, 384, 448, 512];

/// A tile of a layer: the index of the layer's first op and its device rect.
type Key = (usize, IntRect);

#[derive(Default)]
pub(super) struct RimAtlas {
    /// Cells of this frame's layers, shared by the planning and the drawing.
    pub(super) cells: HashMap<(usize, IntRect), Option<Rc<[Cell]>>>,
    jobs: Vec<Job>,
    planned: HashMap<Key, usize>,
    pages: Vec<Page>,
    slots: HashMap<Key, Slot>,
}

struct Job {
    start: usize,
    end: usize,
    tile: IntRect,
    /// How many levels of nested tiles this one reads.
    level: usize,
    opaque: bool,
}

#[derive(Clone, Copy)]
struct Page {
    texture: TexId,
    width: u32,
    height: u32,
}

/// Where a finished tile lies.
#[derive(Clone, Copy)]
pub(super) struct Slot {
    texture: TexId,
    x: i32,
    y: i32,
}

impl RimAtlas {
    pub(super) fn slot(&self, start: usize, tile: IntRect) -> Option<Slot> {
        self.slots.get(&(start, tile)).copied()
    }
}

/// Places the tiles of `order` in shelves of a `width` by `height` texture.
/// Returns how many fitted.
fn pack(
    jobs: &[Job],
    order: &[usize],
    (width, height): (u32, u32),
    mut place: impl FnMut(usize, u32, u32),
) -> usize {
    let (mut x, mut y, mut shelf, mut placed) = (0u32, 0u32, 0u32, 0);
    for &job in order {
        let (w, h) = (jobs[job].tile.width as u32, jobs[job].tile.height as u32);
        if x + w > width {
            x = 0;
            y += shelf;
            shelf = 0;
        }
        if w > width || y + h > height {
            break;
        }
        place(job, x, y);
        x += w;
        shelf = shelf.max(h);
        placed += 1;
    }
    placed
}

/// The smallest size of at most `limit` bytes that holds every tile, or else
/// the largest one.
fn page_size(jobs: &[Job], order: &[usize], limit: u64) -> Option<(u32, u32)> {
    let mut sizes: Vec<(u32, u32)> = SIDES
        .iter()
        .flat_map(|&w| SIDES.iter().map(move |&h| (w, h)))
        .filter(|&(w, h)| u64::from(w) * u64::from(h) * 4 <= limit)
        .collect();
    // Among equal areas the squarer one.
    sizes.sort_unstable_by_key(|&(w, h)| (w * h, w.abs_diff(h), h));
    sizes
        .iter()
        .copied()
        .find(|&size| pack(jobs, order, size, |_, _, _| {}) == order.len())
        .or_else(|| sizes.last().copied())
}

/// The parts of `op` that are certainly opaque: a filled rect without its
/// corners.
fn covers(op: &RectOp, out: &mut Vec<IntRect>) {
    let opaque = match &op.brush {
        Brush::Solid(color) => color.a >= 1.0,
        Brush::Linear(g) => g.stops.iter().all(|s| s.color.a >= 1.0),
        Brush::Radial(g) => g.stops.iter().all(|s| s.color.a >= 1.0) && g.fills(),
        Brush::Conic(g) => g.stops.iter().all(|s| s.color.a >= 1.0),
        Brush::Image(_) => false,
    };
    if !opaque || op.transform != Affine::IDENTITY {
        return;
    }
    let r = op.shape.rect;
    let c = op.shape.normalized_radii();
    let inner = |left: f32, top: f32, right: f32, bottom: f32| {
        IntRect::from_ltrb(
            (r.x + left).ceil() as i32,
            (r.y + top).ceil() as i32,
            (r.right() - right).floor() as i32,
            (r.bottom() - bottom).floor() as i32,
        )
    };
    let top = c.top_left.max(c.top_right);
    let bottom = c.bottom_left.max(c.bottom_right);
    let left = c.top_left.max(c.bottom_left);
    let right = c.top_right.max(c.bottom_right);
    out.push(inner(0.0, top, 0.0, bottom));
    out.push(inner(left, 0.0, right, 0.0));
}

impl<D: Device> Renderer<D> {
    /// Whether a glyph of `run` draws subpixel coverage into `tile` outside
    /// the opaque parts.
    fn exposed_subpixels(
        &mut self,
        run: &GlyphRun,
        tile: IntRect,
        opaque: &[IntRect],
        source: &mut dyn GlyphSource,
    ) -> Result<bool, GpuError> {
        let Raster { axis, scale } = raster(run);
        // Transformed text is drawn in gray coverage.
        if !axis || !scale.is_finite() || intersect(glyph_bounds(run, tile), tile).is_empty() {
            return Ok(false);
        }
        let size = mara_scene::FixedSize::from_px(run.size * scale);
        if size.0 == 0 {
            return Ok(false);
        }
        for g in run.glyphs.iter() {
            let p = run.transform.transform_point(Point::new(g.x, g.y));
            if !p.x.is_finite() || !p.y.is_finite() {
                continue;
            }
            let quarter = (p.x * 4.0).round() as i32;
            let key = glyph_key(run, g.id, axis, true, size, quarter);
            let id = self.source;
            let Some(slot) = self.glyph(source, id, &key)? else {
                continue;
            };
            if slot.format != GlyphFormat::Lcd {
                continue;
            }
            let x = quarter.div_euclid(4).saturating_add(slot.left);
            let y = (p.y.round() as i32).saturating_sub(slot.top);
            let hit = intersect(
                IntRect::new(x, y, slot.width as i32, slot.height as i32),
                tile,
            );
            if !hit.is_empty() && !opaque.iter().any(|&c| intersect(c, hit) == hit) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether `tile` of a layer drawn over opaque pixels must start with a
    /// copy of them: subpixel text blends with what is below each letter.
    fn needs_parent(
        &mut self,
        ops: &[Op],
        tile: IntRect,
        source: &mut dyn GlyphSource,
    ) -> Result<bool, GpuError> {
        if !self.device.dual_source() {
            return Ok(false);
        }
        let mut opaque = Vec::new();
        // Nested layers: whether each, or one around it, has its own target.
        let mut nested: Vec<bool> = Vec::new();
        for op in ops {
            match op {
                Op::PushLayer(layer) => {
                    let own = layer.requires_offscreen() || nested.last() == Some(&true);
                    nested.push(own);
                }
                Op::PopLayer => {
                    if nested.pop().is_none() {
                        break;
                    }
                }
                // Inside a nested clip a fill does not cover its whole rect.
                Op::Rect(r) if nested.is_empty() => covers(r, &mut opaque),
                Op::Image(image) if nested.is_empty() => {
                    let cover = image_opaque_rect(image);
                    if !cover.is_empty() {
                        opaque.push(cover);
                    }
                }
                Op::Glyphs(run) if nested.last() != Some(&true) => {
                    if self.exposed_subpixels(run, tile, &opaque, source)? {
                        return Ok(true);
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }

    /// Lists the tiles `ops` will read under `clip`, as `draw_ops` walks them.
    /// Returns one more than the highest level among them, or zero.
    fn plan_tiles(
        &mut self,
        ops: &[Op],
        base: usize,
        clip: IntRect,
        opaque: bool,
        source: &mut dyn GlyphSource,
    ) -> Result<usize, GpuError> {
        let mut levels = 0;
        let mut i = 0;
        while let Some(op) = ops.get(i) {
            match op {
                Op::PushLayer(layer) => {
                    let end = self.plans[base + i].end - base;
                    let start = base + i + 1;
                    let inner = &ops[i + 1..end];
                    let layer_bounds = bounds(layer.bounds);
                    if layer_bounds.is_empty() || byte(layer.opacity) == 0 {
                        // Draws nothing.
                    } else if layer.requires_offscreen() {
                        if let Some(area) = self.offscreen_area(layer, start, clip) {
                            let below = self.plan_tiles(inner, start, area.work, false, source)?;
                            levels = levels.max(below);
                        }
                    } else {
                        let rect = intersect(layer_bounds, clip);
                        if !rect.is_empty() {
                            let edges =
                                (Rect::from(layer_bounds) != layer.bounds).then_some(layer.bounds);
                            // What mixes with the pixels below cannot be drawn ahead.
                            let blends = self.plans[start - 1].descendants.blends;
                            let cells = if self.groupable(layer, inner, start) && !blends {
                                self.rim_cells(layer, inner, start, rect, edges)?
                            } else {
                                None
                            };
                            let nested = inner.iter().any(|op| matches!(op, Op::PushLayer(_)));
                            let Some(cells) = cells else {
                                if nested {
                                    let below =
                                        self.plan_tiles(inner, start, rect, opaque, source)?;
                                    levels = levels.max(below);
                                }
                                i = end + 1;
                                continue;
                            };
                            for &cell in cells.iter() {
                                let cut = intersect(cell.rect, rect);
                                // A rim cell nothing draws into is left out.
                                if cut.is_empty() || (cell.kind == 2 && cell.hits == 0) {
                                    continue;
                                }
                                let below = if nested {
                                    self.plan_tiles(inner, start, cut, opaque, source)?
                                } else {
                                    0
                                };
                                levels = levels.max(below);
                                // Decided by the whole cell, as the hits are.
                                if cell.kind != 2
                                    || cell.hits < 2
                                    || cut.width > RIM_TILE_MAX
                                    || cut.height > RIM_TILE_MAX
                                    || (opaque && self.needs_parent(inner, cell.rect, source)?)
                                {
                                    continue;
                                }
                                let jobs = &mut self.rim_atlas.jobs;
                                let index =
                                    *self.rim_atlas.planned.entry((start, cut)).or_insert_with(
                                        || {
                                            jobs.push(Job {
                                                start,
                                                end: start + inner.len(),
                                                tile: cut,
                                                level: below,
                                                opaque,
                                            });
                                            jobs.len() - 1
                                        },
                                    );
                                levels = levels.max(jobs[index].level + 1);
                            }
                        }
                    }
                    i = end;
                }
                Op::PopLayer => break,
                _ => {}
            }
            i += 1;
        }
        Ok(levels)
    }

    /// Draws every tile the regions `works` will read.
    pub(super) fn prepare_rim_atlas(
        &mut self,
        ops: &[Op],
        works: &[(IntRect, IntRect)],
        opaque: bool,
        source: &mut dyn GlyphSource,
    ) -> Result<(), GpuError> {
        self.release_rim_atlas();
        if !ops.iter().any(|op| matches!(op, Op::PushLayer(_))) {
            return Ok(());
        }
        let mut levels = 0;
        for &(_, work) in works {
            levels = levels.max(self.plan_tiles(ops, 0, work, opaque, source)?);
        }
        let jobs = std::mem::take(&mut self.rim_atlas.jobs);
        let mut result = Ok(());
        for level in 0..levels {
            result = self.draw_level(ops, &jobs, level, source);
            if result.is_err() {
                break;
            }
        }
        self.rim_atlas.jobs = jobs;
        result
    }

    /// Draws the tiles of one level into a texture of their own, in one pass.
    fn draw_level(
        &mut self,
        ops: &[Op],
        jobs: &[Job],
        level: usize,
        source: &mut dyn GlyphSource,
    ) -> Result<(), GpuError> {
        let mut order: Vec<usize> = (0..jobs.len())
            .filter(|&i| jobs[i].level == level)
            .collect();
        if order.is_empty() {
            return Ok(());
        }
        // Equal heights share shelves.
        order.sort_by_key(|&i| {
            let tile = jobs[i].tile;
            (-tile.height, -tile.width)
        });
        let taken: u64 = self
            .rim_atlas
            .pages
            .iter()
            .map(|p| u64::from(p.width) * u64::from(p.height) * 4)
            .sum();
        let limit = ATLAS_BUDGET
            .saturating_sub(taken)
            .min(RIM_BUDGET.saturating_sub(self.rim_live_bytes));
        let Some(size) = page_size(jobs, &order, limit) else {
            return Ok(());
        };
        let (texture, width, height) =
            self.pool
                .take_within(&mut self.device, size.0, size.1, limit)?;
        self.rim_live_bytes += u64::from(width) * u64::from(height) * 4;
        self.rim_atlas.pages.push(Page {
            texture,
            width,
            height,
        });
        let mut placed = Vec::with_capacity(order.len());
        pack(jobs, &order, (width, height), |job, x, y| {
            placed.push((job, x as i32, y as i32));
        });
        let page = Surface {
            texture,
            x: 0,
            y: 0,
            width,
            height,
        };
        self.enc.clear(page, [0.0; 4]);
        for &(job, x, y) in &placed {
            let job = &jobs[job];
            // The tile's own device coordinates, moved to its place.
            let surface = Surface {
                x: job.tile.x - x,
                y: job.tile.y - y,
                ..page
            };
            self.enc.target(surface);
            let context = Context {
                surface,
                clip: job.tile,
                node: NONE,
                opaque: job.opaque,
            };
            self.draw_ops(&ops[job.start..job.end], job.start, context, source)?;
        }
        // Only now: tiles of this level never read each other.
        for (job, x, y) in placed {
            let job = &jobs[job];
            self.rim_atlas
                .slots
                .insert((job.start, job.tile), Slot { texture, x, y });
        }
        Ok(())
    }

    /// Hands the pages back and forgets the frame's plan.
    pub(super) fn release_rim_atlas(&mut self) {
        for page in self.rim_atlas.pages.drain(..) {
            let bytes = u64::from(page.width) * u64::from(page.height) * 4;
            self.rim_live_bytes = self.rim_live_bytes.saturating_sub(bytes);
            self.pool.give(page.texture);
        }
        self.rim_atlas.cells.clear();
        self.rim_atlas.jobs.clear();
        self.rim_atlas.planned.clear();
        self.rim_atlas.slots.clear();
    }

    /// Draws a finished tile under the clip `node`. Read as a color glyph, its
    /// premultiplied texels are only scaled by the clip, as a layer composite
    /// does, and tiles batch.
    pub(super) fn emit_rim_tile(
        &mut self,
        tile: IntRect,
        slot: Slot,
        node: u32,
        parent: Surface,
    ) -> Result<(), GpuError> {
        let instance = Instance {
            p: [(slot.x - tile.x) as f32, (slot.y - tile.y) as f32, 0.0, 0.0],
            ids: [KIND_GLYPH | FORMAT_BGRA, NONE, node, 0],
            ..Instance::default()
        };
        let blend = self.over();
        self.emit(parent, instance, tile, None, Some(slot.texture), blend)
    }
}
