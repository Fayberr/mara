//! Elements that take the place of others, and those that glide to a new one.
//!
//! Only elements that asked for it are listed. Painting notes where each of them was drawn and
//! which operations were its picture. Before the next painting the old ones that are gone are
//! matched with new ones of the same name, and the picture is taken out of the last scene.

use super::{NodeId, NodeKind, Tree};
use crate::anim::{Ghost, Morph, NodeAnim, Origin, Pose, Start, Timing};
use crate::element::BoxLayout;
use crate::style::{Computed, ImageFit, Look, PaintStyle};
use crate::text::{RichText, SharedText, TextAlign, TextStyle, TextSystem};
use mara_scene::{Image, ImageId, Op};
use mara_types::{Affine, Point, Rect, SharedStr, Size};
use rustc_hash::{FxHashMap, FxHashSet};
use std::any::Any;
use std::ops::Range;
use std::time::Instant;

/// Pictures taken from a movement that was itself interrupted, and so on. Past this the oldest
/// are let go of, which have all but faded by then.
const DEPTH: u8 = 3;

/// What painting tells about a listed element. The ranges are in the operations of the scene.
#[derive(Clone, Debug)]
pub(crate) struct Seen {
    pub pose: Pose,
    /// Where the content starts that is scaled, in the box.
    pub anchor: Point,
    /// Everything of the element, with its own layer.
    pub all: Range<usize>,
    /// From its own background on.
    pub chrome: usize,
    pub content: Range<usize>,
    /// The background, where it is drawn inside the clip of the content.
    pub skip: Option<usize>,
    /// The new content alone while an old picture fades on it.
    pub plain: Option<Range<usize>>,
    /// What the content covers, in logical pixels of the window.
    pub area: Rect,
}

#[derive(Default)]
struct Listed {
    name: Option<(SharedStr, Timing)>,
    glide: Option<Timing>,
    seen: Option<Seen>,
    /// Where layout had put it, for those that glide.
    placed: Option<Rect>,
}

/// An element with a name that was there in the last frame.
struct Gone {
    id: NodeId,
    name: SharedStr,
    seen: Seen,
    picture: Picture,
    computed: Computed,
    content: Option<Vec<Part>>,
}

/// What is needed of an old element besides its operations.
struct Picture {
    font: Option<f32>,
    image: Option<(Image, ImageFit)>,
    speed: Option<Vec<f32>>,
    depth: u8,
}

// Installed by the element modifiers so unused transitions can be left out at link time.
struct Hooks {
    start: fn(&mut Tree, &[Op], Size, Option<Instant>),
    keep_picture: fn(&mut Tree, NodeId),
    present: fn(&mut Tree, &mut TextSystem, f32) -> Option<PutBack>,
}

/// Undoes the layout for the sizes shown now. A closure, so that what it keeps and how it is put
/// back are only linked along with the hook that makes it.
pub(crate) type PutBack = Box<dyn FnOnce(&mut Tree)>;

static HOOKS: Hooks = Hooks {
    start: Tree::start_transitions,
    keep_picture: Tree::keep_transition_picture,
    present: Tree::lay_out_present,
};

#[derive(Default)]
pub(crate) struct Shared {
    hooks: Option<&'static Hooks>,
    pub paint: Option<&'static crate::paint::SharedPaint>,
    nodes: FxHashMap<NodeId, Listed>,
    /// New ones with a name, in the order of the tree.
    fresh: Vec<NodeId>,
    /// Each a [`Gone`]. Their type is hidden so that only the hooks link what drops them.
    gone: Vec<Box<dyn Any>>,
    /// Set off, but not painted yet.
    pub waiting: Vec<NodeId>,
    gliding: bool,
    viewport: Size,
    /// The time of the frame being painted, if it has one.
    pub now: Option<Instant>,
}

/// What `.shared` and `.glide` ask for.
pub(crate) enum Wish {
    Name(SharedStr, Timing),
    Glide(Timing),
}

/// How far along a line of text what does not move is.
pub(crate) fn text_side(node: &super::Node) -> f32 {
    let style = &node.inherited.text;
    let rtl = style.direction.is_rtl();
    match style.align {
        TextAlign::Center => 0.5,
        TextAlign::Left => 0.0,
        TextAlign::Right => 1.0,
        TextAlign::Start | TextAlign::Justify => f32::from(u8::from(rtl)),
        TextAlign::End => f32::from(u8::from(!rtl)),
    }
}

/// The place in the box of a text that stays put while its letters are scaled. That of any
/// other box is its corner.
pub(crate) fn text_anchor(node: &super::Node, l: &taffy::Layout) -> Point {
    if !matches!(node.kind, NodeKind::Text(_)) {
        return Point::ZERO;
    }
    let (left, right) = (
        l.border.left + l.padding.left,
        l.border.right + l.padding.right,
    );
    let width = (l.size.width - left - right).max(0.0);
    Point::new(left + text_side(node) * width, l.border.top + l.padding.top)
}

/// One element of the content of a box, to tell whether that of another is the same.
#[derive(PartialEq)]
struct Part {
    drawn: Drawn,
    layout: taffy::Style,
    /// That of the box itself turns into the new one.
    paint: Option<PaintStyle>,
    children: usize,
}

#[derive(PartialEq)]
enum Drawn {
    Box(BoxLayout),
    Text(Box<(RichText, TextStyle, Look)>),
    Image(ImageId, ImageFit),
}

/// The style of a box without what only says how large it is and where.
fn inner_layout(style: &taffy::Style) -> taffy::Style {
    let usual = taffy::Style::default();
    taffy::Style {
        position: usual.position,
        inset: usual.inset,
        size: usual.size,
        min_size: usual.min_size,
        max_size: usual.max_size,
        aspect_ratio: usual.aspect_ratio,
        margin: usual.margin,
        align_self: usual.align_self,
        justify_self: usual.justify_self,
        flex_basis: usual.flex_basis,
        flex_grow: usual.flex_grow,
        flex_shrink: usual.flex_shrink,
        grid_row: usual.grid_row,
        grid_column: usual.grid_column,
        ..style.clone()
    }
}

fn picture(node: &super::Node) -> Picture {
    let morph = node.anim.as_ref().and_then(|a| a.morph.as_ref());
    let fading = morph.and_then(|m| {
        let ghost = m.ghost.as_ref()?;
        m.shown().filter(|s| s.fade > 0.0).map(|_| ghost.depth + 1)
    });
    Picture {
        font: matches!(node.kind, NodeKind::Text(_)).then_some(node.inherited.text.size),
        image: match &node.kind {
            NodeKind::Image { image, fit } if fading.is_none() => Some((image.clone(), *fit)),
            _ => None,
        },
        speed: morph.and_then(|m| m.speed()),
        depth: fading.unwrap_or(0),
    }
}

/// The operations of `range` without those of `cut`, if they are whole.
fn take(ops: &[Op], range: Range<usize>, skip: Option<usize>, cut: &[Range<usize>]) -> Vec<Op> {
    let Some(all) = ops.get(range.clone()) else {
        return Vec::new();
    };
    let inside = |r: &&Range<usize>| r.start >= range.start && r.end <= range.end;
    let cut: Vec<&Range<usize>> = cut.iter().filter(inside).collect();
    let mut depth = 0i32;
    let mut taken = Vec::with_capacity(all.len());
    for (i, op) in (range.start..).zip(all) {
        if skip == Some(i) || cut.iter().any(|r| r.contains(&i)) {
            continue;
        }
        match op {
            Op::PushLayer(_) => depth += 1,
            Op::PopLayer => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return Vec::new();
        }
        taken.push(op.clone());
    }
    if depth == 0 { taken } else { Vec::new() }
}

impl Shared {
    /// Takes what painting found, which replaces all that was known.
    pub fn note(&mut self, seen: Vec<(NodeId, Seen)>) {
        for listed in self.nodes.values_mut() {
            listed.seen = None;
        }
        for (id, seen) in seen {
            if let Some(listed) = self.nodes.get_mut(&id) {
                listed.seen = Some(seen);
            }
        }
    }
}

impl Tree {
    pub(crate) fn apply_wish(&mut self, id: NodeId, wish: Wish) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        node.listed = true;
        self.shared.hooks = Some(&HOOKS);
        self.shared.paint = Some(crate::paint::shared_paint());
        let listed = self.shared.nodes.entry(id).or_default();
        match wish {
            Wish::Name(name, timing) => {
                if listed.name.replace((name, timing)).is_none() {
                    self.shared.fresh.push(id);
                }
            }
            Wish::Glide(timing) => {
                listed.glide = Some(timing);
                self.shared.gliding = true;
            }
        }
    }

    /// Keeps what an element that goes away looked like until the next painting.
    pub(super) fn keep_picture(&mut self, id: NodeId) {
        if let Some(hooks) = self.shared.hooks {
            (hooks.keep_picture)(self, id);
        }
    }

    fn keep_transition_picture(&mut self, id: NodeId) {
        let listed = self.shared.nodes.remove(&id);
        self.shared.fresh.retain(|&n| n != id);
        if let Some(Listed {
            name: Some((name, _)),
            seen: Some(seen),
            ..
        }) = listed
            && let Some(node) = self.nodes.get(id)
        {
            self.shared.gone.push(Box::new(Gone {
                id,
                name,
                seen,
                picture: picture(node),
                computed: node.computed.clone(),
                content: self.content_of(id),
            }));
        }
    }

    /// Before painting: sets off what takes the place of something in `last`, the scene that is
    /// on screen, and what layout has moved.
    pub fn start_shared(&mut self, last: &[Op], viewport: Size, now: Option<Instant>) {
        if let Some(hooks) = self.shared.hooks {
            (hooks.start)(self, last, viewport, now);
        }
    }

    /// Just before painting: lays out what is in gliding boxes for the sizes they have now. What
    /// it gives back is to be called right after painting.
    pub fn show_present(&mut self, text: &SharedText, scale: f32) -> Option<PutBack> {
        let hooks = self.shared.hooks?;
        (hooks.present)(self, &mut text.lock(), scale)
    }

    fn start_transitions(&mut self, last: &[Op], viewport: Size, now: Option<Instant>) {
        if self.shared.nodes.is_empty() && self.shared.gone.is_empty() {
            return;
        }
        self.shared.now = now;
        let fresh = std::mem::take(&mut self.shared.fresh);
        let gone = std::mem::take(&mut self.shared.gone);
        if !fresh.is_empty() {
            self.match_names(fresh, gone, last, now);
        }
        if self.shared.gliding {
            self.glide_listed(viewport, now);
        }
    }

    fn match_names(
        &mut self,
        fresh: Vec<NodeId>,
        gone: Vec<Box<dyn Any>>,
        last: &[Op],
        now: Option<Instant>,
    ) {
        let mut taken: FxHashMap<SharedStr, NodeId> = FxHashMap::default();
        let new: FxHashSet<NodeId> = fresh.iter().copied().collect();
        for (&id, listed) in &self.shared.nodes {
            if let Some((name, _)) = &listed.name
                && !new.contains(&id)
            {
                taken.insert(name.clone(), id);
            }
        }
        let mut old: FxHashMap<SharedStr, Gone> = FxHashMap::default();
        for gone in gone.into_iter().filter_map(|g| g.downcast::<Gone>().ok()) {
            old.entry(gone.name.clone()).or_insert(*gone);
        }
        let mut pairs = Vec::new();
        for id in fresh {
            let Some(listed) = self.shared.nodes.get_mut(&id) else {
                continue;
            };
            let Some((name, timing)) = listed.name.clone() else {
                continue;
            };
            if taken.contains_key(&name) {
                listed.name = None;
                self.diagnostics.push(
                    format!("shared(\"{name}\") is used by two elements at once; only the first one moves")
                        .into(),
                );
                continue;
            }
            if let Some(gone) = old.remove(&name) {
                pairs.push((id, gone, timing));
            }
            taken.insert(name, id);
        }
        if self.reduced_motion {
            return;
        }
        // What moves by itself is not in the picture of what it was in.
        let apart: Vec<Range<usize>> = pairs.iter().map(|(_, g, _)| g.seen.all.clone()).collect();
        for (id, gone, timing) in pairs {
            // It may still be there for its way out, which it takes as the new one.
            if let Some(node) = self.nodes.get_mut(gone.id) {
                node.suppressed = true;
            }
            self.replace(id, gone, timing, last, &apart, now);
        }
    }

    fn replace(
        &mut self,
        id: NodeId,
        gone: Gone,
        timing: Timing,
        last: &[Op],
        apart: &[Range<usize>],
        now: Option<Instant>,
    ) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        let parent = self.inherited_above(id);
        let text = gone.picture.font.is_some() && matches!(node.kind, NodeKind::Text(_));
        let whole = !NodeAnim::box_blends(&gone.computed, &node.computed, &parent);
        let same = !whole && gone.content.is_some() && gone.content == self.content_of(id);
        let others: Vec<_> = apart
            .iter()
            .filter(|r| **r != gone.seen.all)
            .cloned()
            .collect();
        let ghost = match same {
            true => None,
            false => self.ghost(id, &gone.seen, &gone.picture, text, whole, last, &others),
        };
        let origin = Origin {
            pose: gone.seen.pose,
            font: gone.picture.font.filter(|_| text),
            anchor: if text { gone.seen.anchor } else { Point::ZERO },
            speed: gone.picture.speed,
        };
        let morph = match same {
            true => Morph::laid(origin, timing, true),
            false => Morph::new(origin, timing, true, ghost),
        };
        self.set_off(id, Some(&gone.computed), morph, now);
    }

    /// What is in an element, from the element itself on. `None` if that cannot be compared, or if
    /// something in it moves by itself.
    fn content_of(&self, id: NodeId) -> Option<Vec<Part>> {
        let mut parts = Vec::new();
        let mut open = vec![id];
        while let Some(at) = open.pop() {
            let node = self.nodes.get(at)?;
            if node.listed && at != id {
                return None;
            }
            let drawn = match &node.kind {
                NodeKind::Box(layout) => Drawn::Box(*layout),
                NodeKind::Text(text) => Drawn::Text(Box::new((
                    text.content.clone(),
                    node.inherited.text.clone(),
                    (*node.inherited.look).clone(),
                ))),
                NodeKind::Image { image, fit } => Drawn::Image(image.id, *fit),
                _ => return None,
            };
            let own = at == id;
            parts.push(Part {
                drawn,
                layout: match own {
                    true => inner_layout(&node.computed.layout),
                    false => (*node.computed.layout).clone(),
                },
                paint: (!own).then(|| (*node.computed.paint).clone()),
                children: node.layout_children.len(),
            });
            open.extend(node.layout_children.iter().rev());
        }
        Some(parts)
    }

    fn inherited_above(&self, id: NodeId) -> std::rc::Rc<crate::style::Inherited> {
        let parent = self.nodes.get(id).and_then(|n| n.parent);
        parent
            .and_then(|p| self.nodes.get(p))
            .map(|n| n.inherited.clone())
            .unwrap_or_default()
    }

    /// The old picture, unless it is no other than the new one.
    #[allow(clippy::too_many_arguments, reason = "one caller each way")]
    fn ghost(
        &self,
        id: NodeId,
        seen: &Seen,
        old: &Picture,
        text: bool,
        whole: bool,
        last: &[Op],
        apart: &[Range<usize>],
    ) -> Option<Ghost> {
        let node = self.nodes.get(id)?;
        if !whole
            && let (Some((was, how)), NodeKind::Image { image, fit }) = (&old.image, &node.kind)
            && was == image
            && how == fit
        {
            return None;
        }
        let range = match &seen.plain {
            Some(plain) if old.depth > DEPTH => plain.clone(),
            _ if whole => seen.chrome..seen.content.end,
            _ => seen.content.clone(),
        };
        let skip = seen.skip.filter(|_| !whole);
        let ops = take(last, range, skip, apart);
        let plain_box = matches!(node.kind, NodeKind::Box(_)) && node.layout_children.is_empty();
        if ops.is_empty() && old.image.is_none() && plain_box && !whole {
            return None;
        }
        let anchor = if text { seen.anchor } else { Point::ZERO };
        let area = match whole {
            true => seen
                .area
                .union(seen.pose.affine.transform_rect(seen.pose.rect)),
            false => seen.area,
        };
        let mut ghost = Ghost::new(ops, area, seen.pose, anchor);
        // Its box is as it was in the operations then.
        ghost.image = old.image.clone().filter(|_| !whole);
        ghost.whole = whole;
        ghost.depth = old.depth.min(DEPTH);
        Some(ghost)
    }

    fn set_off(&mut self, id: NodeId, old: Option<&Computed>, morph: Morph, now: Option<Instant>) {
        let parent = self.inherited_above(id);
        let start = Start {
            now,
            fallback: None,
            reduced: false,
            size: None,
        };
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        NodeAnim::morph(
            &mut node.anim,
            &mut node.computed,
            old,
            &parent,
            start,
            morph,
        );
        self.animating.insert(id);
        self.shared.waiting.push(id);
        self.mark_paint(id);
    }

    /// Sets off the elements that layout has put elsewhere or made larger or smaller.
    fn glide_listed(&mut self, viewport: Size, now: Option<Instant>) {
        let calm = std::mem::replace(&mut self.shared.viewport, viewport) != viewport
            || self.reduced_motion;
        let mut moved = Vec::new();
        for (&id, listed) in &mut self.shared.nodes {
            let (Some(timing), Some(node)) = (listed.glide, self.nodes.get(id)) else {
                continue;
            };
            let l = &node.layout;
            let to = Rect::new(l.location.x, l.location.y, l.size.width, l.size.height);
            let Some(from) = listed.placed.replace(to).filter(|_| !calm) else {
                continue;
            };
            let off = |a: f32, b: f32| (a - b).abs() > 0.01;
            let resized = off(from.width, to.width) || off(from.height, to.height);
            if resized || off(from.x, to.x) || off(from.y, to.y) {
                moved.push((id, timing, from));
            }
        }
        // The same order each time, whatever the map makes of it.
        moved.sort_unstable_by_key(|m| m.0);
        for (id, timing, from) in moved {
            self.glide_from(id, timing, from, now);
        }
    }

    fn glide_from(&mut self, id: NodeId, timing: Timing, mut from: Rect, now: Option<Instant>) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        let l = &node.layout;
        let to = Pose {
            affine: Affine::IDENTITY,
            rect: Rect::new(l.location.x, l.location.y, l.size.width, l.size.height),
        };
        let old = node.anim.as_ref().and_then(|a| a.morph.as_ref());
        // On its way from another element it heads for its place wherever that is.
        if old.is_some_and(|m| m.lifted) {
            return;
        }
        if let Some(now) = old.and_then(|m| m.shown()) {
            let middle = from.center();
            let (w, h) = (from.width + now.grow.width, from.height + now.grow.height);
            from = Rect::new(
                middle.x + now.shift.x - w * 0.5,
                middle.y + now.shift.y - h * 0.5,
                w,
                h,
            );
        }
        let origin = Origin {
            pose: Pose {
                affine: Affine::IDENTITY,
                rect: from,
            },
            font: None,
            anchor: Point::ZERO,
            speed: old.and_then(|m| m.speed()),
        };
        let mut morph = Morph::laid(origin, timing, false);
        morph.begin(to, None, Point::ZERO, now);
        self.set_off(id, None, morph, now);
    }

    /// The gliding elements whose content is laid out for the size they have now, if that is not
    /// the final one.
    pub(crate) fn present_sizes(&self) -> Vec<(NodeId, taffy::geometry::Size<f32>)> {
        let mut sizes = Vec::new();
        for &id in self.shared.nodes.keys() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let morph = node.anim.as_ref().and_then(|a| a.morph.as_ref());
            let Some(morph) = morph.filter(|m| m.laid) else {
                continue;
            };
            let rest = node.layout.size;
            let now = morph.present_size(Size::new(rest.width, rest.height));
            if (now.width - rest.width).abs() > 0.001 || (now.height - rest.height).abs() > 0.001 {
                sizes.push((
                    id,
                    taffy::geometry::Size {
                        width: now.width,
                        height: now.height,
                    },
                ));
            }
        }
        sizes
    }

    /// After painting: what was not reached has no place to go to.
    pub fn end_unseen(&mut self) {
        for id in std::mem::take(&mut self.shared.waiting) {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            if let Some(anim) = &node.anim
                && anim.morph.as_ref().is_some_and(|m| m.waits())
            {
                NodeAnim::end_morph(&mut node.anim);
            }
        }
    }
}
