mod bounds;
mod content;
mod region;
mod scroll;
mod update;

#[cfg(test)]
mod tests;

pub use region::{Damage, DamageRects};
pub use update::{Move, Update};

use self::bounds::{Bounds, Inside, LayerBounds, Packed, Rim, draw_bounds, inside};
use self::content::ContentKey;
use self::region::Region;
use crate::{Op, Scene};
use mara_types::Color;
use std::mem;
use std::ops::Range;

/// Remembers the preceding scene and calculates its invalidated device pixels.
/// Keep one tracker per window.
#[derive(Debug, Default)]
pub struct DamageTracker {
    previous: Frame,
    current: Frame,
    layers: Vec<usize>,
    compare: Vec<(Range<usize>, Range<usize>)>,
    scroll: scroll::Scratch,
}

impl DamageTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Updates the saved frame and computes damage relative to its predecessor.
    pub fn update(&mut self, scene: &Scene) -> Damage {
        self.step(scene, false).damage
    }

    /// Like [`update`](Self::update), but also recognizes content that moved
    /// by whole pixels, such as a scrolled list. A renderer that keeps the
    /// previous frame in its buffer copies those pixels first and then only
    /// repaints [`Update::damage`].
    ///
    /// ```
    /// use mara_scene::{DamageTracker, Scene};
    /// use mara_types::Color;
    /// let mut tracker = DamageTracker::new();
    /// let scene = Scene::new((100, 100), Color::WHITE);
    /// assert!(tracker.update_scrolling(&scene).moved.is_none());
    /// ```
    pub fn update_scrolling(&mut self, scene: &Scene) -> Update {
        self.step(scene, true)
    }

    fn step(&mut self, scene: &Scene, moves: bool) -> Update {
        self.current.capture(scene, &mut self.layers);
        let result = if self.current.surface != self.previous.surface
            || !self.current.valid
            || !self.previous.valid
        {
            Update::repaint(Damage::Full)
        } else if diff(
            &mut self.previous,
            &mut self.current,
            &mut self.compare,
            &mut self.scroll.pairs,
        ) {
            let window = Bounds::window(scene.size);
            let mut damage = Region::default();
            self.previous.propagate(&mut damage, window);
            self.current.propagate(&mut damage, window);
            let mut whole = damage;
            self.current.widen_to_rims(&mut whole);
            let plain = whole.finish(window);
            moves
                .then(|| {
                    self.scroll
                        .find(&self.previous, &self.current, &damage, plain, window)
                })
                .flatten()
                .unwrap_or_else(|| Update::repaint(plain))
        } else {
            Update::repaint(Damage::None)
        };
        // Warm both frame buffers together, so even the first repeated frame can
        // be compared without growing storage.
        self.previous.ops.reserve(
            self.current
                .ops
                .len()
                .saturating_sub(self.previous.ops.len()),
        );
        self.previous.layers.reserve(
            self.current
                .layers
                .len()
                .saturating_sub(self.previous.layers.len()),
        );
        self.previous.content.reserve(
            self.current
                .content
                .len()
                .saturating_sub(self.previous.content.len()),
        );
        self.compare.reserve(self.current.layers.len() + 1);
        mem::swap(&mut self.previous, &mut self.current);
        result
    }
}

#[derive(Debug, Default)]
struct Frame {
    surface: Option<((u32, u32), [u32; 4])>,
    valid: bool,
    ops: Vec<Record>,
    layers: Vec<LayerBounds>,
    content: Vec<u8>,
}

#[derive(Debug)]
struct Record {
    key: ContentKey,
    kind: Kind,
    /// The other end of a push and pop pair, itself for a drawing.
    mate: u32,
    /// The index of the enclosing push, or `u32::MAX`.
    parent: u32,
    /// What it may draw, cut to the enclosing layers.
    bounds: Packed,
    inside: Inside,
    changed: bool,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Draw,
    Push(u32),
    Pop(u32),
    /// Changes what is in the layer so far, and reads this far around each pixel.
    #[cfg(feature = "effects")]
    Change(i32),
}

impl Frame {
    fn capture(&mut self, scene: &Scene, open: &mut Vec<usize>) {
        let Color { r, g, b, a } = scene.clear;
        self.surface = Some((scene.size, [r, g, b, a].map(f32::to_bits)));
        self.valid = true;
        self.ops.clear();
        self.layers.clear();
        self.content.clear();
        self.ops.reserve(scene.ops().len());
        open.clear();

        for (index, op) in scene.ops().iter().enumerate() {
            let parent = open.last().copied().unwrap_or(usize::MAX);
            let clip = self.clip_of(parent);
            let (kind, mate, bounds) = match op {
                Op::PushLayer(layer) => {
                    let mut bounds = LayerBounds::new(layer);
                    // A projection moves what is inside, so only its own
                    // bounds apply to it, and only outside is it cut.
                    bounds.clip = if bounds.projected {
                        Bounds::ALL
                    } else {
                        bounds.clip.intersect(clip)
                    };
                    let layer_index = self.layers.len();
                    // Nothing shows outside the layers around it.
                    let output = bounds.output.intersect(clip);
                    self.layers.push(bounds);
                    open.push(index);
                    (Kind::Push(layer_index as u32), index, output)
                }
                Op::PopLayer => {
                    let Some(push) = open.pop() else {
                        self.valid = false;
                        return;
                    };
                    let start = &mut self.ops[push];
                    start.mate = index as u32;
                    let Kind::Push(layer_index) = start.kind else {
                        unreachable!("only layer pushes are stored in the open stack");
                    };
                    (Kind::Pop(layer_index), push, Bounds::EMPTY)
                }
                #[cfg(feature = "effects")]
                Op::Shader(shader) if bounds::layer_halo(shader).is_some() => {
                    let halo = bounds::layer_halo(shader).unwrap_or_default();
                    (Kind::Change(halo), index, clip)
                }
                op => (Kind::Draw, index, draw_bounds(op).intersect(clip)),
            };
            let key = ContentKey::write(op, &mut self.content);
            self.ops.push(Record {
                key,
                kind,
                mate: mate as u32,
                parent: u32::try_from(parent).unwrap_or(u32::MAX),
                bounds: Packed::new(bounds),
                inside: inside(op),
                changed: false,
            });
        }
        self.valid = open.is_empty();
    }

    /// What layers around `parent` cut their content to.
    fn clip_of(&self, parent: usize) -> Bounds {
        match self.ops.get(parent).map(|record| record.kind) {
            Some(Kind::Push(layer)) => self.layer(layer).clip,
            _ => Bounds::ALL,
        }
    }

    fn layer(&self, id: u32) -> LayerBounds {
        self.layers[id as usize]
    }

    /// The other end of the pair at `index`, itself for a drawing.
    fn mate(&self, index: usize) -> usize {
        self.ops[index].mate as usize
    }

    /// The index of the push around `index`, or `usize::MAX`.
    fn parent(&self, index: usize) -> usize {
        match self.ops[index].parent {
            u32::MAX => usize::MAX,
            parent => parent as usize,
        }
    }

    fn matches(&self, i: usize, other: &Self, j: usize) -> bool {
        self.ops[i]
            .key
            .matches(&other.ops[j].key, &self.content, &other.content)
    }

    fn next(&self, index: usize) -> usize {
        self.mate(index) + 1
    }

    fn last(&self, end: usize) -> usize {
        self.mate(end - 1)
    }

    /// Grows `damage` to whole rims where it reaches into one.
    fn widen_to_rims(&self, damage: &mut Region) {
        const TILE: f64 = 16.0;
        for layer in &self.layers {
            match layer.rim {
                Rim::None => {}
                Rim::Corners(corners) => {
                    for corner in corners {
                        if damage
                            .bounds()
                            .iter()
                            .any(|rect| rect.intersect(corner).has_area())
                        {
                            damage.add(corner);
                        }
                    }
                }
                Rim::Tiles(within) => {
                    let start = *damage;
                    for &rect in start.bounds() {
                        let part = rect.intersect(within);
                        if part.has_area() {
                            damage.add(part.to_grid(within, TILE));
                        }
                    }
                }
            }
        }
    }

    fn propagate(&mut self, damage: &mut Region, window: Bounds) {
        // Follow the paint-order dependency graph to its fixed point in one
        // sweep: earlier writes feed backdrop reads, children feed the pop,
        // and group writes feed subsequent layers. Never feed an effect its own
        // expanded output again. Keep the two frames' graphs independent.
        let mut seen = Region::default();
        let mut last_change = None;
        for (index, entry) in self.ops.iter_mut().enumerate() {
            if mem::take(&mut entry.changed) {
                last_change = Some(index);
                seen.add(entry.bounds.get());
            }
            match entry.kind {
                Kind::Draw => {}
                #[cfg(feature = "effects")]
                Kind::Change(halo) => {
                    let inputs = seen;
                    for rect in inputs.bounds() {
                        let affected = rect.outset(f64::from(halo)).intersect(entry.bounds.get());
                        if affected.has_area() {
                            seen.add(affected);
                        }
                    }
                }
                Kind::Push(id) => {
                    if let Some((sample, output)) = self.layers[id as usize].backdrop
                        && seen
                            .bounds()
                            .iter()
                            .any(|rect| rect.intersect(sample).has_area())
                    {
                        seen.add(output);
                    }
                }
                Kind::Pop(id) => {
                    let layer = self.layers[id as usize];
                    let dirty_child = last_change.is_some_and(|last| last >= entry.mate as usize);
                    let inputs = seen;
                    if layer.group_wide
                        && (dirty_child
                            || inputs
                                .bounds()
                                .iter()
                                .any(|rect| rect.intersect(layer.input).has_area()))
                    {
                        seen.add(layer.output);
                    }
                    if let Some(filters) = layer.filters {
                        for rect in inputs.bounds() {
                            let affected = rect.intersect(layer.input);
                            if affected.has_area() {
                                seen.add(
                                    filters.apply(affected).intersect(layer.output).round_out(),
                                );
                            }
                        }
                    }
                }
            }
        }
        for &rect in seen.bounds() {
            damage.add(rect.intersect(window).round_out());
        }
    }
}

/// Compares sibling lists. A layer with a matching header still needs its own
/// child diff; a changed header can invalidate the whole layer at once.
fn diff(
    old: &mut Frame,
    new: &mut Frame,
    todo: &mut Vec<(Range<usize>, Range<usize>)>,
    pairs: &mut Vec<(usize, usize)>,
) -> bool {
    todo.clear();
    pairs.clear();
    todo.push((0..old.ops.len(), 0..new.ops.len()));
    let mut dirty = false;
    while let Some((mut a, mut b)) = todo.pop() {
        while !a.is_empty() && !b.is_empty() && old.matches(a.start, new, b.start) {
            compare_children(old, a.start, new, b.start, todo, pairs);
            a.start = old.next(a.start);
            b.start = new.next(b.start);
        }
        while !a.is_empty() && !b.is_empty() {
            let (i, j) = (old.last(a.end), new.last(b.end));
            if !old.matches(i, new, j) {
                break;
            }
            compare_children(old, i, new, j, todo, pairs);
            (a.end, b.end) = (i, j);
        }
        while !a.is_empty() && !b.is_empty() {
            if old.matches(a.start, new, b.start) {
                compare_children(old, a.start, new, b.start, todo, pairs);
                a.start = old.next(a.start);
                b.start = new.next(b.start);
            } else {
                let (skip_old, skip_new) = find_anchor(old, &a, new, &b);
                dirty |= mark_changed(old, a.start..skip_old);
                dirty |= mark_changed(new, b.start..skip_new);
                (a.start, b.start) = (skip_old, skip_new);
            }
        }
        dirty |= mark_changed(old, a);
        dirty |= mark_changed(new, b);
    }
    dirty
}

fn compare_children(
    old: &Frame,
    i: usize,
    new: &Frame,
    j: usize,
    todo: &mut Vec<(Range<usize>, Range<usize>)>,
    pairs: &mut Vec<(usize, usize)>,
) {
    if matches!(old.ops[i].kind, Kind::Push(_)) {
        pairs.push((i, j));
        let a = i + 1..old.mate(i);
        let b = j + 1..new.mate(j);
        if !a.is_empty() || !b.is_empty() {
            todo.push((a, b));
        }
    }
}

fn find_anchor(old: &Frame, a: &Range<usize>, new: &Frame, b: &Range<usize>) -> (usize, usize) {
    const LOOKAHEAD: usize = 16;
    let (mut i, mut j) = (old.next(a.start), new.next(b.start));
    for _ in 0..LOOKAHEAD {
        if i < a.end {
            if old.matches(i, new, b.start) {
                return (i, b.start);
            }
            i = old.next(i);
        }
        if j < b.end {
            if old.matches(a.start, new, j) {
                return (a.start, j);
            }
            j = new.next(j);
        }
        if i >= a.end && j >= b.end {
            break;
        }
    }
    (old.next(a.start), new.next(b.start))
}

fn mark_changed(frame: &mut Frame, range: Range<usize>) -> bool {
    let mut index = range.start;
    while index < range.end {
        frame.ops[index].changed = true;
        index = frame.next(index);
    }
    !range.is_empty()
}
