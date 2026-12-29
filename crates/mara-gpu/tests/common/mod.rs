//! The scene set both tiers render, and how their pictures are compared.
//! The scenes are mara-cpu's showcase plus a few that stress what a GPU does
//! differently (transforms, clips, blend groups, many small batches).

// Each test binary uses its own part of this module.
#![allow(dead_code)]

#[path = "../../../mara-cpu/examples/showcase/application.rs"]
#[allow(dead_code)]
pub mod application;
#[path = "../../../mara-cpu/examples/showcase/art.rs"]
#[allow(dead_code)]
pub mod art;
mod extra;
#[path = "../../../mara-cpu/examples/showcase/features.rs"]
#[allow(dead_code)]
pub mod features;

use std::error::Error;
use std::fs::{File, create_dir_all};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mara_cpu::{CpuRenderer, Target};
use mara_gpu::{Adapter, Canvas, Gpu};
use mara_scene::{Damage, Op, Scene, ShaderEffect};

pub use art::DemoFont;

/// The WGSL of the showcase's CPU shaders, matched by their uniform bytes.
const WAVES: &str = r"
@group(0) @binding(1) var<uniform> u: vec4<u32>;

fn effect(in: MaraInput) -> vec4<f32> {
    let uv = in.position - in.bounds.xy;
    let frequency = f32(u.x & 0xffu);
    let extra = f32((u.x >> 8u) & 0xffu);
    let line = cos(uv.x / frequency + sin(uv.y / 34.0));
    let wave = cos(uv.y / frequency * 1.1 + cos(uv.x / 47.0));
    let val = sin(line * wave * 6.0) * 0.5 + 0.5;
    let r = uv.x / (in.bounds.z + extra);
    let t = clamp(val * 0.43 + r * 0.32, 0.0, 1.0);
    let a = vec3<f32>(39.0, 69.0, 105.0) / 255.0;
    let b = vec3<f32>(145.0, 221.0, 205.0) / 255.0;
    return vec4<f32>(a + (b - a) * t, 1.0);
}
";

const RIPPLE: &str = r"
@group(0) @binding(1) var<uniform> u: vec4<u32>;

fn effect(in: MaraInput) -> vec4<f32> {
    let shift = sin(floor(in.uv.y * 32.0 + 0.5) / 32.0 * 20.0) * f32(u.x & 0xffu);
    let q = vec2<f32>(in.position.x + shift, in.position.y);
    let c = backdrop(q);
    let r = backdrop(q + vec2<f32>(3.0, 0.0)).r;
    return vec4<f32>(r, c.g * (0.82 + in.uv.x * 0.18), c.b, c.a);
}
";

fn with_wgsl(effect: &ShaderEffect) -> ShaderEffect {
    let mut effect = effect.clone();
    if effect.wgsl.is_empty() {
        effect.wgsl = match *effect.uniforms {
            [23, 3] => WAVES.into(),
            [12] => RIPPLE.into(),
            _ => effect.wgsl,
        };
    }
    effect
}

/// Gives the showcase's CPU-only shaders their WGSL twins.
fn with_shaders(scene: Scene) -> Scene {
    let mut out = Scene::new(scene.size, scene.clear);
    for op in scene.ops() {
        let mut op = op.clone();
        match &mut op {
            Op::Shader(shader) => shader.effect = with_wgsl(&shader.effect),
            Op::PushLayer(layer) => {
                if let Some(backdrop) = &layer.backdrop
                    && let Some(effect) = &backdrop.shader
                {
                    let mut changed = (**backdrop).clone();
                    changed.shader = Some(with_wgsl(effect));
                    layer.backdrop = Some(Arc::new(changed));
                }
            }
            _ => {}
        }
        out.push(op);
    }
    out
}

/// Every scene of the shared set.
pub fn scenes() -> Vec<(&'static str, Scene)> {
    let mut all: Vec<_> = features::scenes()
        .into_iter()
        .map(|(name, scene)| (name, with_shaders(scene)))
        .collect();
    all.push(("app-window", application::window()));
    all.push(("cards", application::cards()));
    all.push(("glass-bench", application::glass_benchmark()));
    all.push(("blur-bench", application::blur_benchmark()));
    all.extend(extra::scenes());
    all
}

/// The adapter tests run on: `MARA_GPU_ADAPTER=hardware` or the software
/// rasterizer, which gives the same pixels on every machine.
pub fn adapter() -> Adapter {
    match std::env::var("MARA_GPU_ADAPTER").as_deref() {
        Ok("hardware") => Adapter::Hardware,
        _ => Adapter::Software,
    }
}

pub fn gpu_pixels(gpu: &mut Gpu, scene: &Scene) -> Result<Vec<u32>, Box<dyn Error>> {
    let mut canvas = Canvas::default();
    gpu.render(&mut canvas, scene, &Damage::Full, &mut DemoFont)?;
    let pixels = gpu.read(&canvas)?;
    gpu.release(canvas);
    Ok(pixels)
}

pub fn cpu_pixels(scene: &Scene) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut pixels = vec![0; (w * h) as usize];
    CpuRenderer::new().render(
        scene,
        &Damage::Full,
        &mut DemoFont,
        &mut Target::new(&mut pixels, w, h),
    );
    pixels
}

/// How two pictures differ, by the largest channel difference of each pixel.
#[derive(Clone, Copy, Debug, Default)]
pub struct Difference {
    pub max: u8,
    /// Pixels off by more than 2 levels.
    pub visible: usize,
    /// Pixels off by more than 8 levels.
    pub large: usize,
}

pub fn pixel_difference(a: u32, b: u32) -> u8 {
    a.to_le_bytes()
        .into_iter()
        .zip(b.to_le_bytes())
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap_or(0)
}

pub fn compare(a: &[u32], b: &[u32]) -> Difference {
    let mut out = Difference::default();
    for (&a, &b) in a.iter().zip(b) {
        let d = pixel_difference(a, b);
        out.max = out.max.max(d);
        out.visible += usize::from(d > 2);
        out.large += usize::from(d > 8);
    }
    out
}

/// Where pictures go: `MARA_SCENES_OUT`, or the test's temporary directory.
pub fn output_directory() -> PathBuf {
    std::env::var_os("MARA_SCENES_OUT").map_or_else(
        || PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scenes"),
        PathBuf::from,
    )
}

/// The difference amplified on a dimmed copy of the reference.
pub fn difference_image(a: &[u32], b: &[u32]) -> Vec<u32> {
    a.iter()
        .zip(b)
        .map(|(&a, &b)| {
            let d = pixel_difference(a, b);
            if d == 0 {
                0xff00_0000 | ((a >> 2) & 0x003f_3f3f)
            } else {
                let level = u32::from(d).saturating_mul(32).min(255);
                0xff00_0000 | (255 << 16) | (level << 8)
            }
        })
        .collect()
}

pub fn save(path: &Path, size: (u32, u32), pixels: &[u32]) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
    }
    let bytes: Vec<u8> = pixels
        .iter()
        .flat_map(|p| {
            let [b, g, r, a] = p.to_le_bytes();
            let straight = |c: u8| {
                if a == 0 {
                    0
                } else {
                    ((u16::from(c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8
                }
            };
            [straight(r), straight(g), straight(b), a]
        })
        .collect();
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), size.0, size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&bytes)?;
    Ok(())
}
