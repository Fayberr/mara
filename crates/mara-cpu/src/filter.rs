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
            Filter::Matrix(matrix) => {
                // Neighbors are often equal, and dividing by alpha is slow.
                let (mut last, mut result) = (0, None);
                for dst in pixels.iter_mut() {
                    if *dst != last || result.is_none() {
                        last = *dst;
                        let [b, g, r, a] = last.to_le_bytes();
                        let [r, g, b, a] = matrix.apply([r, g, b, a]);
                        result = Some(u32::from_le_bytes([b, g, r, a]));
                    }
                    *dst = result.unwrap_or(*dst);
                }
            }
            filter => {
                let matrix = filter.rgb_rows();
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
