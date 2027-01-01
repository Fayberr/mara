//! Painting an element that takes the place of another, or glides to a new one.
//!
//! One that takes a place is walked twice while it moves: where it belongs, for the pointer
//! alone, and once more above everything else in its window, where it is seen. Its box is
//! drawn at the size it has right now, so that corners and borders keep their shape. What is in
//! it is scaled, and fades in from the old picture: both are added up in a group of their own,
//! so what they have in common stays as it is. Content that is the same as before has been laid
//! out for that size instead (`layout/present.rs`) and is simply drawn.

use super::fragment::{Geometry, picture};
use super::geom::{as_affine, physical_affine};
use super::layers::{PaddingClip, round_out};
use super::{EVERYWHERE, Place, Walker, ops};
use crate::anim::{NodeAnim, Pose, Shown};
use crate::tree::{Node, NodeId, NodeKind, Seen, text_anchor, text_side};
use mara_scene::{BlendMode, Layer, Op};
use mara_types::{Affine, Homography, Insets, Point, Rect, Size};
use std::ops::Range;
use std::time::Instant;

type CloseClip = Option<(PaddingClip, Insets, (Rect, Point))>;

type Enter = fn(&mut Moving, NodeId, &mut Node, Option<Instant>, &mut At, f32) -> Option<Morphing>;

pub(crate) struct SharedPaint {
    pub(super) lift: fn(&mut Walker<'_>, NodeId, Place) -> bool,
    pub(super) paint_lifted: fn(&mut Walker<'_>, Place),
    pub(super) enter: Enter,
    pub(super) own: fn(&mut Walker<'_>, NodeId, &Morphing, Place, Option<Rect>) -> Option<usize>,
    pub(super) close: fn(&mut Walker<'_>, NodeId, usize, &Morphing, Place, CloseClip),
}

pub(crate) fn shared_paint() -> &'static SharedPaint {
    static PAINT: SharedPaint = SharedPaint {
        lift: |walker, id, place| walker.lift(id, place),
        paint_lifted: |walker, place| walker.paint_lifted(place),
        enter: Moving::enter,
        own: |walker, id, morph, place, bounds| walker.morph_own(id, morph, place, bounds),
        close: |walker, id, at, morph, place, clip| {
            walker.close_pictures(id, at, morph, place, clip)
        },
    };
    &PAINT
}

/// An element to be painted once everything below it is.
struct Lifted {
    id: NodeId,
    place: Place,
    /// Its final place in the window.
    target: Option<Pose>,
}

/// The one being painted where it is seen.
struct Current {
    id: NodeId,
    target: Pose,
    /// From the window to what is painted, which differs in a popup.
    outer: Affine,
}

#[derive(Default)]
pub(super) struct Moving {
    lifted: Vec<Lifted>,
    /// Walked where it belongs, without drawing.
    resting: Option<NodeId>,
    current: Option<Current>,
    /// Where the listed elements are and what they drew.
    pub seen: Vec<(NodeId, Seen)>,
}

/// What a node is about to be painted with.
pub(super) struct At {
    pub place: Place,
    pub layout: taffy::Layout,
    pub unscrolled: Rect,
    pub lag: Point,
    pub geometry: Geometry,
}

/// How the content of a moving element is drawn.
#[derive(Clone, Copy)]
pub(super) struct Morphing {
    shown: Shown,
    /// What stays put while the content is scaled, in the space of the box.
    anchor: Point,
    /// The scaling around it.
    pub zoom: Affine,
    /// Its own content is fitted into the box as it is now, and not scaled.
    fitted: bool,
    /// Where the children count from, before scrolling.
    pub origin: Point,
    fades: bool,
    whole: bool,
}

impl Moving {
    pub fn is_quiet(&self) -> bool {
        self.resting.is_some()
    }

    /// Whether a listed element is painted elsewhere than in its parent.
    #[cold]
    #[inline(never)]
    pub fn lifts(&self, id: NodeId, node: &Node) -> bool {
        node.anim
            .as_ref()
            .and_then(|a| a.morph.as_ref())
            .is_some_and(|m| m.lifted)
            && self.resting != Some(id)
            && self.current.as_ref().is_none_or(|c| c.id != id)
    }

    /// Notes where a listed element is, and moves it to where it is shown.
    #[cold]
    #[inline(never)]
    pub fn enter(
        &mut self,
        id: NodeId,
        node: &mut Node,
        now: Option<Instant>,
        at: &mut At,
        s: f32,
    ) -> Option<Morphing> {
        let current = self.current.as_ref().filter(|c| c.id == id);
        let back = Point::new(-at.lag.x, -at.lag.y);
        let rest = match current {
            Some(current) => current.target,
            None => {
                let snap = !at.place.moving;
                // Without one, as when it is turned in space, it is not known to move.
                let affine = physical_affine(as_affine(at.place.hit)?, s, snap);
                let [a, b, c, d, e, f] = affine.0;
                let r = at.geometry.rect;
                let rect = match snap {
                    true => Rect::new(r.x / s, r.y / s, r.width / s, r.height / s),
                    false => at.unscrolled,
                };
                Pose {
                    affine: Affine::new(a, b, c, d, e / s, f / s),
                    rect: rect.translate(at.lag),
                }
            }
        };
        let l = &at.layout;
        let pad = Insets::new(
            l.border.top + l.padding.top,
            l.border.right + l.padding.right,
            l.border.bottom + l.padding.bottom,
            l.border.left + l.padding.left,
        );
        let inner = Size::new(
            (l.size.width - pad.left - pad.right).max(0.0),
            (l.size.height - pad.top - pad.bottom).max(0.0),
        );
        let text = matches!(node.kind, NodeKind::Text(_));
        let along = if text { text_side(node) } else { 0.0 };
        let laid = node.anim.as_ref().and_then(|a| a.morph.as_ref());
        let laid = laid.is_some_and(|m| m.laid);
        let mut anchor = text_anchor(node, l);
        let mut pose = rest;
        let font = node.inherited.text.size;
        let morph = node
            .anim
            .as_mut()
            .and_then(|a| a.morph.as_mut())
            .filter(|m| !m.lifted || current.is_some());
        let morphing = morph.and_then(|morph| {
            let text = morph.text;
            if morph.waits() {
                let from = if text { anchor } else { Point::ZERO };
                morph.begin(rest, text.then_some(font), from, now);
            }
            let shown = morph.shown()?;
            let c = rest.rect.center();
            if let Some(current) = current {
                pose.affine = Affine::translate(shown.shift.x, shown.shift.y)
                    * rest.affine
                    * Affine::translate(c.x, c.y)
                    * Affine::rotate(shown.turn)
                    * Affine::translate(-c.x, -c.y);
                at.place.affine = current.outer * pose.affine;
                at.place.hit = Homography::from(pose.affine);
            }
            let (w, h) = (
                (rest.rect.width + shown.grow.width).max(0.0),
                (rest.rect.height + shown.grow.height).max(0.0),
            );
            let rect = Rect::new(c.x - w * 0.5, c.y - h * 0.5, w, h);
            let mut inside = rect.origin();
            if text {
                anchor.x += shown.anchor.x;
                anchor.y += shown.anchor.y;
                inside.x += anchor.x - along * inner.width - pad.left;
                inside.y += anchor.y - pad.top;
            } else {
                anchor = Point::ZERO;
            }
            // The content keeps the coordinates it has at rest, so that it falls on the same
            // pixels in them and is not drawn anew. The transform does all of the moving.
            let by = Point::new(rest.rect.x - inside.x, rest.rect.y - inside.y);
            let take_back = Affine::translate(-by.x, -by.y);
            pose.rect = rect.translate(by);
            pose.affine = pose.affine * take_back;
            at.place.affine = at.place.affine * take_back;
            at.place.hit = at.place.hit * Homography::from(take_back);
            let origin = at.unscrolled.origin();
            at.unscrolled = pose.rect.translate(back);
            at.layout.size.width = w;
            at.layout.size.height = h;
            at.place.moving = true;
            let fitted = laid
                || matches!(
                    node.kind,
                    NodeKind::Image { .. } | NodeKind::Path(_) | NodeKind::Video(_)
                );
            // Anything else is as it was laid out.
            let content = match fitted {
                true => at.unscrolled.inset(pad),
                false => at.geometry.content,
            };
            at.geometry = at.geometry.exactly(at.unscrolled, content);
            let fixed = Point::new(pose.rect.x + anchor.x, pose.rect.y + anchor.y);
            let k = shown.zoom;
            Some(Morphing {
                shown,
                anchor: fixed,
                zoom: Affine::translate(fixed.x, fixed.y)
                    * Affine::scale(k, k)
                    * Affine::translate(-fixed.x, -fixed.y),
                origin,
                fitted,
                fades: morph.ghost.is_some() && shown.fade > 0.0,
                whole: morph.ghost.as_ref().is_some_and(|g| g.whole),
            })
        });
        let none = || 0..0;
        self.seen.push((
            id,
            Seen {
                pose,
                anchor,
                all: none(),
                chrome: 0,
                content: none(),
                skip: None,
                plain: None,
                area: Rect::ZERO,
            },
        ));
        morphing
    }

    /// The notes on `id`, which are the last ones of it.
    pub fn of(&mut self, id: NodeId) -> Option<&mut Seen> {
        let mut last = self.seen.iter_mut().rev();
        last.find(|(n, _)| *n == id).map(|(_, seen)| seen)
    }

    /// The operations of these notes have moved up by `by`.
    #[cold]
    #[inline(never)]
    pub fn moved_down(&mut self, notes: Range<usize>, by: usize) {
        for (_, seen) in self.seen.get_mut(notes).into_iter().flatten() {
            seen.shift(0, by);
        }
    }

    /// An operation was put in behind the one at `at`, or before it by what it belongs to.
    #[cold]
    #[inline(never)]
    pub fn inserted(&mut self, from: usize, at: usize) {
        for (_, seen) in self.seen.get_mut(from..).into_iter().flatten() {
            seen.shift(at + 1, 1);
        }
    }

    /// A node is done with `end` operations in the list.
    #[cold]
    #[inline(never)]
    pub fn finish(&mut self, id: NodeId, end: usize) {
        let Some(at) = self.seen.iter().rposition(|(n, _)| *n == id) else {
            return;
        };
        // Without drawing, only the place counts.
        if self.seen[at].1.content.end > end && !self.is_quiet() {
            // What it drew was not needed and is gone.
            self.seen.truncate(at);
        } else {
            self.seen[at].1.all.end = end;
        }
    }

    /// The notes since `from` are on another scene than that of the window.
    pub fn elsewhere(&mut self, from: usize) {
        for (_, seen) in self.seen.get_mut(from..).into_iter().flatten() {
            seen.content = 0..0;
            seen.all = 0..0;
            seen.chrome = 0;
            seen.skip = None;
            seen.plain = None;
        }
    }
}

impl Seen {
    fn shift(&mut self, from: usize, by: usize) {
        let moved = |i: &mut usize| {
            if *i >= from {
                *i += by;
            }
        };
        moved(&mut self.chrome);
        let ranges = [
            Some(&mut self.all),
            Some(&mut self.content),
            self.plain.as_mut(),
        ];
        for range in ranges.into_iter().flatten() {
            moved(&mut range.start);
            moved(&mut range.end);
        }
        self.skip.iter_mut().for_each(moved);
    }
}

impl Walker<'_> {
    /// Walks an element where it belongs without drawing, and puts it aside. `false` if it has
    /// to be painted there after all.
    #[cold]
    #[inline(never)]
    pub(super) fn lift(&mut self, id: NodeId, place: Place) -> bool {
        // In the picture of another one: it is painted by itself.
        if self.shared.current.is_some() {
            return true;
        }
        let at = self.shared.lifted.len();
        self.shared.lifted.push(Lifted {
            id,
            place,
            target: None,
        });
        let resting = self.shared.resting.replace(id);
        let seen = self.shared.seen.len();
        let hits = (self.display.items.len(), self.display.clips.len());
        let (ops, drawn, held) = (self.ops.len(), self.drawn.len(), self.held.len());
        let (videos, clearing) = (self.videos.len(), self.clearing.len());
        #[cfg(feature = "effects")]
        let timed = self.timed.len();
        self.drawn.push(Rect::ZERO);
        self.forget_reach_of(id);
        self.node(id, &place, &mut Vec::new(), &mut Vec::new(), false);
        self.ops.truncate(ops);
        self.drawn.truncate(drawn);
        self.held.truncate(held);
        self.videos.truncate(videos);
        self.clearing.truncate(clearing);
        #[cfg(feature = "effects")]
        self.timed.truncate(timed);
        self.shared.resting = resting;
        let target = self.shared.seen.get(seen).filter(|(n, _)| *n == id);
        let target = target.map(|(_, seen)| seen.pose);
        self.shared.seen.truncate(seen);
        self.forget_reach_of(id);
        if target.is_none() {
            self.shared.lifted.truncate(at);
            self.display.items.truncate(hits.0);
            self.display.clips.truncate(hits.1);
            if let Some(node) = self.tree.nodes.get_mut(id) {
                NodeAnim::end_morph(&mut node.anim);
            }
            return false;
        }
        self.shared.lifted[at].target = target;
        true
    }

    fn forget_reach_of(&mut self, id: NodeId) {
        if let Some(node) = self.tree.nodes.get_mut(id) {
            node.reach = None;
        }
    }

    /// Paints what was put aside, above everything in `window` so far.
    pub(super) fn paint_lifted(&mut self, window: Place) {
        if !self.shared.lifted.is_empty() {
            self.paint_all_lifted(window);
        }
    }

    #[cold]
    #[inline(never)]
    fn paint_all_lifted(&mut self, window: Place) {
        for lifted in std::mem::take(&mut self.shared.lifted) {
            let Some(target) = lifted.target else {
                continue;
            };
            self.shared.current = Some(Current {
                id: lifted.id,
                target,
                outer: window.affine,
            });
            let hits = (self.display.items.len(), self.display.clips.len());
            let place = Place {
                affine: Affine::IDENTITY,
                hit: Homography::IDENTITY,
                clip: None,
                cull: window.cull,
                moving: true,
                covered_by_text: None,
                ..lifted.place
            };
            self.node(lifted.id, &place, &mut Vec::new(), &mut Vec::new(), false);
            // The pointer finds it where it belongs.
            self.display.items.truncate(hits.0);
            self.display.clips.truncate(hits.1);
            self.forget_reach_of(lifted.id);
            self.shared.current = None;
        }
    }

    /// Whether what is painted now has its hits elsewhere.
    pub(super) fn is_lifted(&self) -> bool {
        self.shared.current.is_some()
    }

    /// Draws the box of a moving element and its own content. Returns where the group of the
    /// two pictures began, if there is one.
    #[cold]
    #[inline(never)]
    pub(super) fn morph_own(
        &mut self,
        id: NodeId,
        morph: &Morphing,
        place: Place,
        bounds: Option<Rect>,
    ) -> Option<usize> {
        let to = physical_affine(place.affine, self.scale, false);
        let zoomed = match morph.fitted {
            true => to,
            false => physical_affine(place.affine * morph.zoom, self.scale, false),
        };
        let fragment = self.tree.nodes.get(id).and_then(|n| n.fragment.as_ref());
        let (chrome, content) = match (bounds, fragment) {
            (Some(_), Some(fragment)) => {
                let (chrome, content) = fragment.parts();
                (chrome.to_vec(), content.to_vec())
            }
            _ => (Vec::new(), Vec::new()),
        };
        let mut group = None;
        if morph.whole && morph.fades {
            group = Some(self.open_pictures(morph));
        }
        self.note(id, |seen, at| seen.chrome = at);
        self.extend_with(chrome, to);
        if let Some(bounds) = bounds {
            self.add(place.affine.transform_rect(bounds));
        }
        if morph.fades && group.is_none() {
            // What is drawn from here on is all there is in the group.
            self.note(id, |seen, at| seen.content.start = at);
            group = Some(self.open_pictures(morph));
        } else {
            self.note(id, |seen, at| seen.content.start = at);
        }
        self.extend_with(content, zoomed);
        if let Some(bounds) = bounds {
            let area = place.affine.transform_rect(bounds);
            self.add(area.union((place.affine * morph.zoom).transform_rect(bounds)));
        }
        if let (Some(group), true) = (group, morph.whole) {
            self.note(id, |seen, _| seen.chrome = group);
        }
        group
    }

    fn extend_with(&mut self, mut ops: Vec<Op>, to: Affine) {
        if to != Affine::IDENTITY {
            ops.iter_mut().for_each(|op| ops::transform(op, to));
        }
        self.ops.extend(ops);
    }

    /// Notes on a listed element where in the list it has got to.
    pub(super) fn note(&mut self, id: NodeId, note: impl FnOnce(&mut Seen, usize)) {
        let at = self.ops.len();
        if let Some(seen) = self.shared.of(id) {
            note(seen, at);
        }
    }

    fn open_pictures(&mut self, morph: &Morphing) -> usize {
        let mut group = Layer::new(Rect::ZERO);
        group.isolated = true;
        let at = self.open(group);
        let mut new = Layer::new(Rect::ZERO);
        new.isolated = true;
        new.opacity = 1.0 - morph.shown.fade;
        self.open(new);
        at
    }

    /// Ends the group that began at `at` with the old picture. `clip` is what the content is
    /// cut to.
    #[cold]
    #[inline(never)]
    pub(super) fn close_pictures(
        &mut self,
        id: NodeId,
        at: usize,
        morph: &Morphing,
        place: Place,
        clip: CloseClip,
    ) {
        let s = self.scale;
        let new = self.drawn.pop().unwrap_or(Rect::ZERO);
        let plain = at + 2..self.ops.len();
        self.ops.push(Op::PopLayer);
        let node = self.tree.nodes.get(id);
        let ghost = node.and_then(|n| n.anim.as_ref()?.morph.as_ref()?.ghost.as_ref());
        let mut old = Rect::ZERO;
        if let (Some(node), Some(ghost)) = (node, ghost) {
            let mut layer = Layer::new(Rect::ZERO);
            layer.isolated = true;
            layer.opacity = morph.shown.fade;
            layer.blend = BlendMode::PlusLighter;
            let mut drawn = Vec::new();
            let to = if let (Some((image, fit)), Some(f)) = (&ghost.image, &node.fragment) {
                picture(image, *fit, &f.geometry, &node.computed.paint, &mut drawn);
                let by = Affine::translate(-place.shift.x, -place.shift.y);
                old = place.affine.transform_rect(Rect::new(
                    (f.geometry.rect.x - place.shift.x) / s,
                    (f.geometry.rect.y - place.shift.y) / s,
                    f.geometry.rect.width / s,
                    f.geometry.rect.height / s,
                ));
                physical_affine(place.affine, s, false) * by
            } else {
                let to = ghost.place(place.affine, morph.anchor, morph.shown.zoom);
                drawn.extend_from_slice(&ghost.ops);
                old = to.transform_rect(ghost.area);
                physical_affine(to, s, false)
            };
            if let Some((clip, border, outer)) = clip {
                let cut = clip.layer(place.affine, border, outer, s, false);
                old = old
                    .intersect(place.affine.transform_rect(clip.rect))
                    .unwrap_or(Rect::ZERO);
                layer.clip = cut.clip;
            }
            layer.bounds = device(old, s);
            if !layer.bounds.is_empty() && !drawn.is_empty() {
                self.ops.push(Op::PushLayer(layer));
                self.extend_with(drawn, to);
                self.ops.push(Op::PopLayer);
            }
        }
        self.ops.push(Op::PopLayer);
        self.drawn.pop();
        let all = new.union(old);
        for (i, area) in [(at, all), (at + 1, new)] {
            if let Some(Op::PushLayer(layer)) = self.ops.get_mut(i) {
                layer.bounds = device(area, s);
            }
        }
        self.add(all);
        self.note(id, |seen, _| seen.plain = Some(plain));
    }
}

/// `area`, which was painted through `painted`, where the window shows it.
pub(super) fn in_window(area: Rect, painted: Affine, window: Homography) -> Rect {
    match (painted.inverse(), as_affine(window)) {
        (Some(back), Some(window)) if !area.is_empty() && painted != window => {
            (window * back).transform_rect(area)
        }
        _ => area,
    }
}

/// The whole pixels that what is drawn in `area` may touch.
fn device(area: Rect, s: f32) -> Rect {
    if area.is_empty() {
        return Rect::ZERO;
    }
    let area = area.intersect(EVERYWHERE).unwrap_or(Rect::ZERO);
    round_out(Rect::new(area.x * s, area.y * s, area.width * s, area.height * s).outset(1.0))
}
