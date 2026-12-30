//! Row heights of a virtual list, with fast sums. Unmeasured rows count at the
//! estimate.

use rustc_hash::{FxHashMap, FxHashSet};

/// The row being read and where it sits, kept across changes so that it does not
/// move.
#[derive(Clone, Debug)]
pub(crate) struct Anchor {
    /// That row and the ones after it, in case it is removed.
    ids: Vec<u64>,
    /// Its top edge relative to the top of the view, below which the list's
    /// top padding scrolls.
    at: f64,
    /// That padding when this was taken, so that the offset only follows rows.
    padding: f64,
}

/// How many following rows stand in for a removed anchor.
const SPARES: usize = 32;

/// Sums of heights are this far off at most.
const SLACK: f64 = 0.01;

#[derive(Debug, Default)]
pub(crate) struct Heights {
    estimate: f32,
    ids: Vec<u64>,
    height: Vec<f32>,
    /// A Fenwick tree over `height`, in f64 so that a million rows stay exact.
    sums: Vec<f64>,
    measured: FxHashMap<u64, f32>,
}

impl Heights {
    pub fn new(estimate: f32) -> Self {
        Self {
            estimate: estimate.max(1.0),
            ..Self::default()
        }
    }

    pub fn estimate(&self) -> f32 {
        self.estimate
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn id(&self, index: usize) -> Option<u64> {
        self.ids.get(index).copied()
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.ids.iter().position(|&i| i == id)
    }

    /// Replaces the rows. Heights already measured are kept by id.
    pub fn set_rows(&mut self, ids: Vec<u64>) {
        if self.measured.len() > ids.len() / 2 {
            let alive: FxHashSet<u64> = ids.iter().copied().collect();
            self.measured.retain(|id, _| alive.contains(id));
        }
        self.height = ids
            .iter()
            .map(|id| self.measured.get(id).copied().unwrap_or(self.estimate))
            .collect();
        self.ids = ids;
        let n = self.ids.len();
        self.sums = vec![0.0; n + 1];
        for i in 1..=n {
            self.sums[i] += f64::from(self.height[i - 1]);
            let parent = i + (i.isolate_lowest_one());
            if parent <= n {
                let value = self.sums[i];
                self.sums[parent] += value;
            }
        }
    }

    /// Records the measured height of a row.
    pub fn set(&mut self, index: usize, height: f32) {
        let Some(&id) = self.ids.get(index) else {
            return;
        };
        self.measured.insert(id, height);
        let change = f64::from(height) - f64::from(self.height[index]);
        if change == 0.0 {
            return;
        }
        self.height[index] = height;
        let mut i = index + 1;
        while i < self.sums.len() {
            self.sums[i] += change;
            i += i.isolate_lowest_one();
        }
    }

    /// The top of a row: the height of everything before it.
    pub fn top(&self, index: usize) -> f64 {
        let mut i = index.min(self.len());
        let mut sum = 0.0;
        while i > 0 {
            sum += self.sums[i];
            i -= i.isolate_lowest_one();
        }
        sum
    }

    pub fn total(&self) -> f64 {
        self.top(self.len())
    }

    /// The row covering `y`, or the last one.
    pub fn index_at(&self, y: f64) -> usize {
        let n = self.len();
        let mut index = 0;
        let mut rest = y;
        let mut step = n.checked_ilog2().map_or(0, |bits| 1 << bits);
        while step > 0 {
            let next = index + step;
            if next <= n && self.sums[next] <= rest {
                index = next;
                rest -= self.sums[next];
            }
            step >>= 1;
        }
        index.min(n.saturating_sub(1))
    }

    /// The first row that shows whole in a view `view` tall at `scroll`, with
    /// `padding` above the rows in the scrolled content, or if none does, the
    /// one at the top. Holding a whole row lets one that is cut
    /// off above it grow without pushing what is read down.
    pub fn anchor(&self, scroll: f32, padding: f32, view: f32) -> Option<Anchor> {
        if self.ids.is_empty() {
            return None;
        }
        // The top of the view in the coordinates of the rows.
        let padding = f64::from(padding);
        let from = f64::from(scroll) - padding;
        let index = self.held(from, f64::from(view));
        let end = (index + SPARES).min(self.len());
        Some(Anchor {
            ids: self.ids[index..end].to_vec(),
            at: self.top(index) - from,
            padding,
        })
    }

    /// The index of the row an anchor holds in a view that starts at `from`.
    fn held(&self, from: f64, view: f64) -> usize {
        // At the very start the first row is held, even while it has no height.
        let whole = if from <= 0.0 {
            0
        } else {
            // The first that does not start above the view. Rows without a
            // height share their top with the next, which is the one to hold.
            let next = self.index_at(from - SLACK) + 1;
            self.index_at(self.top(next))
        };
        if whole < self.len() && self.top(whole + 1) <= from + view + SLACK {
            whole
        } else {
            self.index_at(from)
        }
    }

    /// The offset that puts the anchored row back where it was. With
    /// `resized`, the width of the list has changed: a row that got shorter than
    /// what had been scrolled past of it then keeps its last pixel in view.
    pub fn restore(&self, anchor: &Anchor, hint: usize, resized: bool) -> Option<f32> {
        // Usually it has hardly moved, so look near the hint first.
        let near = |id: u64| {
            let from = hint.saturating_sub(SPARES);
            let to = (hint + SPARES).min(self.len());
            (from..to)
                .find(|&i| self.ids[i] == id)
                .or_else(|| self.ids.iter().position(|&x| x == id))
        };
        let index = anchor.ids.iter().find_map(|&id| near(id))?;
        let mut at = anchor.at;
        if resized {
            at = at.max((1.0 - f64::from(self.height[index])).min(0.0));
        }
        Some((self.top(index) + anchor.padding - at) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(n: u64) -> Heights {
        let mut h = Heights::new(10.0);
        h.set_rows((0..n).collect());
        h
    }

    #[test]
    fn sums_and_lookup_follow_measured_heights() {
        let mut h = rows(100);
        assert_eq!((h.total(), h.top(7), h.index_at(75.0)), (1000.0, 70.0, 7));
        h.set(3, 50.0);
        assert_eq!((h.total(), h.top(7), h.index_at(75.0)), (1040.0, 110.0, 3));
        assert_eq!((h.index_at(-5.0), h.index_at(1.0e9)), (0, 99));
        for i in 0..100 {
            assert_eq!(h.index_at(h.top(i)), i, "row {i}");
        }
    }

    #[test]
    fn the_anchor_is_the_first_row_shown_whole_if_there_is_one() {
        let mut h = rows(20);
        // Row 1 starts 5 above the view, rows 2 and 3 fit into it.
        assert_eq!(h.held(15.0, 25.0), 2);
        assert_eq!(h.held(20.0, 25.0), 2);
        assert_eq!(h.held(15.0, 14.0), 1, "nothing fits");
        h.set(2, 0.0);
        assert_eq!(h.held(20.0, 25.0), 3, "not the one without a height");
        assert_eq!(h.held(0.0, 25.0), 0);
    }

    #[test]
    fn the_anchor_survives_prepends_and_its_own_removal() {
        let mut h = rows(20);
        h.set(5, 30.0);
        // Row 6 starts at 80, so it is 15 above the top of the view.
        let anchor = h.anchor(95.0, 0.0, 0.0).expect("rows");
        h.set_rows((100..110).chain(0..20).collect());
        assert_eq!(h.restore(&anchor, 0, false), Some(195.0));
        // Without row 7, the next one takes its place on screen.
        let anchor = h.anchor(195.0, 0.0, 0.0).expect("rows");
        let ids = (100..110).chain(0..20).filter(|&id| id != 7).collect();
        h.set_rows(ids);
        let back = h.restore(&anchor, 17, false).expect("a spare row");
        assert_eq!(f64::from(back), h.top(17) + 5.0);
    }
}
