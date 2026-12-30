//! Expanding gradient stops with pixel lengths, midpoints, hue directions, and
//! non-native color spaces into ordinary `mara-scene` stop ramps.

use crate::style::{GradientSpace, HueArc, Midpoint, StopsData};
use crate::units::Length;
use mara_scene::{ColorSpace, GradientStop};
use mara_types::Color;
use std::sync::Arc;

/// Hard cap so degenerate combinations of stops and midpoints never blow up memory.
const MAX_STOPS: usize = 1024;
/// Maximum adaptive subdivision depth per segment (stops right where curve bends sharply).
const MAX_DEPTH: u8 = 9;
/// Channel error threshold (~0.5 of an 8-bit level) for adaptive subdivision.
const ERROR_LIMIT: f32 = 1.0 / 512.0;

pub(super) fn build_ramp(
    stops: &StopsData,
    midpoints: &[Midpoint],
    space: GradientSpace,
    hue: HueArc,
    line_len: f32,
    scale: f32,
) -> (Arc<[GradientStop]>, ColorSpace) {
    let scene_space = match space {
        GradientSpace::Oklch => ColorSpace::Oklch,
        GradientSpace::Srgb
        | GradientSpace::LinearSrgb
        | GradientSpace::Oklab
        | GradientSpace::Hsl => ColorSpace::Srgb,
    };

    // Fast path for ordinary normalized stops with no baking required.
    if let StopsData::Normalized(list) = stops
        && midpoints.is_empty()
        && matches!(space, GradientSpace::Srgb | GradientSpace::Oklch)
        && (space == GradientSpace::Srgb || hue == HueArc::Shorter)
    {
        return (Arc::from(list.as_slice()), scene_space);
    }

    let mut base: Vec<GradientStop> = match stops {
        StopsData::Normalized(list) => list.clone(),
        StopsData::Lengths(list) => list
            .iter()
            .map(|&(len, color)| GradientStop::new(resolve_len(len, line_len, scale), color))
            .collect(),
    };
    fixup_stops(&mut base);

    if base.len() < 2 {
        return (Arc::from(base), scene_space);
    }

    let mut out = Vec::with_capacity(base.len());
    out.push(base[0]);

    for i in 0..base.len() - 1 {
        let a = base[i];
        let b = base[i + 1];
        let mid = midpoints
            .iter()
            .find(|m| m.after_stop == i)
            .map(|m| resolve_len(m.at, line_len, scale));

        let delta = b.offset - a.offset;
        if delta <= 0.0 || !delta.is_finite() || out.len() >= MAX_STOPS {
            out.push(b);
            continue;
        }

        let exponent = match mid {
            Some(m) if m.is_finite() => {
                let h = (m - a.offset) / delta;
                if h <= 0.0 {
                    out.push(GradientStop::new(a.offset, b.color));
                    out.push(b);
                    continue;
                }
                if h >= 1.0 {
                    out.push(GradientStop::new(b.offset, a.color));
                    out.push(b);
                    continue;
                }
                if (h - 0.5).abs() < 1.0e-5 {
                    None
                } else {
                    Some((0.5_f32).ln() / h.ln())
                }
            }
            _ => None,
        };

        match (space, exponent) {
            (GradientSpace::Srgb, None) => {}
            (GradientSpace::Oklch, None) if hue == HueArc::Shorter => {}
            (GradientSpace::Oklch, None) => {
                expand_oklch_hue(a, b, hue, &mut out);
            }
            (GradientSpace::Oklch, Some(exp)) => {
                subdivide_oklch(a, b, hue, exp, &mut out);
            }
            (_, exp) => {
                subdivide_to_srgb(a, b, space, hue, exp.unwrap_or(1.0), &mut out);
            }
        }
        if out.len() < MAX_STOPS {
            out.push(b);
        }
    }

    (Arc::from(out), scene_space)
}

fn resolve_len(len: Length, line_len: f32, scale: f32) -> f32 {
    match len {
        Length::Px(v) => {
            if line_len > 0.0 && line_len.is_finite() {
                (v * scale) / line_len
            } else {
                0.0
            }
        }
        Length::Pct(p) => p / 100.0,
        Length::Auto | Length::Fr(_) => f32::NAN,
    }
}

/// CSS Images 4 stop fixup: replace non-finite positions and ensure non-decreasing order.
fn fixup_stops(stops: &mut [GradientStop]) {
    if stops.is_empty() {
        return;
    }
    if !stops[0].offset.is_finite() {
        stops[0].offset = 0.0;
    }
    let mut max_so_far = stops[0].offset;
    for stop in &mut stops[1..] {
        if !stop.offset.is_finite() || stop.offset < max_so_far {
            stop.offset = max_so_far;
        } else {
            max_so_far = stop.offset;
        }
    }
}

fn adjust_hue(mut h0: f32, mut h1: f32, arc: HueArc) -> (f32, f32) {
    h0 = h0.rem_euclid(360.0);
    h1 = h1.rem_euclid(360.0);
    match arc {
        HueArc::Shorter => {
            if h1 - h0 > 180.0 {
                h0 += 360.0;
            } else if h1 - h0 < -180.0 {
                h1 += 360.0;
            }
        }
        HueArc::Longer => {
            let d = h1 - h0;
            if d > 0.0 && d < 180.0 {
                h0 += 360.0;
            } else if d > -180.0 && d <= 0.0 {
                h1 += 360.0;
            }
        }
        HueArc::Increasing => {
            if h1 < h0 {
                h1 += 360.0;
            }
        }
        HueArc::Decreasing => {
            if h0 < h1 {
                h0 += 360.0;
            }
        }
    }
    (h0, h1)
}

fn oklch_endpoints(a: Color, b: Color, arc: HueArc) -> (OklchPair, f32) {
    let (l0, c0, mut h0) = a.to_oklch();
    let (l1, c1, mut h1) = b.to_oklch();
    let powerless0 = c0 == 0.0 || a.a <= 0.0;
    let powerless1 = c1 == 0.0 || b.a <= 0.0;
    if powerless0 && !powerless1 {
        h0 = h1;
    } else if powerless1 && !powerless0 {
        h1 = h0;
    }
    let (h0, h1) = if powerless0 && powerless1 {
        (0.0, 0.0)
    } else {
        adjust_hue(h0, h1, arc)
    };
    let delta_h = h1 - h0;
    (
        OklchPair {
            l0,
            c0,
            h0,
            a0: a.a.clamp(0.0, 1.0),
            l1,
            c1,
            delta_h,
            a1: b.a.clamp(0.0, 1.0),
        },
        delta_h,
    )
}

struct OklchPair {
    l0: f32,
    c0: f32,
    h0: f32,
    a0: f32,
    l1: f32,
    c1: f32,
    delta_h: f32,
    a1: f32,
}

impl OklchPair {
    fn mix(&self, t: f32) -> Color {
        let wa = self.a0 * (1.0 - t);
        let wb = self.a1 * t;
        let alpha = wa + wb;
        if alpha <= 0.0 {
            return Color::TRANSPARENT;
        }
        let left = wa / alpha;
        let right = wb / alpha;
        Color::oklch(
            self.l0 * left + self.l1 * right,
            self.c0 * left + self.c1 * right,
            self.h0 + self.delta_h * t,
        )
        .with_alpha(alpha)
    }
}

/// Splits an OKLCH span whose hue arc exceeds 180° into 2 or 3 sub-spans, each
/// under 180°, so the renderer's shorter-arc OKLCH interpolation follows the exact arc.
fn expand_oklch_hue(a: GradientStop, b: GradientStop, arc: HueArc, out: &mut Vec<GradientStop>) {
    let (pair, delta_h) = oklch_endpoints(a.color, b.color, arc);
    let abs_d = delta_h.abs();
    if abs_d < 179.99 {
        return;
    }
    let steps = if abs_d < 350.0 { 2 } else { 3 };
    for k in 1..steps {
        if out.len() >= MAX_STOPS {
            break;
        }
        let u = k as f32 / steps as f32;
        out.push(GradientStop::new(
            a.offset + (b.offset - a.offset) * u,
            pair.mix(u),
        ));
    }
}

fn subdivide_oklch(
    a: GradientStop,
    b: GradientStop,
    arc: HueArc,
    exponent: f32,
    out: &mut Vec<GradientStop>,
) {
    let (pair, delta_h) = oklch_endpoints(a.color, b.color, arc);
    let min_splits = if delta_h.abs() < 179.99 {
        1
    } else if delta_h.abs() < 350.0 {
        2
    } else {
        3
    };
    let eval = |p: f32| pair.mix(p.clamp(0.0, 1.0).powf(exponent));
    for k in 0..min_splits {
        let p0 = k as f32 / min_splits as f32;
        let p1 = (k + 1) as f32 / min_splits as f32;
        let c0 = if k == 0 { a.color } else { eval(p0) };
        let c1 = if k + 1 == min_splits {
            b.color
        } else {
            eval(p1)
        };
        if k > 0 && out.len() < MAX_STOPS {
            out.push(GradientStop::new(a.offset + (b.offset - a.offset) * p0, c0));
        }
        subdivide_interval(
            a.offset,
            b.offset,
            p0,
            p1,
            c0,
            c1,
            0,
            &eval,
            &|x, y| x.mix_oklch(y, 0.5),
            out,
        );
    }
}

fn subdivide_to_srgb(
    a: GradientStop,
    b: GradientStop,
    space: GradientSpace,
    hue: HueArc,
    exponent: f32,
    out: &mut Vec<GradientStop>,
) {
    let eval = |p: f32| {
        let u = p.clamp(0.0, 1.0).powf(exponent);
        mix_space(a.color, b.color, u, space, hue)
    };
    subdivide_interval(
        a.offset,
        b.offset,
        0.0,
        1.0,
        a.color,
        b.color,
        0,
        &eval,
        &|x, y| x.mix(y, 0.5),
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn subdivide_interval(
    t0: f32,
    t1: f32,
    p0: f32,
    p1: f32,
    c0: Color,
    c1: Color,
    depth: u8,
    eval: &impl Fn(f32) -> Color,
    linear_mid: &impl Fn(Color, Color) -> Color,
    out: &mut Vec<GradientStop>,
) {
    if depth >= MAX_DEPTH || out.len() >= MAX_STOPS {
        return;
    }
    let pm = 0.5 * (p0 + p1);
    let cm = eval(pm);
    let approx = linear_mid(c0, c1);
    if max_channel_diff(cm, approx) <= ERROR_LIMIT {
        return;
    }
    subdivide_interval(t0, t1, p0, pm, c0, cm, depth + 1, eval, linear_mid, out);
    if out.len() < MAX_STOPS {
        out.push(GradientStop::new(t0 + (t1 - t0) * pm, cm));
    }
    subdivide_interval(t0, t1, pm, p1, cm, c1, depth + 1, eval, linear_mid, out);
}

fn max_channel_diff(a: Color, b: Color) -> f32 {
    let pa = [a.r * a.a, a.g * a.a, a.b * a.a, a.a];
    let pb = [b.r * b.a, b.g * b.a, b.b * b.a, b.a];
    (0..4)
        .map(|i| (pa[i].clamp(0.0, 1.0) - pb[i].clamp(0.0, 1.0)).abs())
        .fold(0.0_f32, f32::max)
}

fn mix_space(a: Color, b: Color, t: f32, space: GradientSpace, hue: HueArc) -> Color {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 {
        return a;
    }
    if t == 1.0 {
        return b;
    }
    match space {
        GradientSpace::Srgb => a.mix(b, t),
        GradientSpace::Oklch => oklch_endpoints(a, b, hue).0.mix(t),
        GradientSpace::LinearSrgb => mix_linear_srgb(a, b, t),
        GradientSpace::Oklab => mix_oklab(a, b, t),
        GradientSpace::Hsl => mix_hsl(a, b, t, hue),
    }
}

fn to_linear(c: f32) -> f32 {
    let a = c.abs();
    if a <= 0.04045 {
        c / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4).copysign(c)
    }
}

fn to_srgb(c: f32) -> f32 {
    let a = c.abs();
    if a <= 0.0031308 {
        c * 12.92
    } else {
        (1.055 * a.powf(1.0 / 2.4) - 0.055).copysign(c)
    }
}

fn mix_weights(a: Color, b: Color, t: f32) -> (f32, f32, f32) {
    let wa = a.a.clamp(0.0, 1.0) * (1.0 - t);
    let wb = b.a.clamp(0.0, 1.0) * t;
    let sum = wa + wb;
    if sum <= 0.0 {
        (0.0, 0.0, 0.0)
    } else {
        (wa / sum, wb / sum, sum)
    }
}

fn mix_linear_srgb(a: Color, b: Color, t: f32) -> Color {
    let (left, right, alpha) = mix_weights(a, b, t);
    if alpha <= 0.0 {
        return Color::TRANSPARENT;
    }
    Color::new(
        to_srgb(to_linear(a.r) * left + to_linear(b.r) * right),
        to_srgb(to_linear(a.g) * left + to_linear(b.g) * right),
        to_srgb(to_linear(a.b) * left + to_linear(b.b) * right),
        alpha,
    )
}

fn srgb_to_oklab(c: Color) -> (f32, f32, f32) {
    let (r, g, b) = (to_linear(c.r), to_linear(c.g), to_linear(c.b));
    let ll = (0.41222146 * r + 0.53633255 * g + 0.051445994 * b).cbrt();
    let mm = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
    let ss = (0.08830246 * r + 0.28171884 * g + 0.6299787 * b).cbrt();
    (
        0.21045426 * ll + 0.7936178 * mm - 0.004072047 * ss,
        1.9779985 * ll - 2.4285922 * mm + 0.4505937 * ss,
        0.025904037 * ll + 0.78277177 * mm - 0.80867577 * ss,
    )
}

fn oklab_to_srgb(l: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let ll = (l + 0.39633778 * a + 0.21580376 * b).powi(3);
    let mm = (l - 0.105561346 * a - 0.06385417 * b).powi(3);
    let ss = (l - 0.08948418 * a - 1.2914855 * b).powi(3);
    (
        to_srgb(4.0767417 * ll - 3.3077116 * mm + 0.23096993 * ss),
        to_srgb(-1.268438 * ll + 2.6097574 * mm - 0.3413194 * ss),
        to_srgb(-0.0041960863 * ll - 0.7034186 * mm + 1.7076147 * ss),
    )
}

fn mix_oklab(a: Color, b: Color, t: f32) -> Color {
    let (left, right, alpha) = mix_weights(a, b, t);
    if alpha <= 0.0 {
        return Color::TRANSPARENT;
    }
    let (l0, a0, b0) = srgb_to_oklab(a);
    let (l1, a1, b1) = srgb_to_oklab(b);
    let (r, g, b) = oklab_to_srgb(
        l0 * left + l1 * right,
        a0 * left + a1 * right,
        b0 * left + b1 * right,
    );
    Color::new(r, g, b, alpha)
}

fn srgb_to_hsl(c: Color) -> (f32, f32, f32) {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let d = max - min;
    let l = 0.5 * (max + min);
    let s = if l == 0.0 || l == 1.0 {
        0.0
    } else {
        (max - l) / l.min(1.0 - l)
    };
    let h = if d <= 1.0e-6 {
        0.0
    } else if max == c.r {
        60.0 * ((c.g - c.b) / d).rem_euclid(6.0)
    } else if max == c.g {
        60.0 * ((c.b - c.r) / d + 2.0)
    } else {
        60.0 * ((c.r - c.g) / d + 4.0)
    };
    (h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_srgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = h.rem_euclid(360.0);
    let f = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        let a = s * l.min(1.0 - l);
        l - a * (-1.0_f32).max((k - 3.0).min(9.0 - k).min(1.0))
    };
    (f(0.0), f(8.0), f(4.0))
}

fn mix_hsl(a: Color, b: Color, t: f32, arc: HueArc) -> Color {
    let (left, right, alpha) = mix_weights(a, b, t);
    if alpha <= 0.0 {
        return Color::TRANSPARENT;
    }
    let (mut h0, s0, l0) = srgb_to_hsl(a);
    let (mut h1, s1, l1) = srgb_to_hsl(b);
    let p0 = s0 <= 1.0e-6 || a.a <= 0.0;
    let p1 = s1 <= 1.0e-6 || b.a <= 0.0;
    if p0 && !p1 {
        h0 = h1;
    } else if p1 && !p0 {
        h1 = h0;
    }
    let (h0, h1) = if p0 && p1 {
        (0.0, 0.0)
    } else {
        adjust_hue(h0, h1, arc)
    };
    let (r, g, b) = hsl_to_srgb(
        h0 + (h1 - h0) * t,
        s0 * left + s1 * right,
        l0 * left + l1 * right,
    );
    Color::new(r, g, b, alpha)
}
