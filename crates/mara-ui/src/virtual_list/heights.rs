//! Row heights of a virtual list, with fast sums. Unmeasured rows count at the
//! estimate.

use rustc_hash::{FxHashMap, FxHashSet};

/// The row being read and where it sits, kept across changes so that it does not
/// move.
#[derive(Clone, Debug)]
pub(crate) struct Anchor {
    /// That row and the ones after it, in case it is removed.
    ids: Vec<u64>,
    /// Its placed top edge relative to the top of the list (including border).
    wanted: f64,
    /// Border plus padding above the rows when this was taken.
    origin: f64,
}

/// How many following rows stand in for a removed anchor.
const SPARES: usize = 32;

/// Sums of heights are this far off at most.
const SLACK: f64 = 0.01;

/// Order changes from the row source. Assignments come after the splices,
/// so a moved row can take its measured height with it.
pub(crate) enum HeightEdit {
    Insert(usize),
    Remove(usize),
    Set(usize, u64),
    Forget(u64),
}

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
        self.ids.iter().position(|&row| row == id)
    }

    pub fn index_near(&self, id: u64, hint: usize) -> Option<usize> {
        if self.id(hint) == Some(id) {
            return Some(hint);
        }
        let from = hint.saturating_sub(SPARES);
        let to = hint.saturating_add(SPARES).min(self.len());
        (from..to)
            .find(|&index| self.ids[index] == id)
            .or_else(|| self.index_of(id))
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
        self.sums = Vec::with_capacity(self.ids.len() + 1);
        self.rebuild_from(0);
    }

    /// Keep Fenwick entries whose entire range precedes the first splice.
    /// The prefix entries feed into the new suffix just like its new leaves.
    fn rebuild_from(&mut self, from: usize) {
        let n = self.ids.len();
        self.sums.truncate(from + 1);
        self.sums.resize(n + 1, 0.0);
        let mut i = from;
        while i > 0 {
            let parent = i + i.isolate_lowest_one();
            if parent <= n {
                let value = self.sums[i];
                self.sums[parent] += value;
            }
            i -= i.isolate_lowest_one();
        }
        for i in from + 1..=n {
            self.sums[i] += f64::from(self.height[i - 1]);
            let parent = i + i.isolate_lowest_one();
            if parent <= n {
                let value = self.sums[i];
                self.sums[parent] += value;
            }
        }
    }

    pub fn edit(&mut self, edits: Vec<HeightEdit>) {
        let mut from: Option<usize> = None;
        for edit in edits {
            match edit {
                HeightEdit::Insert(index) => {
                    self.ids.insert(index, 0);
                    self.height.insert(index, self.estimate);
                    from = Some(from.map_or(index, |at| at.min(index)));
                }
                HeightEdit::Remove(index) => {
                    self.ids.remove(index);
                    self.height.remove(index);
                    from = Some(from.map_or(index, |at| at.min(index)));
                }
                HeightEdit::Set(index, id) => {
                    self.ids[index] = id;
                    let height = self.measured.get(&id).copied().unwrap_or(self.estimate);
                    if from.is_some_and(|from| index >= from) {
                        self.height[index] = height;
                    } else {
                        self.change_height(index, height);
                    }
                }
                HeightEdit::Forget(id) => {
                    self.measured.remove(&id);
                }
            }
        }
        if let Some(from) = from {
            self.rebuild_from(from);
        }
    }

    pub fn is_measured(&self, index: usize) -> bool {
        self.ids
            .get(index)
            .is_some_and(|id| self.measured.contains_key(id))
    }

    /// Records the measured height of a row. Returns whether it changed.
    pub fn set(&mut self, index: usize, height: f32) -> bool {
        let Some(&id) = self.ids.get(index) else {
            return false;
        };
        self.measured.insert(id, height);
        self.change_height(index, height)
    }

    fn change_height(&mut self, index: usize, height: f32) -> bool {
        let change = f64::from(height) - f64::from(self.height[index]);
        if change == 0.0 {
            return false;
        }
        self.height[index] = height;
        let mut i = index + 1;
        while i < self.sums.len() {
            self.sums[i] += change;
            i += i.isolate_lowest_one();
        }
        true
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
    pub fn anchor(
        &self,
        scroll: f32,
        border_top: f32,
        padding: f32,
        view: f32,
        scale: f32,
    ) -> Option<Anchor> {
        if self.ids.is_empty() {
            return None;
        }
        // The top of the view in the coordinates of the rows.
        let padding = f64::from(padding);
        let from = f64::from(scroll) - padding;
        let index = self.held(from, f64::from(view));
        let end = (index + SPARES).min(self.len());
        let origin = f64::from(border_top) + padding;
        let placed = f64::from(super::view::placed_top(self, index, origin as f32, scale));
        let wanted = super::view::snap_px(placed - f64::from(scroll), scale);
        Some(Anchor {
            ids: self.ids[index..end].to_vec(),
            wanted,
            origin,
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
    pub fn restore(
        &self,
        anchor: &Anchor,
        hint: usize,
        resized: bool,
        border_top: f32,
        scale: f32,
    ) -> Option<f32> {
        let index = anchor
            .ids
            .iter()
            .find_map(|&id| self.index_near(id, hint))?;
        let mut wanted = anchor.wanted;
        if resized {
            let border = f64::from(border_top);
            wanted = wanted.max((border + 1.0 - f64::from(self.height[index])).min(border));
        }
        let wanted = super::view::snap_px(wanted, scale);
        let placed = f64::from(super::view::placed_top(
            self,
            index,
            anchor.origin as f32,
            scale,
        ));
        Some((placed - wanted) as f32)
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
    fn splices_keep_the_same_height_sums_as_a_rebuild() {
        for start in 0..80 {
            let mut retained = rows(80);
            for index in 0..80 {
                retained.set(index, 20.25 + (index % 7) as f32);
            }
            let mut fresh = rows(80);
            fresh.measured = retained.measured.clone();
            let id = retained.id(start).expect("row");
            retained.edit(vec![
                HeightEdit::Remove(start),
                HeightEdit::Insert(76),
                HeightEdit::Set(76, id),
                HeightEdit::Insert(80),
                HeightEdit::Set(80, 90),
            ]);
            fresh.set_rows(retained.ids.clone());
            assert_eq!(retained.height, fresh.height);
            for at in 0..=retained.len() {
                assert_eq!(retained.top(at), fresh.top(at), "edit {start}, top {at}");
            }
        }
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
        let anchor = h.anchor(95.0, 0.0, 0.0, 0.0, 1.0).expect("rows");
        h.set_rows((100..110).chain(0..20).collect());
        assert_eq!(h.restore(&anchor, 0, false, 0.0, 1.0), Some(195.0));
        // Without row 7, the next one takes its place on screen.
        let anchor = h.anchor(195.0, 0.0, 0.0, 0.0, 1.0).expect("rows");
        let ids = (100..110).chain(0..20).filter(|&id| id != 7).collect();
        h.set_rows(ids);
        let back = h
            .restore(&anchor, 17, false, 0.0, 1.0)
            .expect("a spare row");
        assert_eq!(f64::from(back), h.top(17) + 5.0);
    }

    #[test]
    fn repeated_anchor_corrections_do_not_drift_at_fractional_scales() {
        for scale in [1.0, 1.25, 1.5] {
            let mut h = rows(30);
            // Row 12 starts at 120.0 (placed ~124.4); scroll 118.0 puts row 11
            // partly above view so row 12 is the first whole row.
            let mut scroll = 118.0f32;
            let initial = h.anchor(scroll, 0.4, 4.0, 100.0, scale).expect("anchor");
            let wanted_px = (initial.wanted * f64::from(scale)).round();
            let row_id = initial.ids[0];
            assert_eq!(row_id, 12);
            for step in 0..1000u32 {
                let anchor = h.anchor(scroll, 0.4, 4.0, 100.0, scale).expect("anchor");
                assert_eq!(anchor.ids[0], row_id, "step {step} scale {scale}");
                // Change rows above the anchor by fractional heights every step.
                h.set(0, 10.0 + (step % 7) as f32 * 0.37);
                h.set(1, 10.0 + (step % 5) as f32 * 0.23);
                scroll = h.restore(&anchor, 12, false, 0.4, scale).expect("restored");
                let idx = h.index_of(row_id).expect("row");
                let placed = f64::from(super::super::view::placed_top(&h, idx, 4.4, scale));
                let screen_px = ((placed - f64::from(scroll)) * f64::from(scale)).round();
                assert_eq!(screen_px, wanted_px, "drift at step {step} scale {scale}");
            }
        }
    }
}
