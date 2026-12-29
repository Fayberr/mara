//! Filters on offscreen targets: mara-cpu's blur plan (box reductions with a
//! smoothly changing radius), color matrices and drop shadows.

use mara_scene::Filter;
use mara_types::{Color, IntRect, Point};

use super::Renderer;
use super::encode::Surface;
use super::geom::{corners, xywh};
use super::records::premul;
use crate::device::{Blend, Device, Draw, GpuError, Pipeline, TexId};
use crate::shader::Builtin;

/// Modes of `effects.wgsl`.
pub(super) const COPY: u32 = 0;
const DOWNSAMPLE: u32 = 1;
const BLUR: u32 = 2;
const RESTORE: u32 = 3;
const COLOR: u32 = 4;
const ALPHA: u32 = 5;
const DROP_SHADOW: u32 = 6;

/// Color matrices one pass can apply.
const MATRICES: usize = 10;

pub(super) fn sigma(sigma: f32) -> f32 {
    if sigma.is_nan() {
        0.0
    } else {
        sigma.clamp(0.0, 4096.0)
    }
}

/// How far a blur of `sigma` spreads, as mara-cpu.
pub(super) fn halo(sigma: f32) -> i32 {
    let sigma = self::sigma(sigma);
    if sigma == 0.0 {
        return 0;
    }
    let (near, far, _) = levels(sigma);
    let support = |step: i32| {
        let k = Kernel::new(reduced_sigma(sigma, step));
        3 * (k.radius + 1) * step + if step == 1 { 0 } else { step * 2 }
    };
    support(near).max(support(far))
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// The two reductions a sigma mixes between.
fn levels(sigma: f32) -> (i32, i32, f32) {
    if sigma <= 4.0 {
        (1, 1, 0.0)
    } else if sigma < 6.0 {
        (1, 2, smooth((sigma - 4.0) / 2.0))
    } else if sigma < 7.0 {
        (2, 2, 0.0)
    } else if sigma < 8.0 {
        (2, 4, smooth(sigma - 7.0))
    } else {
        (4, 4, 0.0)
    }
}

fn reduced_sigma(sigma: f32, step: i32) -> f32 {
    if step == 1 {
        return sigma;
    }
    let step2 = (step * step) as f32;
    (sigma * sigma - (step2 - 1.0) / 12.0 - step2 / 6.0)
        .max(0.0)
        .sqrt()
        / step as f32
}

/// Three identical fractional width boxes, matched by variance.
#[derive(Clone, Copy)]
struct Kernel {
    radius: i32,
    outer: f32,
    gain: f32,
}

impl Kernel {
    fn new(sigma: f32) -> Self {
        let variance = sigma * sigma / 3.0;
        let radius = ((1.0 + 12.0 * variance).sqrt() - 1.0) * 0.5;
        let n = radius.floor();
        let core = 2.0 * n + 1.0;
        let outer = ((variance * core - n * (n + 1.0) * core / 3.0)
            / (2.0 * ((n + 1.0).powi(2) - variance)))
            .clamp(0.0, 1.0);
        Self {
            radius: n as i32,
            outer,
            gain: (core + 2.0 * outer).recip(),
        }
    }
}

pub(super) fn filter_halo(filters: &[Filter]) -> i32 {
    filters.iter().fold(0_i32, |total, filter| {
        let reach = match *filter {
            Filter::Blur(s) => halo(s),
            Filter::DropShadow { offset, blur, .. } => halo(blur)
                .saturating_add(offset.x.abs().max(offset.y.abs()).ceil() as i32)
                .saturating_add(1),
            _ => 0,
        };
        total.saturating_add(reach)
    })
}

/// Rows applied to `(r, g, b, a)` bytes; the alpha column carries the bias.
fn matrix(filter: Filter) -> [[f32; 4]; 3] {
    fn diagonal(scale: f32, bias: f32) -> [[f32; 4]; 3] {
        [
            [scale, 0.0, 0.0, bias],
            [0.0, scale, 0.0, bias],
            [0.0, 0.0, scale, bias],
        ]
    }
    fn saturation(t: f32, weights: [f32; 3]) -> [[f32; 4]; 3] {
        std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                if j == 3 {
                    0.0
                } else {
                    (1.0 - t) * weights[j] + if i == j { t } else { 0.0 }
                }
            })
        })
    }
    match filter {
        Filter::Brightness(t) => diagonal(t.max(0.0), 0.0),
        Filter::Contrast(t) => diagonal(t.max(0.0), (1.0 - t.max(0.0)) * 0.5),
        Filter::Saturate(t) => saturation(t.max(0.0), [0.213, 0.715, 0.072]),
        Filter::Grayscale(t) => saturation(1.0 - t.clamp(0.0, 1.0), [0.2126, 0.7152, 0.0722]),
        Filter::Invert(t) => {
            let t = t.clamp(0.0, 1.0);
            diagonal(1.0 - 2.0 * t, t)
        }
        Filter::HueRotate(theta) => {
            let (s, c) = theta.sin_cos();
            [
                [
                    0.213 + c * 0.787 - s * 0.213,
                    0.715 - c * 0.715 - s * 0.715,
                    0.072 - c * 0.072 + s * 0.928,
                    0.0,
                ],
                [
                    0.213 - c * 0.213 + s * 0.143,
                    0.715 + c * 0.285 + s * 0.140,
                    0.072 - c * 0.072 - s * 0.283,
                    0.0,
                ],
                [
                    0.213 - c * 0.213 - s * 0.787,
                    0.715 - c * 0.715 + s * 0.715,
                    0.072 + c * 0.928 + s * 0.072,
                    0.0,
                ],
            ]
        }
        Filter::Blur(_) | Filter::DropShadow { .. } => diagonal(1.0, 0.0),
    }
}

/// One `effects.wgsl` pass: draw `rect` (target coordinates) reading `source`
/// and `second`, each a texture and the coordinates it covers.
pub(super) struct Effect {
    pub(super) rect: IntRect,
    pub(super) source: (TexId, IntRect),
    pub(super) second: Option<(TexId, IntRect)>,
    pub(super) mode: u32,
    pub(super) clamp: bool,
    pub(super) step: u32,
    pub(super) count: u32,
    pub(super) args: [f32; 4],
    pub(super) color: [f32; 4],
    pub(super) matrices: Vec<[f32; 4]>,
    pub(super) blend: Blend,
}

impl Effect {
    pub(super) fn new(mode: u32, rect: IntRect, source: (TexId, IntRect)) -> Self {
        Self {
            rect,
            source,
            second: None,
            mode,
            clamp: false,
            step: 1,
            count: 0,
            args: [0.0; 4],
            color: [0.0; 4],
            matrices: Vec::new(),
            blend: Blend::Replace,
        }
    }

    fn params(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(38 * 16);
        let mut push = |v: [f32; 4]| {
            for x in v {
                out.extend_from_slice(&x.to_le_bytes());
            }
        };
        push(corners(self.rect));
        push(xywh(self.source.1));
        push(self.second.map_or([0.0; 4], |s| xywh(s.1)));
        let ids = [self.mode, u32::from(self.clamp), self.step, self.count];
        push(ids.map(f32::from_bits));
        push(self.args);
        push(self.color);
        for i in 0..32 {
            push(self.matrices.get(i).copied().unwrap_or([0.0; 4]));
        }
        out
    }
}

impl<D: Device> Renderer<D> {
    pub(super) fn effect(&mut self, target: Surface, effect: Effect) {
        self.enc.target(target);
        let params = self.enc.frame.block(&effect.params());
        let scissor = target.scissor(effect.rect);
        self.enc.draw(Draw {
            pipeline: Pipeline::Builtin(Builtin::Effects),
            blend: effect.blend,
            textures: [
                None,
                None,
                None,
                Some(effect.source.0),
                effect.second.map(|s| s.0),
            ],
            params: Some(params),
            app: None,
            instances: 0..1,
            scissor,
        });
    }

    /// Applies a filter chain to `rect` of `surface` and returns the target
    /// holding the result. Consumes `surface` (it goes back to the pool).
    pub(super) fn filters(
        &mut self,
        chain: &[Filter],
        mut surface: Surface,
        rect: IntRect,
        clamp: bool,
    ) -> Result<Surface, GpuError> {
        let mut i = 0;
        while i < chain.len() {
            match chain[i] {
                Filter::Blur(s) => surface = self.blur(surface, rect, s, clamp)?,
                Filter::DropShadow {
                    offset,
                    blur,
                    color,
                } => surface = self.drop_shadow(surface, rect, offset, blur, color)?,
                _ => {
                    let mut rows = Vec::new();
                    while let Some(&filter) = chain.get(i)
                        && !matches!(filter, Filter::Blur(_) | Filter::DropShadow { .. })
                        && rows.len() < MATRICES * 3
                    {
                        rows.extend_from_slice(&matrix(filter));
                        i += 1;
                    }
                    let output = self.offscreen(rect)?;
                    let mut pass = Effect::new(COLOR, rect, (surface.texture, rect));
                    pass.count = (rows.len() / 3) as u32;
                    pass.matrices = rows;
                    self.effect(output, pass);
                    self.pool.give(surface.texture);
                    surface = output;
                    continue;
                }
            }
            i += 1;
        }
        Ok(surface)
    }

    /// Three horizontal and vertical box passes, as mara-cpu's `boxes`.
    fn boxes(
        &mut self,
        mut surface: Surface,
        rect: IntRect,
        sigma: f32,
        clamp: bool,
    ) -> Result<Surface, GpuError> {
        let k = Kernel::new(sigma);
        if k.radius == 0 && k.outer == 0.0 {
            return Ok(surface);
        }
        let mut other = self.offscreen(rect)?;
        for _ in 0..3 {
            for axis in [[1.0, 0.0], [0.0, 1.0]] {
                let mut pass = Effect::new(BLUR, rect, (surface.texture, rect));
                pass.clamp = clamp;
                pass.count = k.radius as u32;
                pass.args = [axis[0], axis[1], k.gain, k.outer * k.gain];
                self.effect(other, pass);
                std::mem::swap(&mut surface, &mut other);
            }
        }
        self.pool.give(other.texture);
        Ok(surface)
    }

    /// A box averaged reduction of `rect` on the global `step` grid, blurred.
    fn reduced(
        &mut self,
        source: Surface,
        rect: IntRect,
        step: i32,
        sigma: f32,
        clamp: bool,
    ) -> Result<(Surface, IntRect), GpuError> {
        let small = IntRect::from_ltrb(
            rect.x.div_euclid(step),
            rect.y.div_euclid(step),
            rect.right().saturating_add(step - 1).div_euclid(step),
            rect.bottom().saturating_add(step - 1).div_euclid(step),
        );
        let target = self.offscreen(small)?;
        let mut pass = Effect::new(DOWNSAMPLE, small, (source.texture, rect));
        pass.step = step as u32;
        pass.clamp = clamp;
        self.effect(target, pass);
        let target = self.boxes(target, small, reduced_sigma(sigma, step), clamp)?;
        Ok((target, small))
    }

    fn blur(
        &mut self,
        surface: Surface,
        rect: IntRect,
        requested: f32,
        clamp: bool,
    ) -> Result<Surface, GpuError> {
        let s = self::sigma(requested);
        if s == 0.0 || rect.is_empty() {
            return Ok(surface);
        }
        let (near, far, mix) = levels(s);
        let far_reduction = if far == near {
            None
        } else {
            Some(self.reduced(surface, rect, far, s, clamp)?)
        };
        let (near_surface, near_rect) = if near == 1 {
            (self.boxes(surface, rect, s, clamp)?, rect)
        } else {
            let reduced = self.reduced(surface, rect, near, s, clamp)?;
            self.pool.give(surface.texture);
            reduced
        };
        if near == 1 && far_reduction.is_none() {
            return Ok(near_surface);
        }
        let output = self.offscreen(rect)?;
        let mut pass = Effect::new(RESTORE, rect, (near_surface.texture, near_rect));
        pass.step = near as u32;
        pass.clamp = clamp;
        if let Some((far_surface, far_rect)) = far_reduction {
            pass.second = Some((far_surface.texture, far_rect));
            pass.args = [mix, far as f32, 0.0, 0.0];
        }
        self.effect(output, pass);
        self.pool.give(near_surface.texture);
        if let Some((far_surface, _)) = far_reduction {
            self.pool.give(far_surface.texture);
        }
        Ok(output)
    }

    fn drop_shadow(
        &mut self,
        content: Surface,
        rect: IntRect,
        offset: Point,
        blur: f32,
        color: Color,
    ) -> Result<Surface, GpuError> {
        let alpha = self.offscreen(rect)?;
        self.effect(alpha, Effect::new(ALPHA, rect, (content.texture, rect)));
        let alpha = self.blur(alpha, rect, blur, false)?;
        let output = self.offscreen(rect)?;
        let mut pass = Effect::new(DROP_SHADOW, rect, (content.texture, rect));
        pass.second = Some((alpha.texture, rect));
        let aligned = offset.x.fract() == 0.0 && offset.y.fract() == 0.0;
        pass.args = [offset.x, offset.y, if aligned { 1.0 } else { 0.0 }, 0.0];
        pass.color = premul(color);
        self.effect(output, pass);
        self.pool.give(alpha.texture);
        self.pool.give(content.texture);
        Ok(output)
    }
}
