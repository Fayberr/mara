use crate::pixel::{Pixel, over, scale};

/// Source-over with the same /255 rounding as the scalar tail.
pub(crate) fn over_span(dst: &mut [Pixel], src: &[Pixel]) {
    over_span_here(dst, src);
}

/// [`over_span`] inside the caller. A patch row is a few pixels, so the call
/// would cost as much as the blend; left to the compiler, it depends on how the
/// crate happens to be split into units.
#[inline(always)]
pub(crate) fn over_span_here(dst: &mut [Pixel], src: &[Pixel]) {
    assert_eq!(dst.len(), src.len());
    let (dst, tail) = dst.as_chunks_mut::<4>();
    let (src, rest) = src.as_chunks::<4>();
    for (d, s) in dst.iter_mut().zip(src) {
        // SAFETY: both slices have four pixels and are disjoint. SSE2 and
        // Advanced SIMD are baseline features on the respective targets.
        unsafe { over_four(d, s) };
    }
    for (d, &s) in tail.iter_mut().zip(rest) {
        *d = over(s, *d);
    }
}

/// Writes `src` scaled by `alpha`, with the rounding of [`scale`].
pub(crate) fn scale_span(out: &mut [Pixel], src: &[Pixel], alpha: u8) {
    assert_eq!(out.len(), src.len());
    // Whole numbers of one width, which the compiler turns into vectors.
    for (out, &s) in out.iter_mut().zip(src) {
        *out = scale(s, alpha);
    }
}

#[cfg(all(
    target_arch = "aarch64",
    target_endian = "little",
    target_feature = "neon"
))]
#[inline]
unsafe fn over_four(dst: &mut [Pixel; 4], src: &[Pixel; 4]) {
    use std::arch::aarch64::*;
    // SAFETY: each load and store accesses exactly four initialized pixels.
    unsafe {
        let s = vld1q_u8(src.as_ptr().cast());
        let d = vld1q_u8(dst.as_ptr().cast());
        let spread = vld1q_u8([3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15].as_ptr());
        let inv = vmvnq_u8(vqtbl1q_u8(s, spread));
        let product = |a, b| {
            let v = vaddq_u16(vmull_u8(a, b), vdupq_n_u16(128));
            vshrn_n_u16::<8>(vaddq_u16(v, vshrq_n_u16::<8>(v)))
        };
        let lo = product(vget_low_u8(d), vget_low_u8(inv));
        let hi = product(vget_high_u8(d), vget_high_u8(inv));
        vst1q_u8(dst.as_mut_ptr().cast(), vaddq_u8(s, vcombine_u8(lo, hi)));
    }
}

#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
#[inline]
unsafe fn over_four(dst: &mut [Pixel; 4], src: &[Pixel; 4]) {
    use std::arch::x86_64::*;
    // SAFETY: each unaligned load and store accesses exactly four initialized pixels.
    unsafe {
        let s = _mm_loadu_si128(src.as_ptr().cast());
        let d = _mm_loadu_si128(dst.as_ptr().cast());
        let zero = _mm_setzero_si128();
        let product = |a, b| {
            let alpha = _mm_shufflehi_epi16::<255>(_mm_shufflelo_epi16::<255>(b));
            let inv = _mm_xor_si128(alpha, _mm_set1_epi16(255));
            let v = _mm_add_epi16(_mm_mullo_epi16(a, inv), _mm_set1_epi16(128));
            _mm_srli_epi16::<8>(_mm_add_epi16(v, _mm_srli_epi16::<8>(v)))
        };
        let lo = product(_mm_unpacklo_epi8(d, zero), _mm_unpacklo_epi8(s, zero));
        let hi = product(_mm_unpackhi_epi8(d, zero), _mm_unpackhi_epi8(s, zero));
        _mm_storeu_si128(
            dst.as_mut_ptr().cast(),
            _mm_add_epi8(s, _mm_packus_epi16(lo, hi)),
        );
    }
}

#[cfg(not(any(
    all(
        target_arch = "aarch64",
        target_endian = "little",
        target_feature = "neon"
    ),
    all(target_arch = "x86_64", target_feature = "sse2")
)))]
unsafe fn over_four(dst: &mut [Pixel; 4], src: &[Pixel; 4]) {
    for (d, &s) in dst.iter_mut().zip(src) {
        *d = over(s, *d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_blends_match_scalar_at_all_alphas_and_strides() {
        let mut state = 0x71ae_629du32;
        let mut random = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            state
        };
        for alpha in 0..=255 {
            let src: [Pixel; 13] = std::array::from_fn(|_| scale(random() | 0xff00_0000, alpha));
            let mut dst: [Pixel; 15] =
                std::array::from_fn(|_| scale(random() | 0xff00_0000, random() as u8));
            let mut expected = dst;
            for (d, &s) in expected[1..14].iter_mut().zip(&src) {
                *d = over(s, *d);
            }
            over_span(&mut dst[1..14], &src);
            assert_eq!(dst, expected);
            let mut scaled = [0; 13];
            scale_span(&mut scaled, &src, alpha);
            assert_eq!(scaled, src.map(|s| scale(s, alpha)));
        }
    }
}
