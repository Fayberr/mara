/// Packs premultiplied BGRA8 channels numerically as `0xAARRGGBB`.
#[inline]
pub const fn pack_premul_bgra8(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Premultiplies one sRGB channel byte by alpha byte with exact rounding.
///
/// Exact match for `((c as f64 * a as f64) / 255.0).round() as u8` over all 0..=255 pairs.
#[inline]
pub const fn premul_u8(c: u8, a: u8) -> u8 {
    ((c as u32 * a as u32 + 127) / 255) as u8
}

/// Converts straight RGBA8 bytes into premultiplied BGRA8 `u32` pixels (`0xAARRGGBB`).
pub fn rgba8_to_premul_bgra8(rgba: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3];
        if a == 255 {
            out.push(pack_premul_bgra8(px[0], px[1], px[2], 255));
        } else if a == 0 {
            out.push(0);
        } else {
            out.push(pack_premul_bgra8(
                premul_u8(px[0], a),
                premul_u8(px[1], a),
                premul_u8(px[2], a),
                a,
            ));
        }
    }
    out
}

/// Converts opaque RGB8 bytes into premultiplied BGRA8 `u32` pixels (`0xFFRRGGBB`).
pub fn rgb8_to_premul_bgra8(rgb: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(rgb.len() / 3);
    for px in rgb.as_chunks::<3>().0 {
        out.push(pack_premul_bgra8(px[0], px[1], px[2], 255));
    }
    out
}

/// Converts opaque RGBA8 bytes into premultiplied BGRA8 `u32` pixels (`0xFFRRGGBB`).
pub fn opaque_rgba8_to_u32(rgba: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.as_chunks::<4>().0 {
        out.push(pack_premul_bgra8(px[0], px[1], px[2], 255));
    }
    out
}

/// Converts opaque BGRA8 bytes into premultiplied BGRA8 `u32` pixels (`0xFFRRGGBB`).
pub fn opaque_bgra8_to_u32(bgra: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(bgra.len() / 4);
    for px in bgra.as_chunks::<4>().0 {
        out.push(pack_premul_bgra8(px[2], px[1], px[0], 255));
    }
    out
}

/// Converts opaque Luma8 bytes into premultiplied BGRA8 `u32` pixels (`0xFFYYYYYY`).
pub fn gray8_to_premul_bgra8(gray: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(gray.len());
    for &y in gray {
        out.push(pack_premul_bgra8(y, y, y, 255));
    }
    out
}

/// Converts straight LumaA8 bytes into premultiplied BGRA8 `u32` pixels.
pub fn gray_alpha8_to_premul_bgra8(ga: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(ga.len() / 2);
    for px in ga.as_chunks::<2>().0 {
        let a = px[1];
        if a == 255 {
            out.push(pack_premul_bgra8(px[0], px[0], px[0], 255));
        } else if a == 0 {
            out.push(0);
        } else {
            let y = premul_u8(px[0], a);
            out.push(pack_premul_bgra8(y, y, y, a));
        }
    }
    out
}

/// Converts a 16-bit big-endian sample to 8-bit with exact rounding.
#[inline]
pub const fn sample_16_to_8(hi: u8, lo: u8) -> u8 {
    let v = u16::from_be_bytes([hi, lo]) as u32;
    ((v * 255 + 32_767) / 65_535) as u8
}

/// Computes an aspect-preserving size that fits inside `(max_w, max_h)` without upscaling.
pub fn fit_within(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (src_w.max(1), src_h.max(1));
    }
    if src_w <= max_w && src_h <= max_h {
        return (src_w, src_h);
    }
    let scale_w = f64::from(max_w) / f64::from(src_w);
    let scale_h = f64::from(max_h) / f64::from(src_h);
    let scale = scale_w.min(scale_h);
    let dst_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, max_w);
    let dst_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, max_h);
    (dst_w, dst_h)
}

/// Exact box/area downscale span along one axis.
#[derive(Clone, Copy)]
struct AreaSpan {
    start: usize,
    end: usize,
    /// Weight for the first sample (`start`).
    w_start: f32,
    /// Weight for the last sample (`end - 1`) when `end - start > 1`.
    w_end: f32,
    /// Inverse of the total span length (`dst / src`).
    inv_len: f32,
}

fn build_area_spans(src_len: usize, dst_len: usize) -> Vec<AreaSpan> {
    let scale = src_len as f64 / dst_len as f64;
    let inv_len = (1.0 / scale) as f32;
    let mut spans = Vec::with_capacity(dst_len);
    for d in 0..dst_len {
        let f0 = d as f64 * scale;
        let f1 = ((d + 1) as f64 * scale).min(src_len as f64);
        let start = (f0.floor() as usize).min(src_len - 1);
        let end = (f1.ceil() as usize).clamp(start + 1, src_len);
        if end - start == 1 {
            spans.push(AreaSpan {
                start,
                end,
                w_start: (f1 - f0) as f32,
                w_end: 0.0,
                inv_len,
            });
        } else {
            let w_start = ((start + 1) as f64 - f0).clamp(0.0, 1.0) as f32;
            let w_end = (f1 - (end - 1) as f64).clamp(0.0, 1.0) as f32;
            spans.push(AreaSpan {
                start,
                end,
                w_start,
                w_end,
                inv_len,
            });
        }
    }
    spans
}

/// Downscales premultiplied BGRA8 pixels using an exact separable box/area filter.
///
/// The input buffer must have exactly `src_w * src_h` pixels. If `dst_w >= src_w` and
/// `dst_h >= src_h`, the input is returned unchanged.
pub fn downscale_area_premul_bgra8(
    src: &[u32],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    opaque: bool,
) -> (Vec<u32>, u32, u32) {
    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return (src.to_vec(), src_w, src_h);
    }
    if dw >= sw && dh >= sh {
        return (src.to_vec(), src_w, src_h);
    }
    let out_w = dw.min(sw);
    let out_h = dh.min(sh);
    if sw.checked_mul(sh) != Some(src.len()) {
        return (src.to_vec(), src_w, src_h);
    }

    let mut out = vec![0u32; out_w * out_h];
    resample_area_premul_bgra8(src, (sw, sh), &mut out, (out_w, out_h), opaque);
    (out, out_w as u32, out_h as u32)
}

/// Area resampling into an already allocated, tightly packed destination.
pub(crate) fn resample_area_premul_bgra8(
    src: &[u32],
    (sw, sh): (usize, usize),
    out: &mut [u32],
    (out_w, out_h): (usize, usize),
    opaque: bool,
) {
    let x_spans = build_area_spans(sw, out_w);
    let y_spans = build_area_spans(sh, out_h);

    // Streaming vertical accumulator keeps peak scratch memory at O(out_w).
    let mut accum = vec![[0.0f32; 4]; out_w];

    for (dy, ys) in y_spans.iter().enumerate() {
        accum.fill([0.0; 4]);
        for sy in ys.start..ys.end {
            let wy = if ys.end - ys.start == 1 || sy == ys.start {
                ys.w_start
            } else if sy + 1 == ys.end {
                ys.w_end
            } else {
                1.0
            };
            let row = &src[sy * sw..(sy + 1) * sw];
            for (dx, xs) in x_spans.iter().enumerate() {
                let mut a_sum = 0.0f32;
                let mut r_sum = 0.0f32;
                let mut g_sum = 0.0f32;
                let mut b_sum = 0.0f32;
                if xs.end - xs.start == 1 {
                    let px = row[xs.start];
                    let w = xs.w_start;
                    a_sum = ((px >> 24) & 0xFF) as f32 * w;
                    r_sum = ((px >> 16) & 0xFF) as f32 * w;
                    g_sum = ((px >> 8) & 0xFF) as f32 * w;
                    b_sum = (px & 0xFF) as f32 * w;
                } else {
                    let first = row[xs.start];
                    let wf = xs.w_start;
                    a_sum += ((first >> 24) & 0xFF) as f32 * wf;
                    r_sum += ((first >> 16) & 0xFF) as f32 * wf;
                    g_sum += ((first >> 8) & 0xFF) as f32 * wf;
                    b_sum += (first & 0xFF) as f32 * wf;

                    for &px in &row[xs.start + 1..xs.end - 1] {
                        a_sum += ((px >> 24) & 0xFF) as f32;
                        r_sum += ((px >> 16) & 0xFF) as f32;
                        g_sum += ((px >> 8) & 0xFF) as f32;
                        b_sum += (px & 0xFF) as f32;
                    }

                    let last = row[xs.end - 1];
                    let wl = xs.w_end;
                    a_sum += ((last >> 24) & 0xFF) as f32 * wl;
                    r_sum += ((last >> 16) & 0xFF) as f32 * wl;
                    g_sum += ((last >> 8) & 0xFF) as f32 * wl;
                    b_sum += (last & 0xFF) as f32 * wl;
                }
                let scale = xs.inv_len * wy;
                let acc = &mut accum[dx];
                acc[0] += a_sum * scale;
                acc[1] += r_sum * scale;
                acc[2] += g_sum * scale;
                acc[3] += b_sum * scale;
            }
        }
        let inv_y = ys.inv_len;
        let out_row = &mut out[dy * out_w..(dy + 1) * out_w];
        if opaque {
            for (dst, acc) in out_row.iter_mut().zip(accum.iter()) {
                let r = (acc[1] * inv_y).round().clamp(0.0, 255.0) as u8;
                let g = (acc[2] * inv_y).round().clamp(0.0, 255.0) as u8;
                let b = (acc[3] * inv_y).round().clamp(0.0, 255.0) as u8;
                *dst = pack_premul_bgra8(r, g, b, 255);
            }
        } else {
            for (dst, acc) in out_row.iter_mut().zip(accum.iter()) {
                let a = (acc[0] * inv_y).round().clamp(0.0, 255.0) as u8;
                let af = f32::from(a);
                let r = (acc[1] * inv_y).round().clamp(0.0, af) as u8;
                let g = (acc[2] * inv_y).round().clamp(0.0, af) as u8;
                let b = (acc[3] * inv_y).round().clamp(0.0, af) as u8;
                *dst = pack_premul_bgra8(r, g, b, a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premul_u8_matches_exact_rounding_for_all_pairs() {
        for a in 0u8..=255 {
            for c in 0u8..=255 {
                let expected = ((f64::from(c) * f64::from(a)) / 255.0).round() as u8;
                assert_eq!(premul_u8(c, a), expected, "mismatch for c={c}, a={a}");
            }
        }
    }

    #[test]
    fn downscale_area_averages_premultiplied_alpha_without_dark_halos() {
        // 2x1: opaque red next to fully transparent black.
        let src = vec![
            pack_premul_bgra8(255, 0, 0, 255),
            pack_premul_bgra8(0, 0, 0, 0),
        ];
        let (out, w, h) = downscale_area_premul_bgra8(&src, 2, 1, 1, 1, false);
        assert_eq!((w, h), (1, 1));
        assert_eq!(out[0], pack_premul_bgra8(128, 0, 0, 128));
    }

    #[test]
    fn downscale_area_averages_2x2_opaque_block() {
        let src = vec![
            pack_premul_bgra8(0, 10, 20, 255),
            pack_premul_bgra8(100, 10, 20, 255),
            pack_premul_bgra8(200, 30, 60, 255),
            pack_premul_bgra8(255, 30, 60, 255),
        ];
        let (out, w, h) = downscale_area_premul_bgra8(&src, 2, 2, 1, 1, true);
        assert_eq!((w, h), (1, 1));
        assert_eq!(out[0], pack_premul_bgra8(139, 20, 40, 255));
    }

    #[test]
    fn fit_within_preserves_aspect_and_never_upscales() {
        assert_eq!(fit_within(400, 300, 800, 800), (400, 300));
        assert_eq!(fit_within(4000, 3000, 800, 800), (800, 600));
        assert_eq!(fit_within(3000, 4000, 800, 800), (600, 800));
        assert_eq!(fit_within(1000, 500, 400, 400), (400, 200));
    }
}
