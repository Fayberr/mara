//! Effects of the app, placed in the scene.

use super::Walker;
use super::brush::brush_for;
use crate::effect::{Effect, Live};
use crate::tree::NodeId;
use mara_scene::effect::{EffectInput, ElementEffect};
use mara_scene::{Backdrop, Op, ShaderOp, Shape};
use mara_types::{Affine, Insets};
use std::sync::Arc;

/// How much longer a distance can get under a transform.
pub(super) fn growth(Affine([a, b, c, d, _, _]): Affine) -> f32 {
    a.hypot(b).max(c.hypot(d))
}

fn placed(
    effect: &Effect,
    input: EffectInput,
    shape: Shape,
    to: Affine,
    s: f32,
    live: Live,
) -> ElementEffect {
    ElementEffect {
        code: effect.code().clone(),
        values: effect.values().clone(),
        images: effect.images().clone(),
        scale: s,
        time: if effect.is_timed() { live.time } else { 0.0 },
        pointer: live.pointer.filter(|_| effect.has_pointer()),
        reach: effect.distance() * s * growth(to),
        input,
        outset: Insets::ZERO,
        stand_in: effect.stands_in().map(|bg| brush_for(bg, shape.rect, s)),
    }
}

/// The effect of a background within `shape`, which is `outset` smaller than the box.
pub(super) fn background(effect: &Effect, shape: Shape, outset: Insets, s: f32, live: Live) -> Op {
    let mut element = placed(effect, EffectInput::None, shape, Affine::IDENTITY, s, live);
    element.outset = outset;
    Op::Shader(ShaderOp::new(shape, Arc::new(element).into()))
}

/// The effect that changes everything drawn so far in the layer of an element.
pub(super) fn over(effect: &Effect, shape: Shape, to: Affine, s: f32, live: Live) -> Op {
    let element = placed(effect, EffectInput::Layer, shape, to, s, live);
    let mut op = ShaderOp::new(shape, Arc::new(element).into());
    op.transform = to;
    Op::Shader(op)
}

/// Puts an effect on what is behind an element.
pub(super) fn behind(
    backdrop: &mut Arc<Backdrop>,
    effect: &Effect,
    shape: Shape,
    to: Affine,
    s: f32,
    live: Live,
) {
    let backdrop = Arc::make_mut(backdrop);
    let element = placed(effect, EffectInput::Behind, shape, to, s, live);
    backdrop.shader = Some(Arc::new(element).into());
    // A box that is only moved keeps its own shape, whose corners can be oval.
    if !super::ops::is_translation(to) {
        backdrop.place = Some((shape, to));
    }
}

impl Walker<'_> {
    /// What the effects of an element see now. Notes those on screen that have a clock.
    pub(super) fn live_effects(&mut self, id: NodeId, on_screen: bool) -> Live {
        let node = self.tree.nodes.get(id);
        let decor = node.and_then(|n| n.computed.paint.decor());
        let Some(effects) = decor.and_then(|d| d.effects.as_deref()) else {
            return Live::default();
        };
        let needs = effects.lives();
        if needs == (false, false) {
            return Live::default();
        }
        if needs.0 && on_screen {
            self.timed.push(id);
        }
        let now = self.tree.leaf.now.unwrap_or_else(std::time::Instant::now);
        self.tree.effects.of(id, needs, now)
    }

    /// Asks for the next frame for every clock this paint showed, and stops the others.
    pub(super) fn keep_effects_running(&mut self) {
        let leaf = &mut self.tree.leaf;
        let now = leaf.now.unwrap_or_else(std::time::Instant::now);
        let runs = !leaf.window_occluded && !leaf.reduced_motion;
        self.tree.effects.keep_time(&self.timed, now, runs);
        if runs {
            leaf.frames.extend(self.timed.iter().copied());
        }
    }
}
