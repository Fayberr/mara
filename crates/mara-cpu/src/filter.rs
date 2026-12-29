use crate::blur::{blur, halo};
use crate::pixel::{Pixel, over, scale};
use crate::storage::{Pool, View, area, point};
use mara_scene::Filter;
use mara_types::{IntRect, Point};

pub(crate) fn filter_halo(filters: &[Filter]) -> i32 {
    filters.iter().fold(0_i32, |total, filter| {
        let reach = match *filter {
            Filter::Blur(sigma) => halo(sigma),
            Filter::DropShadow { offset, blur, .. } => halo(blur)
                .saturating_add(offset.x.abs().max(offset.y.abs()).ceil() as i32)
                .saturating_add(1),
            _ => 0,
        };
        total.saturating_add(reach)
    })
}

pub(crate) fn filters(
    chain: &[Filter],
    rect: IntRect,
    pixels: &mut [Pixel],
    clamp: bool,
    pool: &mut Pool,
) {
    for filter in chain {
        match *filter {
            Filter::Blur(sigma) => blur(rect, pixels, sigma, clamp, pool),
            Filter::DropShadow {
                offset,
                blur: sigma,
                color,
            } => {
                let mut alpha = pool.take(area(rect));
                for (a, src) in alpha.iter_mut().zip(pixels.iter()) {
                    *a = *src & 0xff000000;
                }
                blur(rect, &mut alpha, sigma, false, pool);
                let shadow = View {
                    rect,
                    pixels: &alpha,
                    stride: rect.width as usize,
                };
                let color = color.to_premul_bgra8();
                let aligned = offset.x.fract() == 0.0 && offset.y.fract() == 0.0;
                for (j, row) in pixels.chunks_exact_mut(rect.width as usize).enumerate() {
                    let y = rect.y + j as i32;
                    for (i, dst) in row.iter_mut().enumerate() {
                        let x = rect.x + i as i32;
                        let p = if aligned {
                            shadow.get(
                                x.saturating_sub(offset.x as i32),
                                y.saturating_sub(offset.y as i32),
                            )
                        } else {
                            let p = point(x, y);
                            shadow.sample(Point::new(p.x - offset.x, p.y - offset.y), false)
                        };
                        *dst = over(*dst, scale(color, (p >> 24) as u8));
                    }
                }
                pool.give(alpha);
            }
            filter => {
                let matrix = matrix(filter);
                for dst in pixels.iter_mut() {
                    let [b, g, r, a] = dst.to_le_bytes().map(f32::from);
                    let apply = |[rr, gg, bb, aa]: [f32; 4]| {
                        ((rr * r + gg * g + bb * b + aa * a).clamp(0.0, a) + 0.5) as u8
                    };
                    *dst = u32::from_le_bytes([
                        apply(matrix[2]),
                        apply(matrix[1]),
                        apply(matrix[0]),
                        a as u8,
                    ]);
                }
            }
        }
    }
}

fn matrix(filter: Filter) -> [[f32; 4]; 3] {
    fn diagonal(scale: f32, bias: f32) -> [[f32; 4]; 3] {
        [
            [scale, 0.0, 0.0, bias],
            [0.0, scale, 0.0, bias],
            [0.0, 0.0, scale, bias],
        ]
    }
    fn saturation(t: f32, weights: [f32; 3]) -> [[f32; 4]; 3] {
        std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                if j == 3 {
                    0.0
                } else {
                    (1.0 - t) * weights[j] + if i == j { t } else { 0.0 }
                }
            })
        })
    }
    match filter {
        Filter::Brightness(t) => diagonal(t.max(0.0), 0.0),
        Filter::Contrast(t) => diagonal(t.max(0.0), (1.0 - t.max(0.0)) * 0.5),
        Filter::Saturate(t) => saturation(t.max(0.0), [0.213, 0.715, 0.072]),
        Filter::Grayscale(t) => saturation(1.0 - t.clamp(0.0, 1.0), [0.2126, 0.7152, 0.0722]),
        Filter::Invert(t) => {
            let t = t.clamp(0.0, 1.0);
            diagonal(1.0 - 2.0 * t, t)
        }
        Filter::HueRotate(theta) => {
            let (s, c) = theta.sin_cos();
            [
                [
                    0.213 + c * 0.787 - s * 0.213,
                    0.715 - c * 0.715 - s * 0.715,
                    0.072 - c * 0.072 + s * 0.928,
                    0.0,
                ],
                [
                    0.213 - c * 0.213 + s * 0.143,
                    0.715 + c * 0.285 + s * 0.140,
                    0.072 - c * 0.072 - s * 0.283,
                    0.0,
                ],
                [
                    0.213 - c * 0.213 - s * 0.787,
                    0.715 - c * 0.715 + s * 0.715,
                    0.072 + c * 0.928 + s * 0.072,
                    0.0,
                ],
            ]
        }
        _ => diagonal(1.0, 0.0),
    }
}
