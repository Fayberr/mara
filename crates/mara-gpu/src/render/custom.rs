//! Application shaders: compiled once per source, drawn into a scratch target
//! and stamped with the shape's coverage.

use std::collections::HashMap;

use mara_scene::{ShaderEffect, ShaderOp};
use mara_types::{Affine, IntRect, Rect, SharedStr};

use super::draw::Geometry;
use super::encode::Surface;
use super::geom::{corners, intersect, xywh};
use super::{Context, Renderer};
use crate::device::{Blend, Device, Draw, GpuError, Pipeline, ShaderId, TexId};
#[cfg(feature = "effects")]
use mara_scene::effect::EffectImage;

/// Largest uniform block an application shader may use.
const MAX_UNIFORMS: usize = 64 * 1024;

/// Appended after the application's source so that its line numbers in error
/// messages stay the ones the application sees.
pub(crate) const PRELUDE: &str = include_str!("../wgsl/custom.wgsl");

/// Why an application shader could not be used.
///
/// ```ignore
/// for error in gpu.take_shader_errors() {
///     eprintln!("{error}");
/// }
/// ```
#[derive(Clone, Debug)]
pub struct ShaderError {
    /// The WGSL that failed.
    pub source: SharedStr,
    /// Compiler output, with line numbers of `source`.
    pub message: String,
    /// Where the app made the effect, if it is one of an element.
    pub effect: Option<SharedStr>,
}

impl std::fmt::Display for ShaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = self.message.trim_end();
        match &self.effect {
            Some(made) => write!(f, "the effect {made} does not work: {message}"),
            None => write!(f, "a shader does not compile: {message}"),
        }
    }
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
/// text and the size of the application's uniform block. `own` is how many lines
/// the application wrote, if something of Mara's follows them.
fn check(source: &str, own: Option<u32>) -> Result<(String, usize), String> {
    let full = format!("{source}\n{PRELUDE}");
    let explain = |at: Option<naga::SourceLocation>, what: String, whole: String| {
        beyond(&full, own, at.map(|at| at.line_number), &what).unwrap_or(whole)
    };
    let module = naga::front::wgsl::parse_str(&full)
        .map_err(|e| explain(e.location(&full), e.to_string(), e.emit_to_string(&full)))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|e| {
        explain(
            e.location(&full),
            e.as_inner().to_string(),
            e.emit_to_string(&full),
        )
    })?;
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
        if !matches!(slot, (0, 0 | 1 | 4 | 5 | 6)) || bound.contains(&slot) {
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

/// Says what a mistake is about that shows only behind the lines of the application, where
/// Mara uses what it wrote.
fn beyond(full: &str, own: Option<u32>, line: Option<u32>, what: &str) -> Option<String> {
    let (own, line) = (own?, line?);
    if line <= own {
        return None;
    }
    let text = full
        .lines()
        .nth(line as usize - 1)
        .unwrap_or_default()
        .trim();
    if text.contains("paint(") || what.contains("`paint`") {
        return Some(format!(
            "it needs the function `fn paint(at: Place) -> vec4<f32>` ({what})"
        ));
    }
    Some(format!(
        "a name in it is one that WGSL or Mara uses itself: {what}, at `{text}`"
    ))
}

/// The lines the application wrote of the WGSL of an element's effect, and where it is made.
fn origin(effect: &ShaderEffect) -> Option<(u32, SharedStr)> {
    #[cfg(feature = "effects")]
    if let Some(element) = &effect.element {
        return Some((element.code.lines(), element.code.origin().clone()));
    }
    let _ = effect;
    None
}

impl Effects {
    fn compile<D: Device>(&mut self, device: &mut D, effect: &ShaderEffect) -> Option<Compiled> {
        let source = &effect.wgsl;
        if let Some(known) = self.shaders.get(source) {
            return *known;
        }
        let origin = origin(effect);
        let result =
            check(source, origin.as_ref().map(|o| o.0)).and_then(|(full, uniform_size)| {
                let id = device.create_shader(&full)?;
                Ok(Compiled { id, uniform_size })
            });
        let compiled = match result {
            Ok(compiled) => Some(compiled),
            Err(message) => {
                self.errors.push(ShaderError {
                    source: source.clone(),
                    message,
                    effect: origin.map(|o| o.1),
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

/// The bytes of the application's uniform block.
fn uniforms(effect: &ShaderEffect, place: (Rect, Affine), offsets: &[u32]) -> Vec<u8> {
    #[cfg(feature = "effects")]
    if let Some(element) = &effect.element {
        return element
            .uniforms(place.0, place.1, offsets)
            .unwrap_or_default();
    }
    let _ = (place, offsets);
    effect.uniforms.to_vec()
}

#[cfg(feature = "effects")]
fn changes_layer(op: &ShaderOp) -> bool {
    let input = op.effect.element.as_ref().map(|element| element.input);
    input == Some(mara_scene::effect::EffectInput::Layer)
}

/// How far an effect reads that changes the layer it is in, 0 for any other shader.
#[cfg(feature = "effects")]
pub(super) fn layer_halo(op: &ShaderOp) -> i32 {
    match &op.effect.element {
        Some(element) if changes_layer(op) => element.halo(),
        _ => 0,
    }
}

#[cfg(feature = "effects")]
impl<D: Device> Renderer<D> {
    /// Whether the pictures of an effect fit into one texture. Says so once if not.
    fn holds_pictures(&mut self, effect: &ShaderEffect) -> bool {
        let Some(element) = &effect.element else {
            return true;
        };
        let max = u64::from(self.device.max_texture_size());
        let width: u64 = element
            .images
            .iter()
            .map(|e| u64::from(e.image.size.0))
            .sum();
        let low = |e: &EffectImage| e.is_whole() && u64::from(e.image.size.1) <= max;
        let fits = width <= max && element.images.iter().all(low);
        if !fits && element.code.tell() {
            self.effects.errors.push(ShaderError {
                source: effect.wgsl.clone(),
                message: format!(
                    "its pictures are broken or together larger than the {max} pixels this \
                     graphics card takes"
                ),
                effect: Some(element.code.origin().clone()),
            });
        }
        fits
    }

    /// Replaces what has been drawn in a layer by what the effect makes of it.
    fn change_layer(&mut self, op: &ShaderOp, context: Context) -> Result<(), GpuError> {
        let layer = context.surface;
        let area = intersect(context.clip, layer.rect());
        if area.is_empty() {
            return Ok(());
        }
        let Some(compiled) = self.compiled(&op.effect) else {
            return self.stand_in(&op.effect, op.shape, op.transform, context);
        };
        let place = (op.shape.rect, op.transform);
        let view = IntRect::new(
            layer.x,
            layer.y,
            area.right() - layer.x,
            area.bottom() - layer.y,
        );
        let changed = self.run_shader(compiled, &op.effect, area, place, Some(layer), view)?;
        let [x, y, _, _] = layer.scissor(area);
        self.enc.copy(
            changed.texture,
            layer.texture,
            changed.scissor(area),
            [x, y],
        );
        self.pool.give(changed.texture);
        Ok(())
    }

    /// Paints what the app gave for an effect that cannot run.
    fn stand_in(
        &mut self,
        effect: &ShaderEffect,
        shape: mara_scene::Shape,
        transform: Affine,
        context: Context,
    ) -> Result<(), GpuError> {
        let element = effect.element.as_ref();
        let Some(brush) = element.and_then(|e| e.stand_in.clone()) else {
            return Ok(());
        };
        let mut rect = mara_scene::RectOp::new(shape, brush);
        rect.transform = transform;
        self.rect(&rect, context)
    }

    /// The same for an effect on what is behind an element.
    pub(super) fn backdrop_stand_in(
        &mut self,
        backdrop: &mara_scene::Backdrop,
        surface: Surface,
        clip: IntRect,
    ) -> Result<(), GpuError> {
        let Some(effect) = &backdrop.shader else {
            return Ok(());
        };
        let (shape, transform) = backdrop.placed();
        let context = Context {
            surface,
            clip,
            node: super::records::NONE,
            opaque: false,
        };
        self.stand_in(effect, shape, transform, context)
    }
}

impl<D: Device> Renderer<D> {
    /// The compiled form of `effect`; `None` after a reported error.
    pub(super) fn compiled(&mut self, effect: &ShaderEffect) -> Option<Compiled> {
        #[cfg(feature = "effects")]
        if !self.holds_pictures(effect) {
            return None;
        }
        self.effects.compile(&mut self.device, effect)
    }

    /// The texture with the pictures of an effect, and where in it each one begins.
    fn pictures(&mut self, effect: &ShaderEffect) -> Result<(Option<TexId>, Vec<u32>), GpuError> {
        #[cfg(feature = "effects")]
        if let Some(element) = &effect.element
            && !element.images.is_empty()
        {
            let whole = |image: &mara_scene::Image| {
                IntRect::new(0, 0, image.size.0 as i32, image.size.1 as i32)
            };
            let parts: Vec<_> = element
                .images
                .iter()
                .map(|e| (&e.image, whole(&e.image)))
                .collect();
            let (texture, placed) = self.images.get(&mut self.device, &parts, false)?;
            return Ok((Some(texture), placed.iter().map(|p| p.offset.0).collect()));
        }
        let _ = effect;
        Ok((None, Vec::new()))
    }

    /// Runs `effect` over `area` into a pooled target. `place` is the shape's box and its
    /// transform to device pixels, `backdrop` a texture and the rect it holds.
    pub(super) fn run_shader(
        &mut self,
        compiled: Compiled,
        effect: &ShaderEffect,
        area: IntRect,
        place: (Rect, Affine),
        backdrop: Option<Surface>,
        backdrop_rect: IntRect,
    ) -> Result<Surface, GpuError> {
        let bounds = place.1.transform_rect(place.0);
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
        let (image, offsets) = self.pictures(effect)?;
        let mut uniforms = uniforms(effect, place, &offsets);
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
            textures: [None, None, None, backdrop.map(|b| b.texture), image],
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
        #[cfg(feature = "effects")]
        if changes_layer(op) {
            return self.change_layer(op, context);
        }
        let Some(geometry) = Geometry::new(op.shape, op.transform) else {
            return Ok(());
        };
        let visible = intersect(context.clip, geometry.bounds);
        if visible.is_empty() {
            return Ok(());
        }
        let Some(compiled) = self.compiled(&op.effect) else {
            #[cfg(feature = "effects")]
            self.stand_in(&op.effect, op.shape, op.transform, context)?;
            return Ok(());
        };
        let bounds = (op.shape.rect, op.transform);
        let empty = super::geom::EMPTY;
        let scratch = self.run_shader(compiled, &op.effect, visible, bounds, None, empty)?;
        self.stamp(context.surface, &geometry, context.node, scratch, visible)?;
        self.pool.give(scratch.texture);
        Ok(())
    }
}
