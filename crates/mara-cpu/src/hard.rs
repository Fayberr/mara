//! Coverage without smoothing: a pixel is covered if its center is inside.

use crate::coverage::{Edge, filled};
use mara_scene::FillRule;

/// Each pixel is `255` or `0`. A center on a right or lower edge is inside, one on a left or
/// upper edge is not, so that shapes that share an edge never leave a gap or overlap. Browsers
/// take the same side.
pub(crate) fn sample(mut edges: Vec<Edge>, rule: FillRule, width: usize, height: usize) -> Vec<u8> {
    edges.retain(|e| e.winding != 0 && e.from.1 < height as f64 && e.to.1 > 0.0);
    edges.sort_unstable_by(|a, b| a.from.1.total_cmp(&b.from.1));
    let mut alpha = vec![0; width * height];
    let mut waiting = edges.iter().peekable();
    let mut active: Vec<&Edge> = Vec::new();
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for (y, row) in alpha.chunks_exact_mut(width.max(1)).enumerate() {
        let center = y as f64 + 0.5;
        while let Some(edge) = waiting.next_if(|e| e.from.1 < center) {
            active.push(edge);
        }
        active.retain(|e| e.to.1 >= center);
        crossings.clear();
        crossings.extend(active.iter().map(|e| {
            let along = (center - e.from.1) / (e.to.1 - e.from.1);
            (e.from.0 + (e.to.0 - e.from.0) * along, e.winding)
        }));
        crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0;
        for pair in crossings.windows(2) {
            let [(from, turn), (to, _)] = pair else {
                continue;
            };
            winding += turn;
            if filled(winding, rule) {
                // The first pixel whose center is right of the crossing.
                let at = |x: f64| (x + 0.5).floor().clamp(0.0, width as f64) as usize;
                if let Some(run) = row.get_mut(at(*from)..at(*to)) {
                    run.fill(255);
                }
            }
        }
    }
    alpha
}

#[cfg(test)]
mod tests {
    use crate::coverage::rasterize;
    use mara_scene::{FillRule, Path};
    use mara_types::{Affine, IntRect, Point, Rect};

    fn covered(mut path: Path, transform: Affine) -> Vec<u8> {
        path.set_hard_edges(true);
        let area = IntRect::new(0, 0, 20, 20);
        rasterize(&path, FillRule::NonZero, transform, area).expect("coverage")
    }

    #[test]
    fn a_pixel_is_covered_whole_or_not_at_all() {
        let disc = covered(Path::circle(Point::new(10.0, 10.0), 6.3), Affine::IDENTITY);
        for (i, &a) in disc.iter().enumerate() {
            let (x, y) = ((i % 20) as f32 + 0.5 - 10.0, (i / 20) as f32 + 0.5 - 10.0);
            let inside = x.hypot(y) < 6.3;
            assert_eq!(a, if inside { 255 } else { 0 }, "pixel {i}");
        }
    }

    #[test]
    fn shapes_that_share_an_edge_leave_no_gap_and_do_not_overlap() {
        let turn = Affine::translate(9.3, -2.1) * Affine::rotate(0.4);
        let left = covered(Path::rect(Rect::new(0.0, 0.0, 6.5, 18.0)), turn);
        let right = covered(Path::rect(Rect::new(6.5, 0.0, 6.5, 18.0)), turn);
        let both = covered(Path::rect(Rect::new(0.0, 0.0, 13.0, 18.0)), turn);
        let sum: Vec<u8> = left
            .iter()
            .zip(&right)
            .map(|(a, b)| a.wrapping_add(*b))
            .collect();
        assert_eq!(sum, both);
    }
}
