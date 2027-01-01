//! What goes into the buffers and textures of a 3D picture, and checks of what an app gave.

use std::sync::LazyLock;

use mara_scene::{Image, SpaceDraw, SpaceShader};

use super::super::draw::byte;
use crate::device::GpuError;
use crate::device::space::{BufId, BufKind, SpaceDevice, bytes};

/// Numbers compared at once to find out which instances changed.
const BLOCK: usize = 32;
/// Most instances of one draw.
const MAX_INSTANCES: u32 = 1 << 20;

/// A uniform buffer and what it holds.
#[derive(Debug, Default)]
pub(super) struct Uniform {
    buffer: Option<(BufId, u32)>,
    kept: Vec<f32>,
}

impl Uniform {
    pub(super) fn set<D: SpaceDevice>(
        &mut self,
        device: &mut D,
        numbers: &[f32],
        least: u32,
    ) -> Result<BufId, GpuError> {
        let need = (numbers.len() as u32 * 4)
            .max(least)
            .max(16)
            .next_multiple_of(16);
        let buffer = match self.buffer {
            Some((buffer, size)) if size >= need => {
                if self.kept == numbers {
                    return Ok(buffer);
                }
                buffer
            }
            _ => {
                let made = device.create_buffer(BufKind::Uniform, need)?;
                if let Some((old, _)) = self.buffer.replace((made, need)) {
                    device.destroy_buffer(old);
                }
                made
            }
        };
        self.kept.clear();
        self.kept.extend_from_slice(numbers);
        device.write_buffer(buffer, 0, bytes(numbers));
        Ok(buffer)
    }

    pub(super) fn destroy<D: SpaceDevice>(&mut self, device: &mut D) {
        if let Some((buffer, _)) = self.buffer.take() {
            device.destroy_buffer(buffer);
        }
    }
}

/// The runs of `new` that differ from `old`, as ranges of numbers.
pub(super) fn changes(old: &[f32], new: &[f32]) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, block) in new.chunks(BLOCK).enumerate() {
        let start = index * BLOCK;
        let end = start + block.len();
        let same = old.get(start..end).is_some_and(|old| {
            old.iter()
                .zip(block)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        });
        if same {
            continue;
        }
        match runs.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => runs.push(start..end),
        }
    }
    runs
}

/// The levels of a picture for [`SpaceDevice::create_mipped`]. Colors are averaged as light,
/// weighted by how much they cover, so that see-through pixels lend no color to others.
pub(super) fn levels(image: &Image) -> Vec<Vec<u8>> {
    let table: [f32; 256] = std::array::from_fn(|i| decode(i as f32 / 255.0));
    // The same for a color that is multiplied with alpha, by both; most pictures need none.
    let mut beside: Vec<f32> = Vec::new();
    let (mut w, mut h) = (image.size.0 as usize, image.size.1 as usize);
    // Premultiplied light and coverage.
    let mut pixels: Vec<[f32; 4]> = Vec::new();
    let mut first = Vec::with_capacity(w * h * 4);
    for pixel in image.pixels.iter() {
        let [b, g, r, a] = pixel.to_le_bytes();
        if a == 255 {
            pixels.push([b, g, r, a].map(|v| table[usize::from(v)]));
            first.extend_from_slice(&[b, g, r, a]);
            continue;
        }
        if beside.is_empty() {
            let straight = |i: usize| ((i & 255) as f32 / (i >> 8).max(1) as f32).min(1.0);
            beside.extend((0..1 << 16).map(|i| decode(straight(i))));
        }
        let cover = f32::from(a) / 255.0;
        let light = |v: u8| beside[usize::from(a) << 8 | usize::from(v)] * cover;
        let light = [light(b), light(g), light(r), cover];
        pixels.push(light);
        first.extend(stored(light));
    }
    let mut levels = vec![first];
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = Vec::with_capacity(nw * nh);
        for y in 0..nh {
            for x in 0..nw {
                // Odd sizes lose no row: the last pixel averages up to three.
                let xs = x * w / nw..((x + 1) * w).div_ceil(nw);
                let ys = y * h / nh..((y + 1) * h).div_ceil(nh);
                let count = (xs.len() * ys.len()) as f32;
                let mut sum = [0.0; 4];
                for pixel in ys.flat_map(|y| xs.clone().map(move |x| y * w + x)) {
                    for (sum, v) in sum.iter_mut().zip(pixels[pixel]) {
                        *sum += v;
                    }
                }
                next.push(sum.map(|v| v / count));
            }
        }
        levels.push(next.iter().copied().flat_map(stored).collect());
        (pixels, w, h) = (next, nw, nh);
    }
    levels
}

/// Linear light of an sRGB value.
fn decode(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Light as the bytes of an sRGB texture, whose coverage is stored as it is.
fn stored([b, g, r, a]: [f32; 4]) -> [u8; 4] {
    let encode = &*ENCODE;
    [encode.byte(b), encode.byte(g), encode.byte(r), byte(a)]
}

/// The sRGB byte of an amount of light.
fn encoded(v: f32) -> u8 {
    byte(if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    })
}

/// [`encoded`] without its power, which would take seconds for the pictures of a model.
struct Encode {
    /// The least light of each byte, and infinity after the last.
    from: [f32; 257],
    /// The byte at the start of each 4096th.
    near: Box<[u8]>,
}

static ENCODE: LazyLock<Encode> = LazyLock::new(|| {
    let mut from = [f32::INFINITY; 257];
    from[0] = 0.0;
    for (byte, from) in from.iter_mut().enumerate().take(256).skip(1) {
        // Between the numbers from 0 to 1, which are in order as bits too.
        let (mut below, mut above) = (0, 1.0_f32.to_bits());
        while above - below > 1 {
            let middle = below.midpoint(above);
            if usize::from(encoded(f32::from_bits(middle))) >= byte {
                above = middle;
            } else {
                below = middle;
            }
        }
        *from = f32::from_bits(above);
    }
    let near = (0..=4096).map(|i| encoded(i as f32 / 4096.0)).collect();
    Encode { from, near }
});

impl Encode {
    fn byte(&self, v: f32) -> u8 {
        // What is no number is black, as it is for `encoded`.
        let v = if v > 0.0 { v.min(1.0) } else { 0.0 };
        let mut byte = usize::from(self.near[(v * 4096.0) as usize]);
        while self.from[byte + 1] <= v {
            byte += 1;
        }
        byte as u8
    }
}

/// Checks the module of a shader and says how large its shared numbers are.
pub(super) fn check(shader: &SpaceShader) -> Result<u32, String> {
    let source = &shader.wgsl;
    if shader
        .vertex
        .iter()
        .chain(shader.instance)
        .any(|n| !matches!(n, 1..=4))
    {
        return Err("an attribute takes 1 to 4 numbers".into());
    }
    if shader.vertex.len() + shader.instance.len() > 16 {
        return Err("a shader may have at most 16 attributes".into());
    }
    let module = naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|e| e.emit_to_string(source))?;
    let mut layouter = naga::proc::Layouter::default();
    layouter
        .update(module.to_ctx())
        .map_err(|e| e.to_string())?;
    let mut globals = 0;
    for (_, global) in module.global_variables.iter() {
        match &global.binding {
            Some(at) if at.group == 0 && at.binding <= 6 => {
                if at.binding == 0 {
                    globals = layouter[global.ty].size;
                }
            }
            Some(at) => {
                return Err(format!(
                    "group {} binding {} is not one of 0 to 6",
                    at.group, at.binding
                ));
            }
            None => {}
        }
    }
    Ok(globals)
}

/// Whether a draw stays inside its mesh and the numbers of its picture.
pub(super) fn fits(draw: &SpaceDraw, instances: usize) -> bool {
    let (vertex, instance) = draw.shader.strides();
    let end = draw.first as usize + instance * draw.count as usize;
    draw.mesh.stride() == vertex && end <= instances && draw.count <= MAX_INSTANCES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_runs_that_differ_are_sent() {
        let old = vec![0.0; 200];
        let mut new = old.clone();
        assert!(changes(&old, &new).is_empty());
        new[70] = 1.0;
        new[100] = 1.0;
        new[199] = 1.0;
        assert_eq!(changes(&old, &new), [64..128, 192..200]);
        let grown = changes(&old[..64], &new);
        assert_eq!(grown.first(), Some(&(64..200)), "numbers added at the end");
    }

    #[test]
    fn the_quick_way_to_store_light_gives_the_same_bytes() {
        let mut wrong = 0;
        // Every 101st number from 0 to 1, and both sides of each step.
        for bits in (0..=1.0_f32.to_bits()).step_by(101) {
            let v = f32::from_bits(bits);
            wrong += u32::from(ENCODE.byte(v) != encoded(v));
        }
        for from in &ENCODE.from[1..256] {
            for bits in from.to_bits() - 2..=from.to_bits() + 2 {
                let v = f32::from_bits(bits);
                wrong += u32::from(ENCODE.byte(v) != encoded(v));
            }
        }
        for v in [-1.0, f32::NAN, 1.5, f32::INFINITY] {
            wrong += u32::from(ENCODE.byte(v) != encoded(v));
        }
        assert_eq!(wrong, 0);
    }

    #[test]
    fn smaller_versions_average_light_and_lend_no_color_from_nothing() {
        let image = |pixels: Vec<u32>, size| {
            Image::from_premul_bgra8(size, 1, pixels.into()).expect("an image")
        };
        // Half black, half white is half the light, which is 188 in sRGB and not 128.
        let gray = levels(&image(vec![0xff00_0000, 0xffff_ffff], 2));
        assert_eq!(gray[1], [188, 188, 188, 255]);
        // Red beside nothing stays red: its light halves together with its coverage.
        let red = levels(&image(vec![0xffff_0000, 0], 2));
        assert_eq!(red[1], [0, 0, 188, 128]);
        let sizes: Vec<usize> = levels(&image(vec![u32::MAX; 5], 5))
            .iter()
            .map(Vec::len)
            .collect();
        assert_eq!(sizes, [20, 8, 4]);
    }
}
