//! Application shaders: compiled once per source, drawn into a scratch target
//! and stamped with the shape's coverage.

use std::collections::HashMap;

use mara_scene::{ShaderEffect, ShaderOp};
use mara_types::{IntRect, Rect, SharedStr};

use super::draw::Geometry;
use super::encode::Surface;
use super::geom::{corners, intersect, xywh};
use super::{Context, Renderer};
use crate::device::{Blend, Device, Draw, GpuError, Pipeline, ShaderId};

/// Largest uniform block an application shader may use.
const MAX_UNIFORMS: usize = 64 * 1024;

/// Appended after the application's source so that its line numbers in error
/// messages stay the ones the application sees.
const PRELUDE: &str = include_str!("../wgsl/custom.wgsl");

/// Why an application shader could not be used.
///
/// ```ignore
/// for error in gpu.take_shader_errors() {
///     eprintln!("{}", error.message);
/// }
/// ```
#[derive(Clone, Debug)]
pub struct ShaderError {
    /// The WGSL that failed.
    pub source: SharedStr,
    /// Compiler output, with line numbers of `source`.
    pub message: String,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Compiled {
    id: ShaderId,
    uniform_size: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Effects {
    shaders: HashMap<SharedStr, Option<Compiled>>,
    errors: Vec<ShaderError>,
}

/// Parses and validates `source` with the prelude, returning the full module
/// text and the size of the application's uniform block.
fn check(source: &str) -> Result<(String, usize), String> {
    let full = format!("{source}\n{PRELUDE}");
    let module = naga::front::wgsl::parse_str(&full).map_err(|e| e.emit_to_string(&full))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|e| e.emit_to_string(&full))?;
    let mut layouter = naga::proc::Layouter::default();
    layouter
        .update(module.to_ctx())
        .map_err(|e| e.to_string())?;
    let mut bound = Vec::new();
    let mut uniform_size = 0;
    for (_, global) in module.global_variables.iter() {
        let Some(binding) = &global.binding else {
            continue;
        };
        let slot = (binding.group, binding.binding);
        if !matches!(slot, (0, 0 | 1 | 4 | 6)) || bound.contains(&slot) {
            return Err(format!(
                "shaders may only declare `@group(0) @binding(1) var<uniform>`, \
                 not group {} binding {}",
                slot.0, slot.1
            ));
        }
        bound.push(slot);
        if slot == (0, 1) {
            if global.space != naga::AddressSpace::Uniform {
                return Err("binding 1 must be `var<uniform>`".into());
            }
            uniform_size = layouter[global.ty].size as usize;
        }
    }
    if uniform_size > MAX_UNIFORMS {
        return Err("the uniform block is larger than 64 KiB".into());
    }
    Ok((full, uniform_size))
}

impl Effects {
    fn compile<D: Device>(&mut self, device: &mut D, source: &SharedStr) -> Option<Compiled> {
        if let Some(known) = self.shaders.get(source) {
            return *known;
        }
        let result = check(source).and_then(|(full, uniform_size)| {
            let id = device.create_shader(&full)?;
            Ok(Compiled { id, uniform_size })
        });
        let compiled = match result {
            Ok(compiled) => Some(compiled),
            Err(message) => {
                self.errors.push(ShaderError {
                    source: source.clone(),
                    message,
                });
                None
            }
        };
        self.shaders.insert(source.clone(), compiled);
        compiled
    }

    pub(crate) fn take_errors(&mut self) -> Vec<ShaderError> {
        std::mem::take(&mut self.errors)
    }
}

impl<D: Device> Renderer<D> {
    /// The compiled form of `effect`; `None` after a reported error.
    pub(super) fn compiled(&mut self, effect: &ShaderEffect) -> Option<Compiled> {
        self.effects.compile(&mut self.device, &effect.wgsl)
    }

    /// Runs `effect` over `area` into a pooled target. `bounds` are the shape's
    /// in device pixels, `backdrop` a texture and the rect it holds.
    pub(super) fn run_shader(
        &mut self,
        compiled: Compiled,
        effect: &ShaderEffect,
        area: IntRect,
        bounds: Rect,
        backdrop: Option<Surface>,
        backdrop_rect: IntRect,
    ) -> Result<Surface, GpuError> {
        let target = self.offscreen(area)?;
        let mut params = Vec::with_capacity(64);
        let time = [self.time, f32::from(u8::from(backdrop.is_some())), 0.0, 0.0];
        for vector in [
            corners(area),
            [bounds.x, bounds.y, bounds.width, bounds.height],
            xywh(backdrop_rect),
            time,
        ] {
            params.extend(vector.iter().flat_map(|v| v.to_le_bytes()));
        }
        let mut uniforms = effect.uniforms.to_vec();
        let length = uniforms
            .len()
            .max(compiled.uniform_size)
            .min(MAX_UNIFORMS)
            .next_multiple_of(16)
            .max(16);
        uniforms.resize(length, 0);
        self.enc.clear(target, [0.0; 4]);
        let params = self.enc.frame.block(&params);
        let uniforms = self.enc.frame.block(&uniforms);
        self.enc.draw(Draw {
            pipeline: Pipeline::Custom(compiled.id),
            blend: Blend::Replace,
            textures: [None, None, None, backdrop.map(|b| b.texture), None],
            params: Some(params),
            app: Some(uniforms),
            instances: 0..1,
            scissor: target.scissor(area),
        });
        Ok(target)
    }

    /// Draws `source` (holding the device rect `area`) over `dst` with the
    /// coverage of `geometry` and the clips of `node`.
    pub(super) fn stamp(
        &mut self,
        dst: Surface,
        geometry: &Geometry,
        node: u32,
        source: Surface,
        area: IntRect,
    ) -> Result<(), GpuError> {
        let mut instance = geometry.instance(super::draw::KIND_IMAGE, node);
        instance.ids[0] |= super::draw::NEAREST;
        instance.q = [1.0, 0.0, 0.0, 1.0];
        instance.color = [-(source.x as f32), -(source.y as f32), 0.0, 255.0];
        instance.p = [0.0, 0.0, area.width as f32, area.height as f32];
        instance.ids[3] = source.width | (source.height << 16);
        let visible = intersect(area, geometry.bounds);
        let blend = self.over();
        self.emit(dst, instance, visible, Some(source.texture), None, blend)
    }

    pub(super) fn shader(&mut self, op: &ShaderOp, context: Context) -> Result<(), GpuError> {
        let Some(geometry) = Geometry::new(op.shape, op.transform) else {
            return Ok(());
        };
        let visible = intersect(context.clip, geometry.bounds);
        if visible.is_empty() {
            return Ok(());
        }
        let Some(compiled) = self.compiled(&op.effect) else {
            return Ok(());
        };
        let bounds = op.transform.transform_rect(op.shape.rect);
        let empty = super::geom::EMPTY;
        let scratch = self.run_shader(compiled, &op.effect, visible, bounds, None, empty)?;
        self.stamp(context.surface, &geometry, context.node, scratch, visible)?;
        self.pool.give(scratch.texture);
        Ok(())
    }
}
