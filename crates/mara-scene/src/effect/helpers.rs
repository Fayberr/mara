//! The helpers of the WGSL for functions on the processor, with the same results.

use mara_types::Color;

pub(super) fn lerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
}

/// A color with its alpha multiplied in, as `premultiplied` in WGSL.
pub fn premultiplied(color: Color) -> [f32; 4] {
    let Color { r, g, b, a } = color;
    [r * a, g * a, b * a, a]
}

/// The opposite of [`premultiplied`].
pub fn straight([r, g, b, a]: [f32; 4]) -> Color {
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    Color::new(r / a, g / a, b / a, a)
}

/// From one color to another without dark edges where one is transparent.
pub fn blend(from: Color, to: Color, amount: f32) -> Color {
    straight(lerp(premultiplied(from), premultiplied(to), amount))
}

/// One color laid on another.
pub fn over(top: Color, bottom: Color) -> Color {
    let (a, b) = (premultiplied(top), premultiplied(bottom));
    straight(std::array::from_fn(|i| a[i] + b[i] * (1.0 - top.a)))
}

/// A random number from 0 to 1 for a whole cell of a grid. The same as on the graphics card.
pub fn random(x: f32, y: f32) -> f32 {
    let cell = |v: f32| (v.floor() as i32).cast_unsigned();
    let mut h = cell(x)
        .wrapping_mul(0x8da6_b343)
        .wrapping_add(cell(y).wrapping_mul(0xd816_3841));
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_215.0
}

/// Smooth noise from 0 to 1, with bumps about one unit wide.
pub fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let ease = |f: f32| f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let (tx, ty) = (ease(x - i), ease(y - j));
    let mix = |a: f32, b: f32, t: f32| a * (1.0 - t) + b * t;
    let top = mix(random(i, j), random(i + 1.0, j), tx);
    let bottom = mix(random(i, j + 1.0), random(i + 1.0, j + 1.0), tx);
    mix(top, bottom, ty)
}

/// Noise from 0 to 1 with finer and finer detail, up to 8 layers of it.
pub fn turbulence(mut x: f32, mut y: f32, layers: i32) -> f32 {
    let (mut sum, mut total, mut size) = (0.0, 0.0, 1.0);
    for _ in 0..layers.clamp(1, 8) {
        sum += noise(x, y) * size;
        total += size;
        size *= 0.5;
        (x, y) = (x * 2.0 + 17.0, y * 2.0 + 31.0);
    }
    sum / total
}
