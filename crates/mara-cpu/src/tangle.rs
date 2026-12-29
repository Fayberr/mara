//! Coverage by sampling, for outlines too tangled to integrate exactly. Each
//! pixel row is cut by sample lines; along a line the coverage is exact.

use crate::coverage::{Edge, filled};
use mara_scene::FillRule;

/// Sample lines per pixel row. A level edge is off by at most half of one.
const SAMPLES: usize = 16;

/// `edges` are sorted by their top and do not include level ones. The cost
/// grows with rows times edges, whatever the edges do to each other.
pub(crate) fn sample(edges: &[Edge], rule: FillRule, width: usize, height: usize) -> Vec<u8> {
    let mut alpha = vec![0_u8; width * height];
    let mut row = vec![0.0_f32; width];
    let mut active: Vec<Edge> = Vec::new();
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    let mut next = 0;
    for (py, out) in alpha.chunks_exact_mut(width.max(1)).enumerate() {
        row.fill(0.0);
        for sample in 0..SAMPLES {
            let y = py as f64 + (sample as f64 + 0.5) / SAMPLES as f64;
            while next < edges.len() && edges[next].from.1 <= y {
                active.push(edges[next]);
                next += 1;
            }
            active.retain(|e| e.to.1 > y);
            crossings.clear();
            crossings.extend(active.iter().map(|e| (e.x(y), e.winding)));
            crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let (mut winding, mut from) = (0, 0.0);
            for &(x, turn) in &crossings {
                let was = filled(winding, rule);
                winding += turn;
                match (was, filled(winding, rule)) {
                    (false, true) => from = x,
                    (true, false) => add_span(&mut row, from, x),
                    _ => {}
                }
            }
            if filled(winding, rule) {
                add_span(&mut row, from, width as f64);
            }
        }
        for (out, sum) in out.iter_mut().zip(&row) {
            *out = (sum * (255.0 / SAMPLES as f32) + 0.5) as u8;
        }
    }
    alpha
}

/// Adds the part of each pixel between `from` and `to`.
fn add_span(row: &mut [f32], from: f64, to: f64) {
    let width = row.len() as f64;
    let (from, to) = (from.clamp(0.0, width), to.clamp(0.0, width));
    if to <= from {
        return;
    }
    let (first, last) = (from as usize, to as usize);
    if first == last {
        row[first] += (to - from) as f32;
        return;
    }
    row[first] += ((first + 1) as f64 - from) as f32;
    row[first + 1..last].iter_mut().for_each(|v| *v += 1.0);
    if last < row.len() {
        row[last] += (to - last as f64) as f32;
    }
}

#[cfg(test)]
mod tests {
    use crate::coverage::{rasterize, test_edges};
    use mara_scene::{FillRule, Path};
    use mara_types::{Affine, IntRect, Point};

    /// A star polygon crosses itself, so it takes the sweep; sampling it has
    /// to give the same picture.
    #[test]
    fn sampling_matches_the_exact_sweep() {
        let mut path = Path::new();
        for i in 0..31_u32 {
            let angle = (i * 13 % 31) as f32 * std::f32::consts::TAU / 31.0;
            let at = Point::new(40.0 + 37.3 * angle.cos(), 40.0 + 37.3 * angle.sin());
            if i == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        path.close();
        let area = IntRect {
            x: 0,
            y: 0,
            width: 80,
            height: 80,
        };
        for rule in [FillRule::NonZero, FillRule::EvenOdd] {
            let exact = rasterize(&path, rule, Affine::IDENTITY, area).expect("exact");
            let sampled = super::sample(&test_edges(&path, area), rule, 80, 80);
            let off = exact.iter().zip(&sampled).map(|(a, b)| a.abs_diff(*b));
            let (worst, sum) = off.fold((0, 0_u64), |(w, s), d| (w.max(d), s + u64::from(d)));
            assert!(worst <= 8, "worst {worst}");
            assert!(sum / 6400 < 1, "mean {}", sum as f64 / 6400.0);
        }
    }
}
