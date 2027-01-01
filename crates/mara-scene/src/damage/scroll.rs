//! Finding content that moved by whole pixels, such as a scrolled list, so a
//! renderer can copy those pixels instead of painting them again.
//!
//! The rule it proves: inside the area that is copied, the new frame equals the
//! old one shifted, except where it says to repaint. A pixel is left to the
//! copy only if every operation that reaches it is the same drawing moved by
//! exactly the distance, or a single color that covers both places. Everything
//! else is repainted where it is now and where the copy would have put it.

use super::bounds::Bounds;
use super::region::Region;
use super::update::{Move, Update, around};
use super::{Damage, Frame, Kind};
use std::cmp::Ordering;

/// Smallest area worth moving.
const MIN_AREA: f64 = 64.0 * 64.0;
/// Scrolled layers tried per frame, largest first.
const CANDIDATES: usize = 3;
/// Operations asked how far they moved.
const SAMPLES: usize = 64;
/// Copying pixels is cheaper than rasterizing them. Reserve one fifth of
/// their raster cost for the copy, matching the old 80% repaint threshold.
const COPY_COST: f64 = 0.2;
/// No partner.
const NONE: usize = usize::MAX;

/// Buffers kept from frame to frame, so that scrolling allocates nothing.
#[derive(Debug, Default)]
pub(super) struct Scratch {
    /// Layers whose headers matched, as `(old, new)` pushes.
    pub(super) pairs: Vec<(usize, usize)>,
    /// The old partner of each new record.
    partner: Vec<usize>,
    /// Whether each old record has a partner.
    used: Vec<bool>,
    /// Old records by content hash.
    index: Vec<(u64, usize)>,
    votes: Vec<([f64; 2], u32)>,
    /// Edges of static backgrounds, which the copy gets wrong.
    fringe: Vec<Bounds>,
    chain: Vec<(usize, usize)>,
    nested: Vec<(usize, usize)>,
}

impl Scratch {
    /// The move that explains this frame best, and what still has to be
    /// painted: `damage` outside the moved area plus the rest inside it.
    pub(super) fn find(
        &mut self,
        old: &Frame,
        new: &Frame,
        damage: &Region,
        plain: Damage,
        window: Bounds,
    ) -> Option<Update> {
        let area = |&(_, j): &(usize, usize)| match new.ops[j].kind {
            Kind::Push(id) => new.layer(id).solid.intersect(window).area(),
            _ => 0.0,
        };
        self.pairs.retain(|pair| {
            let &(i, j) = pair;
            let (Kind::Push(a), Kind::Push(b)) = (old.ops[i].kind, new.ops[j].kind) else {
                return false;
            };
            let (a, b) = (old.layer(a), new.layer(b));
            a.plain && b.plain && b.opaque && area(pair) >= MIN_AREA
        });
        self.pairs
            .sort_unstable_by(|a, b| area(b).total_cmp(&area(a)));
        let same = |a: usize, b: usize| match (new.ops[a].kind, new.ops[b].kind) {
            (Kind::Push(a), Kind::Push(b)) => {
                let (a, b) = (new.layer(a), new.layer(b));
                a.clip == b.clip && a.solid == b.solid
            }
            _ => false,
        };
        let mut tried = 0;
        for index in 0..self.pairs.len() {
            let (i, j) = self.pairs[index];
            // Clips of the same area come to the same result.
            if self.pairs[..index].iter().any(|&(_, other)| same(j, other)) {
                continue;
            }
            tried += 1;
            if tried > CANDIDATES {
                break;
            }
            if let Some((moved, repaint)) = self.attempt(old, new, (i, j), damage, window) {
                let damage = repaint.finish(window);
                let copy = Bounds::from_pixels(moved.area).area() * COPY_COST;
                if damage.painted_area(window) + copy < plain.painted_area(window) {
                    return Some(Update {
                        moved: Some(moved),
                        damage,
                    });
                }
            }
        }
        None
    }

    fn attempt(
        &mut self,
        old: &Frame,
        new: &Frame,
        (i, j): (usize, usize),
        damage: &Region,
        window: Bounds,
    ) -> Option<(Move, Region)> {
        if !old.matches(i, new, j) {
            return None;
        }
        let Kind::Push(layer) = new.ops[j].kind else {
            return None;
        };
        let region = new.layer(layer).clip.intersect(window);
        let mut interior = new.layer(layer).solid.intersect(region);

        // The layers around it must be the same in both frames, and only
        // blend what is inside them over what is below.
        self.chain.clear();
        self.chain.push((i, j));
        let (mut a, mut b) = (old.parent(i), new.parent(j));
        while a != NONE && b != NONE {
            let Kind::Push(layer) = new.ops[b].kind else {
                return None;
            };
            if !new.layer(layer).plain || !old.matches(a, new, b) {
                return None;
            }
            interior = interior.intersect(new.layer(layer).solid);
            self.chain.push((a, b));
            (a, b) = (old.parent(a), new.parent(b));
        }
        if a != NONE || b != NONE || interior.area() < MIN_AREA {
            return None;
        }
        self.chain.reverse();

        let by = self.distance(old, new, (i, j), interior)?;
        let dest = interior.intersect(interior.translate(by[0], by[1]));
        if dest.area() < interior.area() * 0.25 {
            return None;
        }
        let source = dest.translate(-by[0], -by[1]);

        self.match_all(old, new, by, (source, dest));
        let paint = self.leftover(old, new, by, (source, dest), region);

        let mut damage = outside(damage, region);
        for &rect in paint.bounds() {
            damage.add(rect);
        }
        new.widen_to_rims(&mut damage);
        let moved = Move {
            area: dest.to_pixels(),
            dx: by[0] as i32,
            dy: by[1] as i32,
            region: region.to_pixels(),
        };
        Some((moved, damage))
    }

    /// Asks a sample of the operations inside the layer how far they moved.
    fn distance(
        &mut self,
        old: &Frame,
        new: &Frame,
        (i, j): (usize, usize),
        within: Bounds,
    ) -> Option<[f64; 2]> {
        self.index.clear();
        for (index, record) in (i + 1..).zip(&old.ops[i + 1..old.mate(i)]) {
            if record.key.movable && !matches!(record.kind, Kind::Pop(_)) {
                self.index.push((record.key.hash, index));
            }
        }
        let position = |index: usize| old.ops[index].key.at();
        self.index.sort_unstable_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| position_order(position(a.1), position(b.1)))
        });
        self.votes.clear();
        let (width, height) = (within.right - within.left, within.bottom - within.top);
        let inside = new.mate(j) - j - 1;
        let step = inside.div_ceil(SAMPLES).max(1);
        for record in new.ops[j + 1..new.mate(j)].iter().step_by(step) {
            if !record.key.movable || matches!(record.kind, Kind::Pop(_)) {
                continue;
            }
            let hash = record.key.hash;
            let start = self.index.partition_point(|e| e.0 < hash);
            let end = start + self.index[start..].partition_point(|e| e.0 == hash);
            let matches = &self.index[start..end];
            let at = record.key.at();
            let split = matches.partition_point(|e| position_order(position(e.1), at).is_lt());
            if matches[split..]
                .iter()
                .take_while(|e| position(e.1) == at)
                .any(|&(_, other)| {
                    record
                        .key
                        .same_shape(&old.ops[other].key, &new.content, &old.content)
                })
            {
                // Repeated art can also match another row, but this drawing
                // already has a counterpart at its current position.
                continue;
            }
            // Sample near the drawing in both directions. Taking the first
            // matches in paint order favors the earliest repeated rows.
            for &(_, other) in matches[..split]
                .iter()
                .rev()
                .take(4)
                .chain(matches[split..].iter().take(4))
            {
                let before = &old.ops[other].key;
                let before_at = position(other);
                let by = [at[0] - before_at[0], at[1] - before_at[1]];
                let whole = by[0].fract() == 0.0 && by[1].fract() == 0.0;
                if !whole
                    || by == [0.0; 2]
                    || by[0].abs() >= width
                    || by[1].abs() >= height
                    || !record.key.same_shape(before, &new.content, &old.content)
                {
                    continue;
                }
                if let Some(vote) = self.votes.iter_mut().find(|v| v.0 == by) {
                    vote.1 += 1;
                } else if self.votes.len() < 32 {
                    self.votes.push((by, 1));
                }
            }
        }
        self.votes
            .iter()
            .max_by(|a, b| {
                let distance = |v: [f64; 2]| v[0].abs() + v[1].abs();
                a.1.cmp(&b.1)
                    .then_with(|| distance(b.0).total_cmp(&distance(a.0)))
            })
            .filter(|v| v.1 >= 2)
            .map(|v| v.0)
    }

    /// Pairs old and new records: along the chain of layers only single colors
    /// that cover both places, inside the scrolled layer what moved.
    fn match_all(&mut self, old: &Frame, new: &Frame, by: [f64; 2], areas: (Bounds, Bounds)) {
        self.partner.clear();
        self.partner.resize(new.ops.len(), NONE);
        self.used.clear();
        self.used.resize(old.ops.len(), false);
        self.fringe.clear();
        self.nested.clear();
        let (mut olds, mut news) = (0..old.ops.len(), 0..new.ops.len());
        for level in 0..self.chain.len() {
            let (a, b) = self.chain[level];
            self.align(old, new, olds.start..a, news.start..b, None, areas);
            let (after_a, after_b) = (old.next(a), new.next(b));
            self.align(old, new, after_a..olds.end, after_b..news.end, None, areas);
            self.partner[b] = a;
            self.used[a] = true;
            olds = a + 1..old.mate(a);
            news = b + 1..new.mate(b);
        }
        self.align(old, new, olds, news, Some(by), areas);
        while let Some((a, b)) = self.nested.pop() {
            let olds = a + 1..old.mate(a);
            let news = b + 1..new.mate(b);
            self.align(old, new, olds, news, Some(by), areas);
        }
    }

    /// Matches two lists of siblings, keeping their order.
    fn align(
        &mut self,
        old: &Frame,
        new: &Frame,
        olds: std::ops::Range<usize>,
        news: std::ops::Range<usize>,
        by: Option<[f64; 2]>,
        (source, dest): (Bounds, Bounds),
    ) {
        if olds.is_empty() || news.is_empty() {
            return;
        }
        self.index.clear();
        let mut index = olds.start;
        while index < olds.end {
            self.index.push((old.ops[index].key.hash, index));
            index = old.next(index);
        }
        self.index.sort_unstable();
        let mut last = None;
        let mut index = news.start;
        while index < news.end {
            let record = &new.ops[index];
            let start = self.index.partition_point(|e| {
                e.0 < record.key.hash || (e.0 == record.key.hash && Some(e.1) <= last)
            });
            // A static background: one color over both places, but for its
            // edges such as the rows of round corners.
            let both = source.union(dest);
            let backs = |record: &super::Record| {
                record.inside.solid().is_some() && record.bounds.get().contains(both)
            };
            let found = self.index[start..]
                .iter()
                .take_while(|e| e.0 == record.key.hash)
                .map(|e| e.1)
                .find(|&other| {
                    let before = &old.ops[other];
                    let moved = by.is_some_and(|by| {
                        record
                            .key
                            .moved_from(&before.key, by, &new.content, &old.content)
                    });
                    if moved {
                        return true;
                    }
                    if !old.matches(other, new, index) {
                        return false;
                    }
                    // An unmoved clip around moved content, such as the one
                    // raised elements are painted in: look inside it.
                    if let Kind::Push(id) = record.kind {
                        let layer = new.layer(id);
                        return layer.plain && layer.solid.contains(both);
                    }
                    let still = backs(record) && backs(before);
                    if still && let Some((solid, _)) = record.inside.solid() {
                        let drawn = record.bounds.get().to_pixels();
                        if let Some(solid) = solid.to_pixels().intersect(drawn) {
                            self.fringe
                                .extend(around(drawn, solid).map(Bounds::from_pixels));
                        } else {
                            return false;
                        }
                    }
                    still
                });
            if let Some(other) = found {
                last = Some(other);
                self.partner[index] = other;
                self.used[other] = true;
                if matches!(record.kind, Kind::Push(_)) {
                    self.nested.push((other, index));
                }
            }
            index = new.next(index);
        }
    }

    /// What the copy does not get right inside `region`.
    fn leftover(
        &self,
        old: &Frame,
        new: &Frame,
        by: [f64; 2],
        (source, dest): (Bounds, Bounds),
        region: Bounds,
    ) -> Region {
        let mut paint = Region::default();
        for strip in around(region.to_pixels(), dest.to_pixels()) {
            paint.add(Bounds::from_pixels(strip));
        }

        // Under an opaque color that covers both places nothing else shows.
        let (mut first_new, mut first_old) = (0, 0);
        for (index, &other) in self.partner.iter().enumerate() {
            if other == NONE {
                continue;
            }
            let covers = |frame: &Frame, at: usize, area: Bounds| {
                frame.ops[at]
                    .inside
                    .solid()
                    .is_some_and(|(solid, opaque)| opaque && solid.contains(area))
                    && frame.unfaded(at)
            };
            if covers(new, index, dest) && covers(old, other, source) {
                (first_new, first_old) = (index, other);
            }
        }

        // The fringe shows where it is, and the copy takes it along.
        for &edge in &self.fringe {
            paint.add(edge.intersect(region));
            paint.add(edge.translate(by[0], by[1]).intersect(region));
        }

        let shows = |paint: &mut Region, frame: &Frame, at: usize, shift: [f64; 2]| {
            let record = &frame.ops[at];
            let drawn = match record.kind {
                Kind::Draw => record.bounds.get(),
                // A group only blends; effects also paint by themselves.
                Kind::Push(layer) if !frame.layer(layer).plain => record.bounds.get(),
                Kind::Push(_) | Kind::Pop(_) => Bounds::EMPTY,
                #[cfg(feature = "effects")]
                Kind::Change(_) => record.bounds.get(),
            };
            let drawn = drawn.translate(shift[0], shift[1]).intersect(region);
            // A border leaves its inside alone: only the ring shows.
            let hole = record
                .inside
                .hole()
                .translate(shift[0], shift[1])
                .intersect(drawn);
            if hole.has_area() {
                for strip in around(drawn.to_pixels(), hole.to_pixels()) {
                    paint.add(Bounds::from_pixels(strip));
                }
            } else {
                paint.add(drawn);
            }
        };
        for (index, &partner) in self.partner.iter().enumerate().skip(first_new) {
            if partner == NONE {
                shows(&mut paint, new, index, [0.0; 2]);
            }
        }
        for (index, &used) in self.used.iter().enumerate().skip(first_old) {
            if !used {
                shows(&mut paint, old, index, by);
            }
        }
        paint.coalesce();
        paint
    }
}

fn position_order(a: [f64; 2], b: [f64; 2]) -> Ordering {
    // Both signs of zero denote the same position.
    let coordinate = |a: f64, b: f64| {
        if a == b {
            Ordering::Equal
        } else {
            a.total_cmp(&b)
        }
    };
    coordinate(a[0], b[0]).then_with(|| coordinate(a[1], b[1]))
}

/// `damage` without what lies in `region`.
fn outside(damage: &Region, region: Bounds) -> Region {
    let mut out = Region::default();
    let cut = region.to_pixels();
    for &rect in damage.bounds() {
        let rect = rect.round_out();
        let inside = rect.intersect(region);
        if !inside.has_area() {
            out.add(rect);
            continue;
        }
        for piece in around(
            rect.to_pixels(),
            inside.intersect(Bounds::from_pixels(cut)).to_pixels(),
        ) {
            out.add(Bounds::from_pixels(piece));
        }
    }
    out
}

impl Frame {
    /// Whether no layer around `at` is translucent.
    fn unfaded(&self, at: usize) -> bool {
        let mut parent = self.parent(at);
        while parent != NONE {
            let Kind::Push(layer) = self.ops[parent].kind else {
                return false;
            };
            if !self.layer(layer).plain || !self.layer(layer).opaque {
                return false;
            }
            parent = self.parent(parent);
        }
        true
    }
}
