use mara_scene::{Damage, Move, Update};
use std::collections::VecDeque;

/// Maximum frame history kept for buffer-age tracking.
const DEFAULT_HISTORY_LEN: usize = 8;

/// Decision for how to render into and present a swapchain/software buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentPlan {
    /// Pixels to copy within the buffer before rendering, when content only moved.
    pub moved: Option<Move>,
    /// Area that must be rasterized into the backbuffer (includes missed frames for `age > 1`).
    pub render: Damage,
    /// Area passed to `present_with_damage` (relative to the last displayed frame).
    pub present: Damage,
    /// What this frame changed, recorded into the ring after a successful present.
    pub recorded: Update,
}

/// Tracks recent presented frames so a buffer of `age > 1` catches up on every frame it missed.
#[derive(Clone, Debug)]
pub struct DamageRing {
    history: VecDeque<Update>,
    capacity: usize,
}

impl Default for DamageRing {
    fn default() -> Self {
        Self::new(DEFAULT_HISTORY_LEN)
    }
}

impl DamageRing {
    /// Creates an empty damage ring storing up to `capacity` presented frames.
    pub fn new(capacity: usize) -> Self {
        Self {
            history: VecDeque::with_capacity(capacity),
            capacity: capacity.max(1),
        }
    }

    /// Clears recorded history, e.g. after a surface resize.
    pub fn clear(&mut self) {
        self.history.clear();
    }

    /// Number of presented frames currently tracked.
    pub fn len(&self) -> usize {
        self.history.len()
    }

    /// Returns true when no presented frames are recorded yet.
    pub fn is_empty(&self) -> bool {
        self.history.is_empty()
    }

    /// Computes what to copy, render and present for a buffer of the given `age`.
    /// `current` is what the new frame changed, as a [`Damage`] or an [`Update`].
    ///
    /// Returns `None` when the frame should be skipped completely (no new damage and not forced).
    /// When `age == 0`, the buffer contents are undefined and a full redraw is required.
    /// When `age > 1`, the last `age - 1` presented frames are composed with `current`.
    pub fn plan(
        &self,
        age: u8,
        current: impl Into<Update>,
        width: u32,
        height: u32,
        force_full: bool,
    ) -> Option<PresentPlan> {
        let current = current.into();
        if width == 0 || height == 0 {
            return None;
        }

        if !force_full && current.is_none() {
            return None;
        }

        if force_full {
            return Some(PresentPlan {
                moved: None,
                render: Damage::Full,
                present: Damage::Full,
                recorded: Update::repaint(Damage::Full),
            });
        }

        // Reject damage that lies completely outside the current buffer dimensions.
        let present = current.changed();
        if present.rects((width, height)).len() == 0 {
            return None;
        }

        let full = |present| {
            Some(PresentPlan {
                moved: None,
                render: Damage::Full,
                present,
                recorded: current,
            })
        };
        // age == 0 means the buffer is new/unspecified; render full, but record only what changed
        // relative to the previous displayed frame so another valid buffer does not over-repaint.
        if age == 0 {
            return full(Damage::Full);
        }

        let missed = (age as usize).saturating_sub(1);
        if missed > self.history.len() {
            return full(present);
        }

        let mut since = None::<Update>;
        for past in self.history.iter().skip(self.history.len() - missed) {
            since = Some(since.map_or(*past, |s| s.then(past)));
        }
        let plan = since.map_or(current, |s| s.then(&current));

        Some(PresentPlan {
            moved: plan.moved,
            render: plan.damage,
            present,
            recorded: current,
        })
    }

    pub(crate) fn plan_window(
        &self,
        age: u8,
        update: &Update,
        width: u32,
        height: u32,
        full: bool,
    ) -> Option<PresentPlan> {
        let mut plan = self.plan(age, update, width, height, full)?;
        // Age one guarantees the complete last submitted picture. An expose
        // must still restore the whole window, including pixels outside damage.
        if full && update.is_none() && age == 1 && !self.is_empty() {
            plan.render = Damage::None;
            plan.recorded = *update;
        }
        Some(plan)
    }

    /// Records what a frame that was just presented changed.
    /// Do not call when a frame was skipped.
    pub fn record(&mut self, update: impl Into<Update>) {
        if self.history.len() == self.capacity {
            self.history.pop_front();
        }
        self.history.push_back(update.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::IntRect;

    #[test]
    fn expose_restores_the_entire_window_and_only_repaints_if_needed() {
        let mut ring = DamageRing::default();
        ring.record(Damage::Full);
        let unchanged = Update::repaint(Damage::None);
        for (age, render) in [(0, Damage::Full), (1, Damage::None), (2, Damage::Full)] {
            let plan = ring
                .plan_window(age, &unchanged, 100, 100, true)
                .expect("expose needs a full submission");
            assert_eq!(plan.render, render);
            assert_eq!(plan.present, Damage::Full);
        }
        ring.clear();
        let plan = ring
            .plan_window(1, &unchanged, 100, 100, true)
            .expect("a new surface needs a full frame");
        assert_eq!(plan.render, Damage::Full);
    }

    #[test]
    fn skips_when_no_damage_and_not_forced() {
        let mut ring = DamageRing::new(4);
        assert_eq!(ring.plan(1, Damage::None, 800, 600, false), None);
        assert_eq!(ring.plan(2, Damage::None, 800, 600, false), None);
        assert_eq!(ring.plan(0, Damage::None, 800, 600, false), None);
        let forced = ring.plan(1, Damage::None, 800, 600, true).unwrap();
        assert_eq!(forced.render, Damage::Full);
        assert_eq!(forced.present, Damage::Full);
        ring.record(forced.recorded);
        assert_eq!(ring.len(), 1);
    }

    #[test]
    fn age_zero_renders_and_presents_full_but_records_current() {
        let ring = DamageRing::new(4);
        let d = Damage::from_rects([IntRect::new(10, 10, 20, 20)]);
        let plan = ring.plan(0, d, 100, 100, false).unwrap();
        assert_eq!(plan.render, Damage::Full);
        assert_eq!(plan.present, Damage::Full);
        assert_eq!(plan.recorded, Update::repaint(d));
    }

    #[test]
    fn double_and_triple_buffer_age_combines_missed_frames() {
        let mut ring = DamageRing::new(4);
        let a = IntRect::new(0, 0, 10, 10);
        let b = IntRect::new(20, 20, 10, 10);
        let c = IntRect::new(40, 40, 10, 10);
        ring.record(Damage::from_rects([a]));
        ring.record(Damage::from_rects([b]));

        let dc = Damage::from_rects([c]);

        // age 1: buffer already has frame with b; only paint c.
        let p1 = ring.plan(1, dc, 100, 100, false).unwrap();
        assert_eq!(p1.render, dc);
        assert_eq!(p1.present, dc);

        // age 2: buffer missed b, must paint b + c.
        let p2 = ring.plan(2, dc, 100, 100, false).unwrap();
        assert_eq!(sorted_rects(p2.render, (100, 100)), vec![b, c]);
        assert_eq!(p2.present, dc);

        // age 3: buffer missed a and b, must paint a + b + c.
        let p3 = ring.plan(3, dc, 100, 100, false).unwrap();
        assert_eq!(sorted_rects(p3.render, (100, 100)), vec![a, b, c]);
        assert_eq!(p3.present, dc);
    }

    fn sorted_rects(damage: Damage, size: (u32, u32)) -> Vec<IntRect> {
        let mut out: Vec<IntRect> = damage.rects(size).collect();
        out.sort_by_key(|r| (r.x, r.y, r.width, r.height));
        out
    }

    #[test]
    fn age_older_than_history_or_hitting_full_falls_back_to_full() {
        let mut ring = DamageRing::new(2);
        let a = Damage::from_rects([IntRect::new(0, 0, 10, 10)]);
        let b = Damage::from_rects([IntRect::new(20, 20, 10, 10)]);
        ring.record(Damage::Full);
        ring.record(a);

        // age 3 misses Full -> Full render, current present.
        let p = ring.plan(3, b, 100, 100, false).unwrap();
        assert_eq!(p.render, Damage::Full);
        assert_eq!(p.present, b);

        // age 5 exceeds history len 2 -> Full render.
        let p_old = ring.plan(5, b, 100, 100, false).unwrap();
        assert_eq!(p_old.render, Damage::Full);
    }

    #[test]
    fn empty_after_clipping_skips() {
        let ring = DamageRing::new(4);
        let off = Damage::from_rects([IntRect::new(200, 200, 10, 10)]);
        assert_eq!(ring.plan(1, off, 100, 100, false), None);
    }
}
