//! Lightweight optional Lottie-style vector sticker player for Mara.
//!
//! Zero external dependencies beyond `mara-types` and `mara-scene`.
//! Supports the core sticker subset:
//! - Shape layers, solid layers, null layers, precomp layers, parent chains
//! - Anchor, position, scale, rotation, opacity transforms with cubic-bezier easing
//! - Path, rect (with roundness), ellipse, trim paths (De Casteljau subdivision)
//! - Solid fills/strokes, linear and radial gradient fills/strokes
//! - Add mask clips
//!
//! Intentionally out of scope: expressions, track mattes, repeaters, merge paths,
//! layer effects, image/text layers, subtract/intersect mask modes, and gzip `.tgs`.

mod anim;
mod json;
mod model;
mod render;
mod trim;

use mara_scene::Scene;
use mara_types::{Rect, Size};
pub use model::LottieError;
use std::time::Duration;

/// A parsed Lottie vector sticker animation.
#[derive(Clone, Debug)]
pub struct Lottie {
    comp: model::Composition,
}

impl Lottie {
    /// Parses a Lottie JSON document.
    pub fn parse(json_text: &str) -> Result<Self, LottieError> {
        let root = json::parse(json_text).map_err(|e| LottieError {
            message: format!("invalid JSON: {e}"),
        })?;
        let comp = model::parse_composition(&root)?;
        Ok(Self { comp })
    }

    /// Composition logical dimensions `(width, height)`.
    pub fn size(&self) -> Size {
        Size::new(self.comp.width, self.comp.height)
    }

    /// Frames per second.
    pub fn frame_rate(&self) -> f32 {
        self.comp.frame_rate
    }

    /// Start frame index.
    pub fn in_point(&self) -> f32 {
        self.comp.in_point
    }

    /// End frame index.
    pub fn out_point(&self) -> f32 {
        self.comp.out_point
    }

    /// Duration of one loop.
    pub fn duration(&self) -> Duration {
        let frames = (self.comp.out_point - self.comp.in_point).max(0.0);
        let secs = frames / self.comp.frame_rate.max(1.0);
        // A sticker loops; a day is already nonsense.
        Duration::from_secs_f32(secs.clamp(0.0, 86_400.0))
    }

    /// Emits `mara_scene::Op`s for the given frame fitted inside `target`.
    pub fn render_frame(&self, frame: f32, target: Rect, out: &mut Scene) {
        render::render_composition(&self.comp, frame, target, out);
    }

    /// Emits `mara_scene::Op`s for elapsed `time`, looping over `[in_point, out_point)`.
    pub fn render_at(&self, time: Duration, target: Rect, out: &mut Scene) {
        let span = (self.comp.out_point - self.comp.in_point).max(0.0);
        let frame = if span <= 0.0 {
            self.comp.in_point
        } else {
            let raw = time.as_secs_f32() * self.comp.frame_rate;
            self.comp.in_point + raw.rem_euclid(span)
        };
        self.render_frame(frame, target, out);
    }
}
