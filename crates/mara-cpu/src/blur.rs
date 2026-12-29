use crate::pixel::{Pixel, channels, lerp, pack};
use crate::storage::{Pool, View, area, point};
use mara_types::IntRect;

pub(crate) fn sigma(sigma: f32) -> f32 {
    if sigma.is_nan() {
        0.0
    } else {
        sigma.clamp(0.0, 4096.0)
    }
}

pub(crate) fn halo(sigma: f32) -> i32 {
    let sigma = self::sigma(sigma);
    if sigma == 0.0 {
        return 0;
    }
    let (near, far, _) = levels(sigma);
    let support = |step: i32| {
        let k = Kernel::new(reduced_sigma(sigma, step));
        3 * (k.radius + 1) * step + if step == 1 { 0 } else { step * 2 }
    };
    support(near).max(support(far))
}

fn levels(sigma: f32) -> (i32, i32, f32) {
    if sigma <= 4.0 {
        (1, 1, 0.0)
    } else if sigma < 6.0 {
        (1, 2, smooth((sigma - 4.0) / 2.0))
    } else if sigma < 7.0 {
        (2, 2, 0.0)
    } else if sigma < 8.0 {
        (2, 4, smooth(sigma - 7.0))
    } else {
        (4, 4, 0.0)
    }
}

fn reduced_sigma(sigma: f32, step: i32) -> f32 {
    if step == 1 {
        return sigma;
    }
    // Account for averaging the source and for the triangle reconstruction kernel.
    let step2 = (step * step) as f32;
    (sigma * sigma - (step2 - 1.0) / 12.0 - step2 / 6.0)
        .max(0.0)
        .sqrt()
        / step as f32
}

#[derive(Clone, Copy)]
struct Kernel {
    radius: i32,
    outer: f32,
    gain: f32,
}

impl Kernel {
    fn new(sigma: f32) -> Self {
        // Three identical, fractional-width boxes. Choosing the fractional
        // endpoints by variance keeps width continuous across integer radii.
        let variance = sigma * sigma / 3.0;
        let radius = ((1.0 + 12.0 * variance).sqrt() - 1.0) * 0.5;
        let n = radius.floor();
        let core = 2.0 * n + 1.0;
        let outer = ((variance * core - n * (n + 1.0) * core / 3.0)
            / (2.0 * ((n + 1.0).powi(2) - variance)))
            .clamp(0.0, 1.0);
        Self {
            radius: n as i32,
            outer,
            gain: (core + 2.0 * outer).recip(),
        }
    }

    #[inline]
    fn pixel(self, sum: [i32; 4], left: Pixel, right: Pixel) -> Pixel {
        let l = left.to_le_bytes();
        let r = right.to_le_bytes();
        u32::from_le_bytes(std::array::from_fn(|i| {
            ((sum[i] as f32 + self.outer * f32::from(u16::from(l[i]) + u16::from(r[i])))
                * self.gain
                + 0.5) as u8
        }))
    }
}

#[inline]
fn add(sum: &mut [i32; 4], p: Pixel, sign: i32) {
    for (acc, v) in sum.iter_mut().zip(p.to_le_bytes()) {
        *acc += sign * i32::from(v);
    }
}

#[inline]
fn shift(sum: &mut [i32; 4], out: Pixel, input: Pixel) {
    for ((acc, a), b) in sum
        .iter_mut()
        .zip(out.to_le_bytes())
        .zip(input.to_le_bytes())
    {
        *acc += i32::from(b) - i32::from(a);
    }
}

fn horizontal(input: &[Pixel], output: &mut [Pixel], width: usize, k: Kernel, clamp: bool) {
    let last = width as i32 - 1;
    let n = k.radius;
    for (src, dst) in input
        .chunks_exact(width)
        .zip(output.chunks_exact_mut(width))
    {
        let fetch = |x: i32| {
            if clamp {
                src[x.clamp(0, last) as usize]
            } else {
                src.get(x as usize).copied().unwrap_or(0)
            }
        };
        let mut sum = [0; 4];
        for x in -n..=n {
            add(&mut sum, fetch(x), 1);
        }
        let mut left = fetch(-n - 1);
        let mut right = fetch(n + 1);
        for (x, dst) in dst.iter_mut().enumerate() {
            let x = x as i32;
            *dst = k.pixel(sum, left, right);
            left = fetch(x - n);
            shift(&mut sum, left, right);
            right = fetch(x + n + 2);
        }
    }
}

fn vertical(input: &[Pixel], output: &mut [Pixel], width: usize, k: Kernel, clamp: bool) {
    // A block of column accumulators stays in L1, and each tap reads a
    // contiguous span. The column updates have independent lanes.
    const BLOCK: usize = 64;
    let last = (input.len() / width) as i32 - 1;
    let n = k.radius;
    for base in (0..width).step_by(BLOCK) {
        let len = (width - base).min(BLOCK);
        let zeros = [0; BLOCK];
        let fetch = |y: i32| -> &[Pixel] {
            if clamp || (0..=last).contains(&y) {
                let start = y.clamp(0, last) as usize * width + base;
                &input[start..start + len]
            } else {
                &zeros[..len]
            }
        };
        let mut sums = [[0; 4]; BLOCK];
        let sums = &mut sums[..len];
        for y in -n..=n {
            for (sum, p) in sums.iter_mut().zip(fetch(y)) {
                add(sum, *p, 1);
            }
        }
        for y in 0..=last {
            let start = y as usize * width + base;
            let left = fetch(y - n - 1);
            let right = fetch(y + n + 1);
            let outgoing = fetch(y - n);
            for ((((dst, sum), left), right), outgoing) in output[start..start + len]
                .iter_mut()
                .zip(sums.iter_mut())
                .zip(left)
                .zip(right)
                .zip(outgoing)
            {
                *dst = k.pixel(*sum, *left, *right);
                shift(sum, *outgoing, *right);
            }
        }
    }
}

fn boxes(pixels: &mut [Pixel], width: usize, sigma: f32, clamp: bool, pool: &mut Pool) {
    let k = Kernel::new(sigma);
    let mut scratch = pool.take(pixels.len());
    for _ in 0..3 {
        horizontal(pixels, &mut scratch, width, k, clamp);
        vertical(&scratch, pixels, width, k, clamp);
    }
    pool.give(scratch);
}

struct Reduced {
    pixels: Vec<Pixel>,
    rect: IntRect,
    step: i32,
}

impl Reduced {
    fn new(source: View<'_>, step: i32, sigma: f32, clamp: bool, pool: &mut Pool) -> Self {
        let r = source.rect;
        let rect = IntRect::from_ltrb(
            r.x.div_euclid(step),
            r.y.div_euclid(step),
            r.right().saturating_add(step - 1).div_euclid(step),
            r.bottom().saturating_add(step - 1).div_euclid(step),
        );
        let mut pixels = pool.take(area(rect));
        if step == 4 && r.x % 4 == 0 && r.y % 4 == 0 && r.width % 4 == 0 && r.height % 4 == 0 {
            for (j, row) in pixels.chunks_exact_mut(rect.width as usize).enumerate() {
                let y = r.y + j as i32 * 4;
                let [a, b, c, d] = std::array::from_fn(|i| {
                    source.row(r.x, y + i as i32, r.width).as_chunks::<4>().0
                });
                for ((((dst, a), b), c), d) in row.iter_mut().zip(a).zip(b).zip(c).zip(d) {
                    *dst = average_four_rows(a, b, c, d);
                }
            }
        } else {
            let shift = (step * step).trailing_zeros();
            let bias = (step * step / 2) as u64 * 0x0001_0001_0001_0001;
            for (j, row) in pixels.chunks_exact_mut(rect.width as usize).enumerate() {
                let y = (rect.y + j as i32) * step;
                for (i, dst) in row.iter_mut().enumerate() {
                    let x = (rect.x + i as i32) * step;
                    let mut sum = 0_u64;
                    for iy in y..y + step {
                        if x >= r.x && x + step <= r.right() && (r.y..r.bottom()).contains(&iy) {
                            for &value in source.row(x, iy, step) {
                                sum += widen(value);
                            }
                        } else {
                            for ix in x..x + step {
                                sum += widen(if clamp {
                                    source.clamped(ix, iy)
                                } else {
                                    source.get(ix, iy)
                                });
                            }
                        }
                    }
                    *dst = narrow((sum + bias) >> shift);
                }
            }
        }
        boxes(
            &mut pixels,
            rect.width as usize,
            reduced_sigma(sigma, step),
            clamp,
            pool,
        );
        Self { pixels, rect, step }
    }

    fn view(&self) -> View<'_> {
        View {
            rect: self.rect,
            pixels: &self.pixels,
            stride: self.rect.width as usize,
        }
    }

    fn sample(&self, x: i32, y: i32, clamp: bool) -> [f32; 4] {
        let p = point(x, y);
        let scale = (self.step as f32).recip();
        self.view()
            .sample_channels(mara_types::Point::new(p.x * scale, p.y * scale), clamp)
    }

    fn restore(&self, rect: IntRect, pixels: &mut [Pixel], clamp: bool) {
        if self.step == 4 {
            self.restore_rows::<4>(rect, pixels, clamp);
        } else {
            self.restore_rows::<2>(rect, pixels, clamp);
        }
    }

    fn restore_rows<const STEP: usize>(&self, rect: IntRect, pixels: &mut [Pixel], clamp: bool) {
        // With step known to the compiler, each run between two reduced texels
        // has fixed weights and can be emitted without a phase branch per pixel.
        let n = 2 * STEP as i32;
        let shift = (n * n).trailing_zeros();
        let bias = (n * n / 2) as u64 * 0x0001_0001_0001_0001;
        let view = self.view();
        let axis = |p: i32| {
            let relative = 2_i64 * i64::from(p) + 1 - STEP as i64;
            (
                relative.div_euclid(i64::from(n)) as i32,
                relative.rem_euclid(i64::from(n)) as u64,
            )
        };
        let row_at = |y: i32| {
            let y = if clamp {
                y.clamp(view.rect.y, view.rect.bottom() - 1)
            } else {
                y
            };
            (view.rect.y..view.rect.bottom())
                .contains(&y)
                .then(|| view.row(view.rect.x, y, view.rect.width))
        };
        let (start, phase) = axis(rect.x);
        let prefix = if phase == 1 {
            0
        } else {
            STEP - (phase / 2) as usize
        };
        for (j, row) in pixels.chunks_exact_mut(rect.width as usize).enumerate() {
            let (y, fy) = axis(rect.y + j as i32);
            let top = row_at(y);
            let bottom = row_at(y + 1);
            let get = |row: Option<&[Pixel]>, x: i32| {
                row.map_or(0, |row| {
                    let x = if clamp {
                        x.clamp(view.rect.x, view.rect.right() - 1)
                    } else {
                        x
                    };
                    row.get((x - view.rect.x) as usize).copied().unwrap_or(0)
                })
            };
            let vertical = |x| widen(get(top, x)) * (n as u64 - fy) + widen(get(bottom, x)) * fy;
            let sample = |a, b, fx| narrow((a * (n as u64 - fx) + b * fx + bias) >> shift);
            let (head, rest) = row.split_at_mut(prefix.min(row.len()));
            let mut x = start;
            let mut a = vertical(x);
            if !head.is_empty() {
                let b = vertical(x + 1);
                for (k, pixel) in head.iter_mut().enumerate() {
                    *pixel = sample(a, b, phase + 2 * k as u64);
                }
                x += 1;
                a = b;
            }
            let (blocks, tail) = rest.as_chunks_mut::<STEP>();
            for block in blocks {
                x += 1;
                let b = vertical(x);
                *block = std::array::from_fn(|i| sample(a, b, 2 * i as u64 + 1));
                a = b;
            }
            if !tail.is_empty() {
                let b = vertical(x + 1);
                for (i, pixel) in tail.iter_mut().enumerate() {
                    *pixel = sample(a, b, 2 * i as u64 + 1);
                }
            }
        }
    }
}

#[inline]
fn average_four_rows(a: &[Pixel; 4], b: &[Pixel; 4], c: &[Pixel; 4], d: &[Pixel; 4]) -> Pixel {
    #[cfg(all(
        target_arch = "aarch64",
        target_endian = "little",
        target_feature = "neon"
    ))]
    {
        use std::arch::aarch64::*;
        // SAFETY: NEON is enabled and each source is 16 initialized bytes.
        unsafe {
            let pair = |r: &[Pixel; 4]| {
                let v = vld1q_u8(r.as_ptr().cast());
                vaddl_u8(vget_low_u8(v), vget_high_u8(v))
            };
            let sum = vaddq_u16(vaddq_u16(pair(a), pair(b)), vaddq_u16(pair(c), pair(d)));
            let sum = vadd_u16(vget_low_u16(sum), vget_high_u16(sum));
            let out = vrshrn_n_u16::<4>(vcombine_u16(sum, sum));
            vget_lane_u32::<0>(vreinterpret_u32_u8(out))
        }
    }
    #[cfg(not(all(
        target_arch = "aarch64",
        target_endian = "little",
        target_feature = "neon"
    )))]
    {
        let sum: u64 = [a, b, c, d].into_iter().flatten().copied().map(widen).sum();
        narrow((sum + 8 * 0x0001_0001_0001_0001) >> 4)
    }
}

// Four independent 16-bit lanes. The largest filter weight sum here is
// 64, so multiplying and adding bytes cannot carry into a neighboring lane.
#[inline]
fn widen(pixel: Pixel) -> u64 {
    let v = u64::from(pixel);
    (v & 0x0000_00ff)
        | ((v & 0x0000_ff00) << 8)
        | ((v & 0x00ff_0000) << 16)
        | ((v & 0xff00_0000) << 24)
}

#[inline]
fn narrow(pixel: u64) -> Pixel {
    ((pixel & 0x0000_0000_0000_00ff)
        | ((pixel & 0x0000_0000_00ff_0000) >> 8)
        | ((pixel & 0x0000_00ff_0000_0000) >> 16)
        | ((pixel & 0x00ff_0000_0000_0000) >> 24)) as Pixel
}

pub(crate) fn blur(rect: IntRect, pixels: &mut [Pixel], sigma: f32, clamp: bool, pool: &mut Pool) {
    let sigma = self::sigma(sigma);
    if sigma == 0.0 || rect.is_empty() {
        return;
    }
    let source = View {
        rect,
        pixels,
        stride: rect.width as usize,
    };
    let (near_step, far_step, mix) = levels(sigma);
    let far = (far_step != near_step).then(|| Reduced::new(source, far_step, sigma, clamp, pool));
    if near_step == 1 {
        boxes(pixels, rect.width as usize, sigma, clamp, pool);
    } else {
        let near = Reduced::new(source, near_step, sigma, clamp, pool);
        near.restore(rect, pixels, clamp);
        pool.give(near.pixels);
    }
    if let Some(far) = far {
        for (j, row) in pixels.chunks_exact_mut(rect.width as usize).enumerate() {
            let y = rect.y + j as i32;
            for (i, dst) in row.iter_mut().enumerate() {
                let x = rect.x + i as i32;
                *dst = pack(lerp(channels(*dst), far.sample(x, y, clamp), mix));
            }
        }
        pool.give(far.pixels);
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}
