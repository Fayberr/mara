//! Collects draws into passes. Instances of the prim pipeline are batched out
//! of painter's order as long as nothing they overlap is moved past.

use mara_types::IntRect;

use super::geom::{EMPTY, overlaps, union};
use crate::device::{Blend, Block, Draw, Frame, Instance, Pass, Pipeline, TexId};
use crate::shader::Builtin;

/// Batches searched backwards for one that can take an instance.
const LOOKBACK: usize = 24;
/// Past this many rects, a batch's overlap test uses its bounding box only.
const RECTS: usize = 128;

/// A render target and the device coordinates of its top left pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Surface {
    pub(crate) texture: TexId,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl Surface {
    pub(crate) fn rect(&self) -> IntRect {
        IntRect::new(self.x, self.y, self.width as i32, self.height as i32)
    }

    /// `rect` in texture pixels, clipped to the target.
    pub(crate) fn scissor(&self, rect: IntRect) -> [u32; 4] {
        let r = super::geom::intersect(rect, self.rect());
        [
            (r.x - self.x).max(0) as u32,
            (r.y - self.y).max(0) as u32,
            r.width.max(0) as u32,
            r.height.max(0) as u32,
        ]
    }

    fn globals(&self) -> [u8; 16] {
        let mut out = [0; 16];
        for (i, v) in [
            self.width as f32,
            self.height as f32,
            self.x as f32,
            self.y as f32,
        ]
        .into_iter()
        .enumerate()
        {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        out
    }
}

#[derive(Debug)]
struct Batch {
    image: Option<TexId>,
    mask: TexId,
    color: TexId,
    blend: Blend,
    bbox: IntRect,
    rects: Vec<IntRect>,
    instances: Vec<Instance>,
}

impl Batch {
    fn touches(&self, rect: IntRect) -> bool {
        overlaps(self.bbox, rect)
            && (self.rects.len() >= RECTS || self.rects.iter().any(|&r| overlaps(r, rect)))
    }
}

#[derive(Debug)]
struct Open {
    surface: Surface,
    /// The origin the pass starts with, and later ones.
    first: Surface,
    moves: Vec<(u32, Block)>,
    clear: Option<[f32; 4]>,
    draws: Vec<Draw>,
}

#[derive(Debug)]
pub(crate) struct Encoder {
    pub(crate) frame: Frame,
    /// The prim pipeline batches use, with or without dual source blending.
    prim: Builtin,
    open: Option<Open>,
    /// Kept between frames for their allocations; `live` of them are in use.
    batches: Vec<Batch>,
    live: usize,
    /// Draw calls recorded since the last [`Self::reset`].
    pub(crate) draw_calls: u32,
}

/// The textures a prim instance reads besides the records.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs {
    pub(crate) image: Option<TexId>,
    pub(crate) mask: TexId,
    pub(crate) color: TexId,
}

impl Encoder {
    pub(crate) fn new(prim: Builtin) -> Self {
        Self {
            frame: Frame::default(),
            prim,
            open: None,
            batches: Vec::new(),
            live: 0,
            draw_calls: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.frame.clear();
        self.open = None;
        self.live = 0;
        self.draw_calls = 0;
    }

    /// Makes `surface` the current target, keeping its contents. A new origin
    /// on the same texture stays in the pass.
    pub(crate) fn target(&mut self, surface: Surface) {
        if self.open.as_ref().is_some_and(|o| o.surface == surface) {
            return;
        }
        if self
            .open
            .as_ref()
            .is_some_and(|o| o.surface.texture == surface.texture)
        {
            self.barrier(self.prim);
            if let Some(open) = &mut self.open {
                open.surface = surface;
                let globals = self.frame.block(&surface.globals());
                open.moves.push((open.draws.len() as u32, globals));
            }
            return;
        }
        self.end();
        self.open = Some(Open {
            surface,
            first: surface,
            moves: Vec::new(),
            clear: None,
            draws: Vec::new(),
        });
    }

    /// Starts a pass on `surface` that first clears all of it.
    pub(crate) fn clear(&mut self, surface: Surface, color: [f32; 4]) {
        self.end();
        self.open = Some(Open {
            surface,
            first: surface,
            moves: Vec::new(),
            clear: Some(color),
            draws: Vec::new(),
        });
    }

    /// Adds one prim instance covering `bounds` (device pixels, already
    /// clipped) to the current target.
    pub(crate) fn instance(
        &mut self,
        instance: Instance,
        bounds: IntRect,
        inputs: Inputs,
        blend: Blend,
    ) {
        if bounds.is_empty() {
            return;
        }
        let compatible = |b: &Batch| {
            b.mask == inputs.mask
                && b.color == inputs.color
                && b.blend == blend
                && (inputs.image.is_none() || b.image.is_none() || b.image == inputs.image)
        };
        let mut found = None;
        for i in (self.live.saturating_sub(LOOKBACK)..self.live).rev() {
            let batch = &self.batches[i];
            if compatible(batch) {
                found = Some(i);
                break;
            }
            if batch.touches(bounds) {
                break;
            }
        }
        let index = match found {
            Some(i) => i,
            None => {
                if self.live == self.batches.len() {
                    self.batches.push(Batch {
                        image: None,
                        mask: inputs.mask,
                        color: inputs.color,
                        blend,
                        bbox: EMPTY,
                        rects: Vec::new(),
                        instances: Vec::new(),
                    });
                }
                let batch = &mut self.batches[self.live];
                batch.image = None;
                batch.mask = inputs.mask;
                batch.color = inputs.color;
                batch.blend = blend;
                batch.bbox = EMPTY;
                batch.rects.clear();
                batch.instances.clear();
                self.live += 1;
                self.live - 1
            }
        };
        let batch = &mut self.batches[index];
        batch.image = batch.image.or(inputs.image);
        batch.bbox = union(batch.bbox, bounds);
        if batch.rects.len() < RECTS {
            batch.rects.push(bounds);
        }
        batch.instances.push(instance);
    }

    /// Turns the pending batches into draws.
    fn barrier(&mut self, pipeline: Builtin) {
        let Some(open) = &mut self.open else {
            self.live = 0;
            return;
        };
        let scissor = [0, 0, open.surface.width, open.surface.height];
        for batch in &self.batches[..self.live] {
            let start = self.frame.instances.len() as u32;
            self.frame.instances.extend_from_slice(&batch.instances);
            open.draws.push(Draw {
                pipeline: Pipeline::Builtin(pipeline),
                blend: batch.blend,
                textures: [None, Some(batch.mask), batch.image, Some(batch.color), None],
                params: None,
                app: None,
                instances: start..self.frame.instances.len() as u32,
                scissor,
            });
            self.draw_calls += 1;
        }
        self.live = 0;
    }

    /// Records a full quad draw after everything batched so far.
    pub(crate) fn draw(&mut self, draw: Draw) {
        self.barrier(self.prim);
        if let Some(open) = &mut self.open {
            open.draws.push(draw);
            self.draw_calls += 1;
        }
    }

    /// Ends the current pass.
    pub(crate) fn end(&mut self) {
        self.barrier(self.prim);
        if let Some(open) = self.open.take() {
            if open.draws.is_empty() && open.clear.is_none() {
                return;
            }
            let globals = self.frame.block(&open.first.globals());
            self.frame.passes.push(Pass::Render {
                target: open.surface.texture,
                globals,
                moves: open.moves,
                clear: open.clear,
                draws: open.draws,
            });
        }
    }

    pub(crate) fn copy(
        &mut self,
        src: TexId,
        dst: TexId,
        src_rect: [u32; 4],
        dst_origin: [u32; 2],
    ) {
        self.end();
        if src_rect[2] == 0 || src_rect[3] == 0 {
            return;
        }
        self.frame.passes.push(Pass::Copy {
            src,
            dst,
            src_rect,
            dst_origin,
        });
    }
}
