//! Backdrops: capture what is below a layer, filter it, and draw it back
//! through the shape, the glass lens or an application shader.

use mara_scene::{Backdrop, Glass};
use mara_types::{Affine, IntRect};

use super::Renderer;
use super::draw::Geometry;
use super::encode::Surface;
use super::filter::{COPY, Effect, filter_halo};
use super::geom::{bounds, intersect, outset};
use super::records::NONE;
use crate::device::{Blend, Device, GpuError};

fn glass_reach(glass: Option<Glass>) -> i32 {
    glass.map_or(0, |g| {
        ((g.refraction.abs() + g.dispersion.abs()).ceil() as i32).saturating_add(1)
    })
}

/// How far outside its shape a backdrop reads, as mara-cpu.
pub(super) fn reach(backdrop: &Backdrop) -> i32 {
    filter_halo(&backdrop.filters)
        .saturating_add(glass_reach(backdrop.glass))
        .saturating_add(1)
}

impl<D: Device> Renderer<D> {
    /// Draws `effect` into the cleared layer target `dst`, which covers
    /// `work` and will be composited onto `parent`.
    pub(super) fn backdrop(
        &mut self,
        effect: &Backdrop,
        dst: Surface,
        work: IntRect,
        parent: Surface,
    ) -> Result<(), GpuError> {
        let Some(mut geometry) = Geometry::new(effect.shape, Affine::IDENTITY) else {
            return Ok(());
        };
        let radii = effect.normalized_radii();
        (geometry.radii, geometry.radii_down) = radii;
        let visible = intersect(bounds(effect.shape.rect), work);
        if visible.is_empty() {
            return Ok(());
        }
        // A shader that does not compile leaves the backdrop without it.
        let shader = effect
            .shader
            .as_ref()
            .and_then(|s| self.compiled(s).map(|c| (s, c)));
        // Shaders may sample anywhere.
        let read = if shader.is_some() {
            self.viewport
        } else {
            intersect(self.viewport, outset(visible, reach(effect)))
        };
        if read.is_empty() {
            return Ok(());
        }
        let capture = self.offscreen(read)?;
        for i in 0..=self.ancestors.len() {
            let source = self.ancestors.get(i).copied().unwrap_or(parent);
            let mut copy = Effect::new(COPY, read, (source.texture, source.rect()));
            if i > 0 {
                copy.blend = Blend::Over;
            }
            self.effect(capture, copy);
        }
        let filtered = self.filters(&effect.filters, capture, read, true)?;
        match (shader, effect.glass) {
            (None, None) => self.stamp(dst, &geometry, NONE, filtered, read)?,
            (None, Some(glass)) => {
                let view = (filtered.texture, read);
                self.glass(dst, (effect.shape, radii), glass, view, visible, false)?;
            }
            (Some((source, compiled)), glass) => {
                let lensed = match glass {
                    Some(glass) => {
                        let lensed = self.offscreen(read)?;
                        let view = (filtered.texture, read);
                        self.glass(lensed, (effect.shape, radii), glass, view, read, true)?;
                        Some(lensed)
                    }
                    None => None,
                };
                let input = Some(lensed.unwrap_or(filtered));
                let shape = effect.shape.rect;
                let output = self.run_shader(compiled, source, visible, shape, input, read)?;
                self.stamp(dst, &geometry, NONE, output, visible)?;
                self.pool.give(output.texture);
                if let Some(lensed) = lensed {
                    self.pool.give(lensed.texture);
                }
            }
        }
        self.pool.give(filtered.texture);
        Ok(())
    }
}
