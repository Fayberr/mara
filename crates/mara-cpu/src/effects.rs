//! Effects of elements: a function of the app for every pixel, or what stands in for it.

use crate::CpuRenderer;
use crate::draw::Shading;
use crate::layers::ClipContext;
use crate::pixel::{Pixel, byte, scale};
use crate::shape::{Geometry, Round};
use crate::storage::{EMPTY, Surface, View, area, bounds, intersect, point};
use mara_scene::effect::{EffectCpu, EffectInput, ElementEffect};
use mara_scene::{Backdrop, RectOp, ShaderOp, Shape};
use mara_types::{Affine, IntRect};

/// How far an effect reads that changes the layer it is in, 0 for any other shader.
pub(crate) fn layer_halo(op: &ShaderOp) -> i32 {
    match &op.effect.element {
        Some(e) if e.input == EffectInput::Layer && e.code.cpu().is_some() => e.halo(),
        _ => 0,
    }
}

/// The function of an effect. Says so once if there is nothing to paint instead either.
fn function(effect: &ElementEffect) -> Option<EffectCpu> {
    let cpu = effect.code.cpu();
    if cpu.is_none() && effect.stand_in.is_none() && effect.code.tell() {
        eprintln!(
            "mara: the effect {} needs the graphics card, which this window does not use. \
             Give it a function with `cpu` or a color with `stand_in`.",
            effect.code.origin()
        );
    }
    cpu
}

/// The effect of a backdrop that the processor can run.
pub(crate) fn behind(backdrop: &Backdrop) -> Option<(&ElementEffect, EffectCpu)> {
    let element = backdrop.shader.as_ref()?.element.as_deref()?;
    Some((element, function(element)?))
}

/// Draws an effect on what is behind an element into the cleared `dst`.
pub(crate) fn draw_behind(
    (effect, cpu): (&ElementEffect, EffectCpu),
    (round, transform): (Round, Affine),
    dst: &mut Surface<'_>,
    visible: IntRect,
    texel: &dyn Fn(i32, i32) -> Pixel,
) {
    let (Some(geom), Some(frame)) = (
        Geometry::from_round(round, transform),
        effect.frame(round.rect, transform, texel),
    ) else {
        return;
    };
    let visible = intersect(visible, geom.bounds);
    for y in visible.y..visible.bottom() {
        for (x, out) in (visible.x..).zip(dst.row_mut(visible.x, y, visible.width)) {
            let p = point(x, y);
            let cover = byte(geom.cover(p));
            if cover > 0 {
                *out = scale(frame.pixel(cpu, p).to_premul_bgra8(), cover);
            }
        }
    }
}

impl CpuRenderer {
    pub(crate) fn element_effect(
        &mut self,
        effect: &ElementEffect,
        op: &ShaderOp,
        dst: &mut Surface<'_>,
        clip: ClipContext<'_>,
    ) {
        let Some(cpu) = function(effect) else {
            return self.stand_in(effect, op.shape, op.transform, dst, clip);
        };
        if effect.input == EffectInput::Layer {
            return self.change_layer(effect, cpu, op, dst, clip.rect);
        }
        let (Some(geom), Some(frame)) = (
            Geometry::new(op.shape, op.transform),
            effect.frame(op.shape.rect, op.transform, &|_, _| 0),
        ) else {
            return;
        };
        let shading = Shading {
            geom,
            edges: None,
            covered: EMPTY,
            opaque: false,
        };
        let visible = intersect(geom.bounds, clip.rect);
        shading.draw(dst, visible, clip, |x, y, out| {
            for (x, out) in (x..).zip(out) {
                *out = frame.pixel(cpu, point(x, y)).to_premul_bgra8();
            }
        });
    }

    /// Replaces what has been drawn in a layer by what the effect makes of it.
    fn change_layer(
        &mut self,
        effect: &ElementEffect,
        cpu: EffectCpu,
        op: &ShaderOp,
        dst: &mut Surface<'_>,
        rect: IntRect,
    ) {
        let rect = intersect(rect, dst.rect);
        if rect.is_empty() {
            return;
        }
        let mut pixels = self.pool.take(area(rect));
        let source = dst.view();
        let texel = |x, y| source.get(x, y);
        if let Some(frame) = effect.frame(op.shape.rect, op.transform, &texel) {
            let rows = pixels.chunks_exact_mut(rect.width as usize);
            for (y, row) in (rect.y..rect.bottom()).zip(rows) {
                for (x, out) in (rect.x..).zip(row) {
                    *out = frame.pixel(cpu, point(x, y)).to_premul_bgra8();
                }
            }
            dst.copy(
                rect,
                View {
                    rect,
                    pixels: &pixels,
                    stride: rect.width as usize,
                },
            );
        }
        self.pool.give(pixels);
    }

    fn stand_in(
        &mut self,
        effect: &ElementEffect,
        shape: Shape,
        transform: Affine,
        dst: &mut Surface<'_>,
        clip: ClipContext<'_>,
    ) {
        if let Some(brush) = &effect.stand_in {
            let mut rect = RectOp::new(shape, brush.clone());
            rect.transform = transform;
            self.rect(&rect, dst, clip);
        }
    }

    /// Covers what is behind an element with what stands in for its effect.
    pub(crate) fn backdrop_stand_in(&mut self, backdrop: &Backdrop, dst: &mut Surface<'_>) {
        let element = backdrop.shader.as_ref().and_then(|s| s.element.as_deref());
        if let Some(effect) = element
            && effect.code.cpu().is_none()
        {
            let (shape, transform) = backdrop.placed();
            let clip = ClipContext::new(intersect(dst.rect, bounds(backdrop.shape.rect)));
            self.stand_in(effect, shape, transform, dst, clip);
        }
    }
}
