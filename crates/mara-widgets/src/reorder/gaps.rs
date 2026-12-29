//! The places between rows where a row could go.

use super::Mark;
use mara_types::Rect;
use std::collections::HashMap;
use std::hash::Hash;

/// The gaps around the rows that are mounted, top to bottom, that `allow`
/// accepts. A gap is named by the row below it, `None` below the last.
pub(super) fn between<K: Clone + Eq + Hash>(
    order: &[K],
    places: &HashMap<K, Rect>,
    allow: impl Fn(Option<&K>) -> bool,
) -> Vec<Mark<K>> {
    let mut out = Vec::new();
    let mut push = |before: Option<&K>, y: f32, row: &Rect| {
        if allow(before) {
            out.push(Mark {
                before: before.cloned(),
                y,
                x: row.x,
                width: row.width,
            });
        }
    };
    for (at, key) in order.iter().enumerate() {
        let Some(row) = places.get(key) else {
            continue;
        };
        let above = at.checked_sub(1).and_then(|i| places.get(&order[i]));
        // Halfway into the space between two rows.
        let top = above.map_or(row.y, |a| (a.bottom() + row.y) / 2.0);
        push(Some(key), top, row);
        let next = order.get(at + 1);
        if next.is_none_or(|n| !places.contains_key(n)) {
            push(next, row.bottom(), row);
        }
    }
    out
}

/// The nearest gap strictly above or below `y`.
pub(super) fn next<K: Clone>(gaps: &[Mark<K>], y: f32, down: bool) -> Option<Mark<K>> {
    let past = |g: &&Mark<K>| if down { g.y > y + 0.5 } else { g.y < y - 0.5 };
    gaps.iter()
        .filter(past)
        .min_by(|a, b| (a.y - y).abs().total_cmp(&(b.y - y).abs()))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> (Vec<u32>, HashMap<u32, Rect>) {
        let order = vec![1, 2, 3, 4];
        // Row 4 is not mounted; rows 2 and 3 have a space between them.
        let places = [(1, 0.0), (2, 30.0), (3, 70.0)]
            .map(|(k, y)| (k, Rect::new(0.0, y, 100.0, 30.0)))
            .into();
        (order, places)
    }

    #[test]
    fn every_mounted_row_has_a_gap_above_and_the_last_one_below() {
        let (order, places) = rows();
        let gaps = between(&order, &places, |_| true);
        let found: Vec<_> = gaps.iter().map(|g| (g.before, g.y)).collect();
        assert_eq!(
            found,
            [
                (Some(1), 0.0),
                (Some(2), 30.0),
                (Some(3), 65.0),
                (Some(4), 100.0)
            ]
        );
    }

    #[test]
    fn the_end_of_the_list_is_a_gap_with_nothing_after_it() {
        let (mut order, places) = rows();
        order.pop();
        let gaps = between(&order, &places, |_| true);
        assert_eq!(gaps.last().map(|g| (g.before, g.y)), Some((None, 100.0)));
    }

    #[test]
    fn refused_gaps_are_left_out_and_steps_skip_over_them() {
        let (order, places) = rows();
        let gaps = between(&order, &places, |before| before != Some(&3));
        assert_eq!(next(&gaps, 30.0, true).and_then(|g| g.before), Some(4));
        assert_eq!(next(&gaps, 30.0, false).and_then(|g| g.before), Some(1));
        assert_eq!(next(&gaps, 100.0, true), None);
    }
}
