//! The glass lens field (mara-cpu's lens.rs) built on the CPU, cached as a
//! float texture, and the pass that samples the backdrop through it.

use std::collections::HashMap;

use mara_scene::{Glass, Shape};
use mara_types::{IntRect, Point};

use super::Renderer;
use super::encode::Surface;
use super::geom::{bounds, corners, intersect, xywh};
use crate::device::{Blend, Device, Draw, Format, GpuError, Pipeline, TexDesc, TexId};
use crate::shader::Builtin;

const BUDGET: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct FieldKey([u32; 8]);

#[derive(Debug)]
struct Field {
    texture: Option<TexId>,
    /// Field origin relative to the shape's origin.
    origin: Point,
    step: f32,
    width: f32,
    support: f32,
    size: (u32, u32),
    used: u64,
}

impl Field {
    fn bytes(&self) -> u64 {
        u64::from(self.size.0) * u64::from(self.size.1) * 4
    }
}

#[derive(Debug, Default)]
pub(super) struct Lenses {
    fields: HashMap<FieldKey, Field>,
    epoch: u64,
}

impl Lenses {
    pub(super) fn bytes(&self) -> u64 {
        self.fields
            .values()
            .filter(|f| f.texture.is_some())
            .map(Field::bytes)
            .sum()
    }

    pub(super) fn submitted(&mut self) {
        self.epoch += 1;
    }

    pub(super) fn end_frame<D: Device>(&mut self, device: &mut D) {
        while self.bytes() > BUDGET {
            let Some(key) = self
                .fields
                .iter()
                .filter(|(_, f)| f.used + 1 < self.epoch && f.texture.is_some())
                .min_by_key(|(_, f)| f.used)
                .map(|(k, _)| *k)
            else {
                break;
            };
            if let Some(Field {
                texture: Some(t), ..
            }) = self.fields.remove(&key)
            {
                device.destroy_texture(t);
            }
        }
    }

    pub(super) fn clear<D: Device>(&mut self, device: &mut D) {
        for (_, field) in self.fields.drain() {
            if let Some(t) = field.texture {
                device.destroy_texture(t);
            }
        }
    }
}

/// Bevels fit the shorter axis so that the lens keeps a flat center.
fn thickness(shape: Shape, requested: f32) -> f32 {
    requested
        .max(0.0)
        .min(shape.rect.width.min(shape.rect.height) * 0.46)
}

/// Signed depth inside the rounded rect, as mara-cpu's `Round::edge` for a
/// shape at the origin.
fn depth(size: (f32, f32), radii: [f32; 4], smooth: f32, p: Point) -> f32 {
    let (w, h) = size;
    let [tl, tr, br, bl] = radii;
    let (l, t, r, b) = (p.x, p.y, w - p.x, h - p.y);
    let corner = if l < tl && t < tl && tl > 0.0 {
        Some((tl, tl - l, tl - t))
    } else if r < tr && t < tr && tr > 0.0 {
        Some((tr, tr - r, tr - t))
    } else if r < br && b < br && br > 0.0 {
        Some((br, br - r, br - b))
    } else if l < bl && b < bl && bl > 0.0 {
        Some((bl, bl - l, bl - b))
    } else {
        None
    };
    let Some((radius, x, y)) = corner else {
        // The distance to the nearest side, positive inside.
        return t.min(r).min(b).min(l);
    };
    if smooth == 0.0 {
        return radius - (x * x + y * y).sqrt();
    }
    let (u, v) = (x / radius, y / radius);
    let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * smooth;
    let axis = |t: f32| 1.0 + (3.0 * k - 3.0) * t * t + (2.0 - 3.0 * k) * t * t * t;
    let tangent = |t: f32| t * ((6.0 * k - 6.0) + (6.0 - 9.0 * k) * t);
    let mut t = v / (u + v);
    for _ in 0..5 {
        let f = axis(1.0 - t) * u - axis(t) * v;
        let derivative = -tangent(1.0 - t) * u - tangent(t) * v;
        t = (t - f / derivative).clamp(0.0, 1.0);
    }
    let (dx, dy) = (-tangent(t) * radius, -tangent(1.0 - t) * radius);
    let length = (dx * dx + dy * dy).sqrt().max(f32::MIN_POSITIVE);
    let (nx, ny) = (dy / length, dx / length);
    -((x - axis(t) * radius) * nx + (y - axis(1.0 - t) * radius) * ny)
}

fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, vertical: bool) {
    let (outer, len, stride, step) = if vertical { (w, h, 1, w) } else { (h, w, w, 1) };
    let gain = 1.0 / (2 * r + 1) as f32;
    for line in 0..outer {
        let base = line * stride;
        let fetch = |i: usize| src[base + i.min(len - 1) * step];
        let mut sum = fetch(0) * r as f32 + (0..=r).map(fetch).sum::<f32>();
        for i in 0..len {
            dst[base + i * step] = sum * gain;
            sum += fetch(i + r + 1) - fetch(i.saturating_sub(r));
        }
    }
}

struct Layout {
    origin: Point,
    step: f32,
    radius: usize,
    support: f32,
    size: (u32, u32),
}

fn layout(shape: Shape, width: f32) -> Layout {
    let r = shape.rect;
    let step = (r.width.max(r.height) / 1024.0).max(2.0);
    let radius = (width * 0.23 / step).ceil().max(1.0) as usize;
    let support = step * (2 * radius + 3) as f32;
    let pad = support + step;
    Layout {
        origin: Point::new(-pad, -pad),
        step,
        radius,
        support,
        size: (
            ((r.width + 2.0 * pad) / step).ceil() as u32 + 1,
            ((r.height + 2.0 * pad) / step).ceil() as u32 + 1,
        ),
    }
}

/// The blurred signed distance samples of `shape`, row major.
fn samples(shape: Shape, layout: &Layout) -> Vec<f32> {
    let c = shape.normalized_radii();
    let radii = [c.top_left, c.top_right, c.bottom_right, c.bottom_left];
    let smooth = if shape.smoothing.is_nan() {
        0.0
    } else {
        shape.smoothing.clamp(0.0, 1.0)
    };
    let size = (shape.rect.width, shape.rect.height);
    let (w, h) = (layout.size.0 as usize, layout.size.1 as usize);
    let mut samples = vec![0.0; w * h];
    for (j, row) in samples.chunks_exact_mut(w).enumerate() {
        let y = layout.origin.y + j as f32 * layout.step;
        for (i, d) in row.iter_mut().enumerate() {
            let p = Point::new(layout.origin.x + i as f32 * layout.step, y);
            *d = depth(size, radii, smooth, p);
        }
    }
    let mut scratch = vec![0.0; w * h];
    for _ in 0..2 {
        box_pass(&samples, &mut scratch, w, h, layout.radius, false);
        box_pass(&scratch, &mut samples, w, h, layout.radius, true);
    }
    samples
}

impl<D: Device> Renderer<D> {
    fn field(&mut self, shape: Shape, width: f32) -> Result<FieldKey, GpuError> {
        let r = shape.rect;
        let c = shape.radii;
        let key = FieldKey(
            [
                r.width,
                r.height,
                c.top_left,
                c.top_right,
                c.bottom_right,
                c.bottom_left,
                shape.smoothing,
                width,
            ]
            .map(f32::to_bits),
        );
        let epoch = self.lenses.epoch;
        if let Some(field) = self.lenses.fields.get_mut(&key) {
            field.used = epoch;
            return Ok(key);
        }
        let layout = layout(shape, width);
        let max = self.device.max_texture_size();
        let texture = if width > 0.0 {
            if layout.size.0 > max || layout.size.1 > max {
                return Err(GpuError::new("glass shape larger than the device allows"));
            }
            let data: Vec<u8> = samples(shape, &layout)
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect();
            let texture = self.device.create_texture(TexDesc {
                width: layout.size.0,
                height: layout.size.1,
                format: Format::R32F,
                target: false,
            })?;
            self.device.upload(
                texture,
                [0, 0, layout.size.0, layout.size.1],
                &data,
                layout.size.0 as usize * 4,
            );
            Some(texture)
        } else {
            None
        };
        self.lenses.fields.insert(
            key,
            Field {
                texture,
                origin: layout.origin,
                step: layout.step,
                width,
                support: layout.support,
                size: layout.size,
                used: epoch,
            },
        );
        Ok(key)
    }

    /// Draws `shape`'s lens over `view` (a filtered backdrop and the rect it
    /// covers) into `target`, replacing its pixels. With `full_coverage`, the
    /// whole visible rect is lensed, for an application shader to sample.
    pub(super) fn glass(
        &mut self,
        target: Surface,
        shape: Shape,
        glass: Glass,
        view: (TexId, IntRect),
        visible: IntRect,
        full_coverage: bool,
    ) -> Result<(), GpuError> {
        let width = thickness(shape, glass.thickness);
        let key = self.field(shape, width)?;
        let Some(field) = self.lenses.fields.get(&key) else {
            return Ok(());
        };
        let r = shape.rect;
        let c = shape.normalized_radii();
        let radii = [c.top_left, c.top_right, c.bottom_right, c.bottom_left];
        let margin = radii.into_iter().fold(0.0, f32::max) + field.width + field.support;
        let core = [
            (r.x + margin).ceil(),
            (r.y + margin).ceil(),
            (r.right() - margin).floor(),
            (r.bottom() - margin).floor(),
        ];
        let smoothing = if shape.smoothing.is_nan() {
            0.0
        } else {
            shape.smoothing.clamp(0.0, 1.0)
        };
        let origin = Point::new(r.x + field.origin.x, r.y + field.origin.y);
        let vectors = [
            corners(visible),
            xywh(view.1),
            [r.x, r.y, r.width, r.height],
            radii,
            radii,
            [origin.x, origin.y, field.step, field.width],
            [
                field.size.0 as f32,
                field.size.1 as f32,
                if full_coverage { 1.0 } else { 0.0 },
                smoothing,
            ],
            [
                glass.refraction,
                glass.dispersion,
                glass.rim_light,
                glass.noise,
            ],
            core,
        ];
        let texture = field.texture;
        let params: Vec<u8> = vectors
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        self.enc.target(target);
        let params = self.enc.frame.block(&params);
        self.enc.draw(Draw {
            pipeline: Pipeline::Builtin(Builtin::Glass),
            blend: Blend::Replace,
            textures: [None, None, None, Some(view.0), texture],
            params: Some(params),
            app: None,
            instances: 0..1,
            scissor: target.scissor(if full_coverage {
                visible
            } else {
                intersect(visible, bounds(r))
            }),
        });
        Ok(())
    }
}
