//! Moving pixels that only scrolled inside a canvas, instead of drawing them.

use mara_scene::Move;
use mara_types::IntRect;

use super::{Renderer, geom};
use crate::device::{Device, GpuError, TexId};

/// Rows moved at once. A copy inside one texture must not overlap, so the
/// pixels go through a scratch texture; bands keep that one small.
const BAND: i32 = 256;

impl<D: Device> Renderer<D> {
    /// Records the copy of `moved` inside `canvas`. False, recording nothing,
    /// if it does not fit the `viewport`.
    pub(super) fn shift(
        &mut self,
        canvas: TexId,
        moved: &Move,
        viewport: IntRect,
    ) -> Result<bool, GpuError> {
        let (area, source) = (moved.area, moved.source());
        let fits = |r: IntRect| geom::intersect(r, viewport) == r;
        if area.is_empty() || !fits(area) || !fits(source) {
            return Ok(false);
        }
        let band = area.height.min(BAND);
        let (scratch, _, _) = self
            .pool
            .take(&mut self.device, area.width as u32, band as u32)?;
        let width = area.width as u32;
        let mut done = 0;
        while done < area.height {
            let rows = band.min(area.height - done);
            // Rows that have not been read yet must not be overwritten.
            let top = if moved.dy > 0 {
                area.height - done - rows
            } else {
                done
            };
            self.enc.copy(
                canvas,
                scratch,
                [source.x as u32, (source.y + top) as u32, width, rows as u32],
                [0, 0],
            );
            self.enc.copy(
                scratch,
                canvas,
                [0, 0, width, rows as u32],
                [area.x as u32, (area.y + top) as u32],
            );
            done += rows;
        }
        self.pool.give(scratch);
        self.stats.moved_pixels = geom::area(area);
        Ok(true)
    }
}
