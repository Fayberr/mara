//! Content that a hand pulls past its end, and that springs back.
//!
//! The offset of the container never leaves its range: what is pulled lies beside it, only
//! painting and hit testing add it, and it is gone once the content is back.

use crate::anim::{Motion, Running, Spring, Timing};
use crate::tree::{Node, NodeId, Tree};
use mara_types::{Point, Size};
use std::time::{Duration, Instant};

/// Critically damped, at rest after about a third of a second.
const BACK: Spring = Spring::new(250.0, 31.6);
/// How much of the hand's way the content goes at first.
const GIVE: f32 = 0.55;
/// Content never goes further than this part of the view.
const FURTHEST: f32 = 0.5;
/// A touchpad does not say when the fingers leave it, so this pause ends the pull.
const QUIET: Duration = Duration::from_millis(80);

#[derive(Default)]
pub(crate) struct Pull {
    /// How far the hand went past the end, positive past the lower or right one.
    raw: Point,
    shown: Point,
    back: Option<Running>,
    /// When it lets go by itself.
    due: Option<Instant>,
}

/// The further it goes, the harder it gets.
fn stretch(raw: f32, view: f32) -> f32 {
    let most = view * FURTHEST;
    if most <= 0.0 {
        return 0.0;
    }
    let way = raw.abs() * GIVE;
    (most * way / (way + most)).copysign(raw)
}

/// The way of the hand that shows as this.
fn unstretch(shown: f32, view: f32) -> f32 {
    let most = view * FURTHEST;
    let shown_way = shown.abs().min(most * 0.95);
    if most <= 0.0 {
        return 0.0;
    }
    (shown_way * most / (most - shown_way) / GIVE).copysign(shown)
}

impl Pull {
    /// How far the content went.
    pub fn shown(&self) -> Point {
        self.shown
    }

    pub fn motion(&self, now: Instant) -> Motion {
        match self.due {
            _ if self.back.is_some() => Motion::Moving,
            Some(due) => Motion::at(due, now),
            None => Motion::Still,
        }
    }

    /// Takes the content in the hand, also while it springs back.
    fn grab(&mut self, view: Size) {
        if self.back.take().is_some() {
            self.raw = Point::new(
                unstretch(self.shown.x, view.width),
                unstretch(self.shown.y, view.height),
            );
        }
    }

    fn show(&mut self, view: Size) {
        self.shown = Point::new(
            stretch(self.raw.x, view.width),
            stretch(self.raw.y, view.height),
        );
    }

    /// Lets the content spring back, at first with `speed`.
    fn release(&mut self, speed: Point) {
        self.due = None;
        if self.back.is_none() {
            // An axis that is not pulled stays where it is.
            let of = |shown: f32, speed: f32| if shown == 0.0 { 0.0 } else { speed };
            self.back = Some(Running::new(
                vec![self.shown.x, self.shown.y],
                vec![0.0, 0.0],
                Some(vec![of(self.shown.x, speed.x), of(self.shown.y, speed.y)]),
                None,
                Timing::from(BACK),
            ));
        }
    }

    /// Advances to `now`. False once the content is back.
    pub fn tick(&mut self, now: Instant, view: Size) -> bool {
        if self.due.is_some_and(|due| now >= due) {
            self.release(Point::ZERO);
        }
        let Some(back) = &mut self.back else {
            return true;
        };
        let running = back.tick(now, 0.25);
        let &[x, y] = back.value() else {
            return false;
        };
        // Never through the end into the content.
        let kept = |from: f32, to: f32, view: f32| {
            let most = view * FURTHEST;
            if from < 0.0 {
                to.clamp(-most, 0.0)
            } else {
                to.clamp(0.0, if from > 0.0 { most } else { 0.0 })
            }
        };
        self.shown = Point::new(
            kept(self.shown.x, x, view.width),
            kept(self.shown.y, y, view.height),
        );
        running && self.shown != Point::ZERO
    }
}

impl Node {
    /// How far the content is pulled past its end.
    pub fn pulled(&self) -> Point {
        let pull = self.scroller.as_ref().and_then(|s| s.pull.as_ref());
        pull.map_or(Point::ZERO, |pull| pull.shown)
    }
}

impl Tree {
    /// Pulls the content of `id` by `delta` past its end. A hand that may be gone without a
    /// word is taken for gone if nothing comes for a while after `heard`.
    pub(super) fn pull(&mut self, id: NodeId, delta: Point, heard: Option<Instant>) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let view = node.layout.size;
        let view = Size::new(view.width, view.height);
        self.scrolling.insert(id);
        let scroller = node.scroller.get_or_insert_default();
        let pull = scroller.pull.get_or_insert_default();
        pull.grab(view);
        pull.raw = Point::new(pull.raw.x + delta.x, pull.raw.y + delta.y);
        pull.show(view);
        pull.due = heard.and_then(|at| at.checked_add(QUIET));
        scroller.wake(None);
        self.paint_dirty = true;
    }

    /// A hand moves content that is pulled: outward it pulls further, inward it first gives
    /// back what was pulled. Returns what is left of the movement to scroll by.
    pub(super) fn give_back(&mut self, id: NodeId, by: Point, heard: Option<Instant>) -> Point {
        let Some(node) = self.nodes.get_mut(id) else {
            return by;
        };
        let view = Size::new(node.layout.size.width, node.layout.size.height);
        let Some(pull) = node.scroller.as_mut().and_then(|s| s.pull.as_mut()) else {
            return by;
        };
        pull.grab(view);
        let split = |raw: f32, by: f32| {
            let sum = raw + by;
            if raw == 0.0 || by == 0.0 {
                (0.0, by)
            } else if sum * raw > 0.0 {
                (by, 0.0)
            } else {
                (-raw, sum)
            }
        };
        let (x, y) = (split(pull.raw.x, by.x), split(pull.raw.y, by.y));
        self.pull(id, Point::new(x.0, y.0), heard);
        Point::new(x.1, y.1)
    }

    /// Whether a hand holds content past its end, across and down.
    pub(crate) fn held_past_end(&self) -> (bool, bool) {
        let held = |id: &NodeId| {
            let pull = self.nodes.get(*id)?.scroller.as_ref()?.pull.as_ref()?;
            pull.back.is_none().then_some(pull.raw)
        };
        let all = self.scrolling.iter().filter_map(held);
        all.fold((false, false), |(x, y), raw| {
            (x || raw.x != 0.0, y || raw.y != 0.0)
        })
    }

    /// The hand let go of all that is pulled, with this speed in offsets.
    pub(crate) fn release_pulls(&mut self, speed: Point) {
        for &id in &self.scrolling {
            let node = self.nodes.get_mut(id);
            if let Some(pull) = node.and_then(|n| n.scroller.as_mut()?.pull.as_mut()) {
                pull.release(speed);
                self.paint_dirty = true;
            }
        }
    }
}
