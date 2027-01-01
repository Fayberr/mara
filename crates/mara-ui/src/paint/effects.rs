//! Effects of the app, placed in the scene.

use super::brush::brush_for;
use crate::effect::Effect;
use mara_scene::effect::{EffectInput, ElementEffect};
use mara_scene::{Backdrop, Op, ShaderOp, Shape};
use mara_types::{Affine, Insets};
use std::sync::Arc;

/// How much longer a distance can get under a transform.
pub(super) fn growth(Affine([a, b, c, d, _, _]): Affine) -> f32 {
    a.hypot(b).max(c.hypot(d))
}

fn placed(effect: &Effect, input: EffectInput, shape: Shape, to: Affine, s: f32) -> ElementEffect {
    ElementEffect {
        code: effect.code().clone(),
        values: effect.values().clone(),
        scale: s,
        time: 0.0,
        pointer: None,
        reach: effect.distance() * s * growth(to),
        input,
        outset: Insets::ZERO,
        stand_in: effect.stands_in().map(|bg| brush_for(bg, shape.rect, s)),
    }
}

/// The effect of a background within `shape`, which is `outset` smaller than the box.
pub(super) fn background(effect: &Effect, shape: Shape, outset: Insets, s: f32) -> Op {
    let mut element = placed(effect, EffectInput::None, shape, Affine::IDENTITY, s);
    element.outset = outset;
    Op::Shader(ShaderOp::new(shape, Arc::new(element).into()))
}

/// The effect that changes everything drawn so far in the layer of an element.
pub(super) fn over(effect: &Effect, shape: Shape, to: Affine, s: f32) -> Op {
    let element = placed(effect, EffectInput::Layer, shape, to, s);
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
) {
    let backdrop = Arc::make_mut(backdrop);
    let element = placed(effect, EffectInput::Behind, shape, to, s);
    backdrop.shader = Some(Arc::new(element).into());
    // A box that is only moved keeps its own shape, whose corners can be oval.
    if !super::ops::is_translation(to) {
        backdrop.place = Some((shape, to));
    }
}
