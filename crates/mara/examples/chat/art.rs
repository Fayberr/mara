use mara::prelude::*;

/// A smoothstep transition from 0.0 to 1.0 between `edge0` and `edge1`.
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Anti-aliased fractional band around 0 in `[0, period)`, returning coverage in `[0, 1]`.
fn aa_band(phase: f32, width: f32, feather: f32) -> f32 {
    let p = phase.rem_euclid(1.0);
    let dist = p.min(1.0 - p);
    1.0 - smoothstep(width * 0.5, width * 0.5 + feather, dist)
}

/// A coastal route study drawn as stacked shapes on a paper-colored map.
pub fn coastal_map() -> Image {
    // Generated at 2x of the 358x86 display slot with smooth anti-aliased strokes
    // so contour lines and waves stay clean without dotted moire at any scale.
    const WIDTH: u32 = 716;
    const HEIGHT: u32 = 172;
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let u = (x as f32 + 0.5) / WIDTH as f32;
            let v = (y as f32 + 0.5) / HEIGHT as f32;
            let shore = 0.53 + 0.14 * (u * 10.1).sin() + 0.065 * (u * 28.0).sin() + u * 0.16;
            let distance = v - shore;
            let grain = ((x.wrapping_mul(789_221) ^ y.wrapping_mul(137_631)) % 13) as f32 / 13.0;

            let sea_base = Color::hex(0x366f72)
                .mix(Color::hex(0x9dbab0), (1.0 - distance * 3.7).clamp(0.0, 1.0));
            let wave_cov =
                aa_band(distance * 30.0 + u * 0.5, 0.14, 0.12) * smoothstep(0.005, 0.03, distance);
            let sea = sea_base.mix(Color::WHITE, 0.18 * wave_cov);

            let sand = Color::hex(0xe8cda3);

            let slope = -distance + 0.045 * (u * 36.0 + v * 3.0).sin();
            let land_base =
                Color::hex(0xb9c6a4).mix(Color::hex(0xe9e1c2), (slope * 2.8).clamp(0.0, 1.0));
            let contour_cov =
                aa_band(slope * 18.0, 0.11, 0.09) * smoothstep(0.04, 0.065, -distance);
            let mut land = land_base.mix(Color::hex(0x7d8f6e), 0.22 * contour_cov);

            let trail = shore - 0.13 - 0.023 * (u * 16.0).sin();
            let dash = smoothstep(0.0, 0.06, (u * 48.0).fract())
                * (1.0 - smoothstep(0.62, 0.68, (u * 48.0).fract()));
            let trail_cov = (1.0 - smoothstep(0.006, 0.013, (trail - v).abs())) * dash;
            land = land.mix(Color::hex(0x9c5e3d), trail_cov);

            let mut pin_cov = 0.0_f32;
            for &p in &[0.20_f32, 0.46, 0.77] {
                let d = ((u - p) * (WIDTH as f32 / HEIGHT as f32)).hypot(v - trail);
                pin_cov = pin_cov.max(1.0 - smoothstep(0.018, 0.026, d));
            }
            land = land.mix(Color::hex(0x94452e), pin_cov);

            let mut color = land.mix(sand, smoothstep(-0.040, -0.030, distance));
            color = color.mix(sea, smoothstep(-0.004, 0.004, distance));

            let gx = (x % 48) as f32;
            let gy = (y % 48) as f32;
            let grid_cov = (1.0 - smoothstep(0.4, 1.4, gx.min(48.0 - gx)))
                .max(1.0 - smoothstep(0.4, 1.4, gy.min(48.0 - gy)));
            pixels.push(
                color
                    .mix(Color::hex(0x5c6356), grain * 0.04 + grid_cov * 0.07)
                    .to_premul_bgra8(),
            );
        }
    }
    Image::new(ImageId(0x4649454c44), (WIDTH, HEIGHT), 0, pixels).with_opaque(true)
}
