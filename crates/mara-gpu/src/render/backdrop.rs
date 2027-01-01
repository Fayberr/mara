//! Backdrops: capture what is below a layer, filter it, and draw it back
//! through the shape, the glass lens or an application shader.

use mara_scene::{Backdrop, Glass, Shape};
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
        .saturating_add(effect_reach(backdrop).unwrap_or(0))
        .saturating_add(1)
}

/// How far the effect of an element reads. `None` without one, and for any other shader.
fn effect_reach(backdrop: &Backdrop) -> Option<i32> {
    #[cfg(feature = "effects")]
    return backdrop.effect_halo();
    #[cfg(not(feature = "effects"))]
    {
        let _ = backdrop;
        None
    }
}

/// Whether it has a shader that does not say how far it reads.
pub(super) fn reads_anywhere(backdrop: &Backdrop) -> bool {
    backdrop.shader.is_some() && effect_reach(backdrop).is_none()
}

impl<D: Device> Renderer<D> {
    /// The box a shader belongs to, and what moves it to where it is.
    fn place(effect: &Backdrop) -> (Shape, Affine) {
        #[cfg(feature = "effects")]
        return effect.placed();
        #[cfg(not(feature = "effects"))]
        (effect.shape, Affine::IDENTITY)
    }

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
        #[cfg(feature = "effects")]
        let missing = effect.shader.is_some() && shader.is_none();
        // Shaders of a scene may sample anywhere.
        let read = if shader.is_some() && reads_anywhere(effect) {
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
                let place = Self::place(effect);
                if let Some(turned) = Geometry::new(place.0, place.1)
                    && !place.1.eq(&Affine::IDENTITY)
                {
                    geometry = turned;
                }
                let place = (place.0.rect, place.1);
                let output = self.run_shader(compiled, source, visible, place, input, read)?;
                self.stamp(dst, &geometry, NONE, output, visible)?;
                self.pool.give(output.texture);
                if let Some(lensed) = lensed {
                    self.pool.give(lensed.texture);
                }
            }
        }
        self.pool.give(filtered.texture);
        #[cfg(feature = "effects")]
        if missing {
            self.backdrop_stand_in(effect, dst, visible)?;
        }
        Ok(())
    }
}
