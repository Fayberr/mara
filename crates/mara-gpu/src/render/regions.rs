//! Which rectangles of a damaged frame are drawn on their own.

use mara_types::IntRect;

use super::geom;

/// As many as the damage tracker reports. Each one walks the whole scene.
const MAX: usize = 8;

/// The pixels that may be drawn for nothing to save one more walk through the
/// scene. `examples/scroll_cost.rs` measures what a walk costs.
const WALK: u64 = 4096;

/// The parts of `damage` inside `viewport`, merged where drawing them together
/// is cheaper. The thin strips around a moved area must stay apart: their
/// common bounds are the whole area again.
pub(super) fn plan(damage: &[IntRect], viewport: IntRect) -> Vec<IntRect> {
    let mut regions = Vec::with_capacity(MAX + 1);
    for &rect in damage {
        let rect = geom::intersect(rect, viewport);
        if rect.is_empty() {
            continue;
        }
        regions.push(rect);
        if regions.len() > MAX {
            merge_cheapest(&mut regions, u64::MAX);
        }
    }
    while merge_cheapest(&mut regions, WALK) {}
    regions
}

/// Merges the two regions that add the fewest pixels, if at most `limit`.
fn merge_cheapest(regions: &mut Vec<IntRect>, limit: u64) -> bool {
    let mut best: Option<(u64, usize, usize)> = None;
    for (j, &b) in regions.iter().enumerate() {
        for (i, &a) in regions[..j].iter().enumerate() {
            let apart = geom::area(a) + geom::area(b);
            let added = geom::area(geom::union(a, b)).saturating_sub(apart);
            if best.is_none_or(|(least, ..)| added < least) {
                best = Some((added, i, j));
            }
        }
    }
    match best {
        Some((added, i, j)) if added <= limit => {
            let b = regions.swap_remove(j);
            regions[i] = geom::union(regions[i], b);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: IntRect = IntRect::new(0, 0, 1280, 800);

    fn painted(regions: &[IntRect]) -> u64 {
        regions.iter().map(|&r| geom::area(r)).sum()
    }

    #[test]
    fn strips_around_a_moved_area_stay_apart() {
        // A scrolled chat: new rows, both edges, a scroll bar, two buttons.
        let damage = [
            IntRect::new(296, 56, 736, 11),
            IntRect::new(296, 56, 2, 694),
            IntRect::new(1023, 694, 8, 56),
            IntRect::new(363, 406, 650, 26),
            IntRect::new(302, 741, 724, 9),
            IntRect::new(1030, 56, 2, 694),
            IntRect::new(296, 56, 230, 43),
            IntRect::new(986, 56, 46, 49),
        ];
        let regions = plan(&damage, WINDOW);
        assert!(painted(&regions) < 736 * 694 / 8, "{regions:?}");
        for d in damage {
            assert!(regions.iter().any(|&r| geom::intersect(r, d) == d));
        }
    }

    #[test]
    fn near_and_overlapping_changes_are_drawn_together() {
        let damage = [
            IntRect::new(10, 10, 20, 20),
            IntRect::new(40, 10, 20, 20),
            IntRect::new(15, 15, 30, 30),
        ];
        assert_eq!(plan(&damage, WINDOW), [IntRect::new(10, 10, 50, 35)]);
    }

    #[test]
    fn any_number_of_changes_is_covered_by_few_regions() {
        let damage: Vec<IntRect> = (0..100)
            .map(|i| IntRect::new(i * 397 % 1300 - 10, i * 211 % 820 - 10, 9, 9))
            .collect();
        let regions = plan(&damage, WINDOW);
        assert!(regions.len() <= MAX);
        for d in damage {
            let d = geom::intersect(d, WINDOW);
            assert!(d.is_empty() || regions.iter().any(|&r| geom::intersect(r, d) == d));
        }
    }
}
