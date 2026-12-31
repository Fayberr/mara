use mara_scene::BlendMode;
use mara_types::Color;

pub(crate) type Pixel = u32;

#[inline]
pub(crate) fn byte(x: f32) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
pub(crate) fn mul255(a: u16, b: u16) -> u16 {
    let v = a * b + 128;
    (v + (v >> 8)) >> 8
}

#[inline]
pub(crate) fn scale(p: Pixel, a: u8) -> Pixel {
    let a = u32::from(a);
    let rb = (p & 0x00ff00ff) * a + 0x00800080;
    let ag = ((p >> 8) & 0x00ff00ff) * a + 0x00800080;
    let rb = (rb + ((rb >> 8) & 0x00ff00ff)) >> 8;
    let ag = ag + ((ag >> 8) & 0x00ff00ff);
    (rb & 0x00ff00ff) | (ag & 0xff00ff00)
}

#[inline]
pub(crate) fn over(src: Pixel, dst: Pixel) -> Pixel {
    src + scale(dst, 255 - (src >> 24) as u8)
}

#[inline]
pub(crate) fn paint(row: &mut [Pixel], src: Pixel) {
    match src >> 24 {
        0 => {}
        255 => row.fill(src),
        _ => {
            let sources = [src; 32];
            for chunk in row.chunks_mut(sources.len()) {
                crate::simd::over_span_here(chunk, &sources[..chunk.len()]);
            }
        }
    }
}

#[inline]
pub(crate) fn channels(p: Pixel) -> [f32; 4] {
    p.to_le_bytes().map(|v| f32::from(v) * (1.0 / 255.0))
}

#[inline]
pub(crate) fn pack([b, g, r, a]: [f32; 4]) -> Pixel {
    u32::from_le_bytes([byte(b.min(a)), byte(g.min(a)), byte(r.min(a)), byte(a)])
}

#[inline]
pub(crate) fn straight(p: Pixel) -> Color {
    let [b, g, r, a] = channels(p);
    if a == 0.0 {
        Color::TRANSPARENT
    } else {
        Color::new(r / a, g / a, b / a, a)
    }
}

#[inline]
pub(crate) fn lerp<const N: usize>(a: [f32; N], b: [f32; N], t: f32) -> [f32; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

#[inline]
pub(crate) fn bilinear(x: f32, y: f32, mut fetch: impl FnMut(i32, i32) -> Pixel) -> [f32; 4] {
    // Integer coordinates address pixel edges, not centers.
    let x = x - 0.5;
    let y = y - 0.5;
    let i = x.floor() as i32;
    let j = y.floor() as i32;
    let u = x - i as f32;
    let v = y - j as f32;
    let right = i.saturating_add(1);
    let bottom = j.saturating_add(1);
    lerp(
        lerp(channels(fetch(i, j)), channels(fetch(right, j)), u),
        lerp(
            channels(fetch(i, bottom)),
            channels(fetch(right, bottom)),
            u,
        ),
        v,
    )
}

#[inline]
pub(crate) fn composite(src: Pixel, dst: Pixel, mode: BlendMode) -> Pixel {
    debug_assert!(
        mode.shares().is_none(),
        "these go through `cover_composite`"
    );
    if mode == BlendMode::Normal || src >> 24 == 0 || dst >> 24 == 0 {
        return over(src, dst);
    }

    let [sb, sg, sr, sa] = channels(src);
    let [db, dg, dr, da] = channels(dst);
    let s = [sr / sa, sg / sa, sb / sa];
    let d = [dr / da, dg / da, db / da];
    let [r, g, b] = match mode {
        BlendMode::Hue => set_lum(set_sat(s, saturation(d)), lum(d)),
        BlendMode::Saturation => set_lum(set_sat(d, saturation(s)), lum(d)),
        BlendMode::Color => set_lum(s, lum(d)),
        BlendMode::Luminosity => set_lum(d, lum(s)),
        _ => std::array::from_fn(|i| separable(s[i], d[i], mode)),
    };
    let both = sa * da;
    pack([
        (1.0 - da) * sb + (1.0 - sa) * db + both * b,
        (1.0 - da) * sg + (1.0 - sa) * dg + both * g,
        (1.0 - da) * sr + (1.0 - sa) * dr + both * r,
        sa + (1.0 - sa) * da,
    ])
}

/// The modes that go by coverage, see [`BlendMode::shares`]. `outer` is how far the clips
/// around the layer let the change through. In whole numbers, as in `composite.wgsl`.
#[inline]
pub(crate) fn cover_composite(src: Pixel, dst: Pixel, shares: [[i32; 2]; 2], outer: u8) -> Pixel {
    let share = |[fixed, of]: [i32; 2], other: Pixel| {
        (fixed * 255 + of * (other >> 24) as i32).clamp(0, 255) as u8
    };
    let sum = |a: Pixel, b: Pixel| {
        let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
        let alpha = a[3].saturating_add(b[3]);
        let mut both: [u8; 4] = std::array::from_fn(|i| a[i].saturating_add(b[i]).min(alpha));
        both[3] = alpha;
        u32::from_le_bytes(both)
    };
    let [above, below] = shares;
    let mixed = sum(scale(src, share(above, dst)), scale(dst, share(below, src)));
    if outer == 255 {
        mixed
    } else {
        sum(scale(mixed, outer), scale(dst, 255 - outer))
    }
}

fn separable(s: f32, d: f32, mode: BlendMode) -> f32 {
    fn hard_light(s: f32, d: f32) -> f32 {
        if s <= 0.5 {
            2.0 * s * d
        } else {
            1.0 - 2.0 * (1.0 - s) * (1.0 - d)
        }
    }
    match mode {
        BlendMode::Multiply => s * d,
        BlendMode::Screen => s + d - s * d,
        BlendMode::Overlay => hard_light(d, s),
        BlendMode::Darken => s.min(d),
        BlendMode::Lighten => s.max(d),
        BlendMode::ColorDodge if d == 0.0 => 0.0,
        BlendMode::ColorDodge if s == 1.0 => 1.0,
        BlendMode::ColorDodge => (d / (1.0 - s)).min(1.0),
        BlendMode::ColorBurn if d == 1.0 => 1.0,
        BlendMode::ColorBurn if s == 0.0 => 0.0,
        BlendMode::ColorBurn => 1.0 - ((1.0 - d) / s).min(1.0),
        BlendMode::HardLight => hard_light(s, d),
        BlendMode::SoftLight if s <= 0.5 => d - (1.0 - 2.0 * s) * d * (1.0 - d),
        BlendMode::SoftLight => {
            let curve = if d <= 0.25 {
                ((16.0 * d - 12.0) * d + 4.0) * d
            } else {
                d.sqrt()
            };
            d + (2.0 * s - 1.0) * (curve - d)
        }
        BlendMode::Difference => (d - s).abs(),
        BlendMode::Exclusion => s + d - 2.0 * s * d,
        _ => s,
    }
}

fn lum([r, g, b]: [f32; 3]) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

fn saturation(rgb: [f32; 3]) -> f32 {
    rgb.into_iter().reduce(f32::max).unwrap_or(0.0)
        - rgb.into_iter().reduce(f32::min).unwrap_or(0.0)
}

fn set_sat(rgb: [f32; 3], value: f32) -> [f32; 3] {
    let lo = rgb[0].min(rgb[1]).min(rgb[2]);
    let range = saturation(rgb);
    if range > 0.0 {
        rgb.map(|c| (c - lo) * value / range)
    } else {
        [0.0; 3]
    }
}

fn set_lum(rgb: [f32; 3], value: f32) -> [f32; 3] {
    let delta = value - lum(rgb);
    let mut rgb = rgb.map(|c| c + delta);
    let lo = rgb[0].min(rgb[1]).min(rgb[2]);
    let hi = rgb[0].max(rgb[1]).max(rgb[2]);
    if lo < 0.0 {
        rgb = rgb.map(|c| value + (c - value) * value / (value - lo));
    }
    if hi > 1.0 {
        rgb = rgb.map(|c| value + (c - value) * (1.0 - value) / (hi - value));
    }
    rgb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_scaling_matches_each_independent_channel() {
        for a in 0..=255 {
            for v in 0..=255u8 {
                let p = [v, v / 2, 255 - v, v / 3];
                let expected = p.map(|x| ((u32::from(x) * u32::from(a) + 127) / 255) as u8);
                assert_eq!(scale(u32::from_le_bytes(p), a).to_le_bytes(), expected);
            }
        }
    }
}
