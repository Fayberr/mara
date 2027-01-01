//! The running animations of one node.

use super::fields::Field;
use super::fit::Fit;
use super::morph::Morph;
use super::track::Track;
use super::value::{Value, align};
use super::{Timing, Transition};
use crate::style::{Computed, Inherited};
use mara_types::{Point, Size};
use std::time::{Duration, Instant};

/// Whether something is moving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Motion {
    #[default]
    Still,
    /// Only delays are running; nothing changes before this.
    Waiting(Instant),
    Moving,
}

impl Motion {
    pub fn at(moves_at: Instant, now: Instant) -> Motion {
        if moves_at > now {
            Motion::Waiting(moves_at)
        } else {
            Motion::Moving
        }
    }

    /// What starts `delay` after `start`. A delay past what an [`Instant`] can
    /// hold never ends, so there is nothing to wake for.
    pub fn after(start: Instant, delay: Duration, now: Instant) -> Motion {
        start
            .checked_add(delay)
            .map_or(Motion::Still, |at| Motion::at(at, now))
    }

    pub fn and(self, other: Motion) -> Motion {
        match (self, other) {
            (Motion::Moving, _) | (_, Motion::Moving) => Motion::Moving,
            (Motion::Waiting(a), Motion::Waiting(b)) => Motion::Waiting(a.min(b)),
            (Motion::Still, other) | (other, Motion::Still) => other,
        }
    }
}

/// A track and where it is right now.
pub(crate) struct Running {
    track: Track,
    now: Vec<f32>,
    speed: Vec<f32>,
}

impl Running {
    pub fn new(
        from: Vec<f32>,
        to: Vec<f32>,
        speed: Option<Vec<f32>>,
        start: Option<Instant>,
        timing: Timing,
    ) -> Self {
        Self {
            now: from.clone(),
            speed: speed.clone().unwrap_or_else(|| vec![0.0; from.len()]),
            track: Track::new(from, to, speed, start, timing),
        }
    }

    /// Advances to `now`. `false` once the target is reached.
    pub fn tick(&mut self, now: Instant, rest: f32) -> bool {
        let sample = self.track.sample(now, rest);
        self.now = sample.value;
        self.speed = sample.speed;
        !sample.done
    }

    pub fn value(&self) -> &[f32] {
        &self.now
    }

    pub fn shift(&mut self, delta: &[f32]) {
        self.track.shift(delta);
        for (value, d) in self.now.iter_mut().zip(delta) {
            *value += d;
        }
    }

    pub fn target(&self) -> &[f32] {
        self.track.target()
    }

    pub fn bend(&mut self, to: f32) {
        self.track.bend(vec![to]);
    }

    pub fn speed(&self) -> &[f32] {
        &self.speed
    }

    pub fn motion(&self, now: Instant) -> Motion {
        match self.track.waits_from() {
            Some((start, delay)) => Motion::after(start, delay, now),
            // It needs a frame to start from.
            None => Motion::Moving,
        }
    }
}

struct FieldAnim {
    field: Field,
    value: Value,
    run: Running,
}

/// Exists only while a node has something running.
pub(crate) struct NodeAnim {
    /// The style the node is heading for.
    pub target: Computed,
    fields: Vec<FieldAnim>,
    /// Sides gliding to a size only layout knows.
    pub fits: Vec<Fit>,
    /// The offset from the laid out place, on its way to zero.
    glide: Option<Running>,
    /// Taking the place of another element.
    pub morph: Option<Box<Morph>>,
}

/// What a restyle needs to know to start transitions.
#[derive(Clone, Copy)]
pub(crate) struct Start {
    /// The time of the frame being made, if one is.
    pub now: Option<Instant>,
    /// Timing for changes no transition covers, on enter and exit.
    pub fallback: Option<Timing>,
    pub reduced: bool,
    /// The size layout gave the node, if it has one.
    pub size: Option<Size>,
}

/// The last transition that names the field wins.
fn timing(transitions: &[Transition], field: Field) -> Option<Timing> {
    transitions
        .iter()
        .rev()
        .find(|t| t.mask & field.bit() != 0)
        .map(|t| t.timing)
}

impl NodeAnim {
    pub(super) fn new(target: Computed) -> Box<Self> {
        Box::new(Self {
            target,
            fields: Vec::new(),
            fits: Vec::new(),
            glide: None,
            morph: None,
        })
    }

    /// Nothing is running any more.
    fn is_idle(&self) -> bool {
        self.fields.is_empty()
            && self.fits.is_empty()
            && self.glide.is_none()
            && self.morph.is_none()
    }

    /// Ends the change of place, and everything if that was all.
    pub fn end_morph(slot: &mut Option<Box<NodeAnim>>) {
        if let Some(anim) = slot {
            anim.morph = None;
            if anim.is_idle() {
                *slot = None;
            }
        }
    }

    /// Runs `fields` from what `old` has. What else was running on them, or on the way in, stops.
    pub(super) fn take_over(
        &mut self,
        old: &Computed,
        parent: &Inherited,
        start: Start,
        timing: Timing,
        fields: &[Field],
    ) {
        self.fields.clear();
        for &field in fields {
            if !field.changed(old, &self.target) {
                continue;
            }
            let mut from = field.resolve(old, parent);
            let mut to = field.resolve(&self.target, parent);
            if align(&mut from, &mut to) && from.n != to.n {
                let run = Running::new(from.n, to.n.clone(), None, start.now, timing);
                self.fields.push(FieldAnim {
                    field,
                    value: to,
                    run,
                });
            }
        }
    }

    /// Takes a newly computed `target` and returns what to show at `start.now`,
    /// beginning or redirecting transitions for what changed. `shown` is what
    /// the node shows at the moment.
    pub fn retarget(
        slot: &mut Option<Box<NodeAnim>>,
        shown: &Computed,
        target: Computed,
        parent: &Inherited,
        start: Start,
    ) -> Computed {
        let nothing_to_do =
            slot.is_none() && target.transitions.is_empty() && start.fallback.is_none();
        if start.reduced || nothing_to_do {
            *slot = None;
            return target;
        }
        let anim = slot.get_or_insert_with(|| NodeAnim::new(shown.clone()));
        for &field in Field::ALL {
            if !field.changed(&anim.target, &target) {
                continue;
            }
            let running = anim.fields.iter().position(|f| f.field == field);
            let Some(timing) = timing(&target.transitions, field).or(start.fallback) else {
                if let Some(i) = running {
                    anim.fields.swap_remove(i);
                }
                anim.fits.retain(|f| f.field != field);
                continue;
            };
            // Only layout can tell how long `auto` is.
            let fit = anim.fits.iter().position(|f| f.field == field);
            if fit.is_some() || field.is_auto(&anim.target) || field.is_auto(&target) {
                let from = match (fit, running.map(|i| &anim.fields[i])) {
                    (Some(i), _) => {
                        let fit = anim.fits.swap_remove(i);
                        Some((fit.value(), fit.speed()))
                    }
                    (None, Some(f)) if field.pixels(&anim.target).is_some() => {
                        Some((f.run.value()[0], Some(f.run.speed().to_vec())))
                    }
                    _ => match (start.size, field) {
                        (Some(size), Field::Width) => Some((size.width, None)),
                        (Some(size), _) => Some((size.height, None)),
                        (None, _) => field.pixels(shown).map(|v| (v, None)),
                    },
                };
                if let Some(i) = running {
                    anim.fields.swap_remove(i);
                }
                if let Some((from, speed)) = from {
                    anim.fits.push(Fit::new(field, from, speed, timing));
                }
                continue;
            }
            let mut to = field.resolve(&target, parent);
            let (mut from, speed) = match running.map(|i| &anim.fields[i]) {
                Some(f) => (
                    Value {
                        shape: f.value.shape.clone(),
                        n: f.run.value().to_vec(),
                    },
                    Some(f.run.speed().to_vec()),
                ),
                None => (field.resolve(shown, parent), None),
            };
            // Anything that cannot be blended, such as auto to pixels, snaps.
            let blend = align(&mut from, &mut to) && from.n != to.n;
            if let Some(i) = running {
                anim.fields.swap_remove(i);
            }
            if blend {
                let run = Running::new(from.n, to.n.clone(), speed, start.now, timing);
                anim.fields.push(FieldAnim {
                    field,
                    value: to,
                    run,
                });
            }
        }
        anim.target = target;
        let shown = anim.shown();
        if anim.is_idle() {
            *slot = None;
        }
        shown
    }

    /// The target with the running values laid over it.
    #[inline(always)]
    pub(super) fn shown(&self) -> Computed {
        let mut out = self.target.clone();
        for f in &self.fields {
            let value = Value {
                shape: f.value.shape.clone(),
                n: f.run.value().to_vec(),
            };
            f.field.set(&mut out, &value);
        }
        for fit in &self.fits {
            fit.hold(&mut out);
        }
        out
    }

    /// Starts a glide on each `auto` side that layout has given another size than
    /// `before`, and holds `computed` there. Returns the size the node is heading
    /// for, and whether anything started.
    pub fn follow(
        slot: &mut Option<Box<NodeAnim>>,
        computed: &mut Computed,
        before: Option<Size>,
        size: Size,
        timing: Timing,
        now: Option<Instant>,
    ) -> (Size, bool) {
        let mut goal = size;
        let mut started = false;
        for (field, was, goal) in [
            (Field::Width, before.map(|b| b.width), &mut goal.width),
            (Field::Height, before.map(|b| b.height), &mut goal.height),
        ] {
            if let Some(anim) = slot {
                if let Some(fit) = anim.fits.iter().find(|f| f.field == field) {
                    *goal = fit.goal().unwrap_or(*goal);
                    continue;
                }
                if anim.fields.iter().any(|f| f.field == field) {
                    continue;
                }
            }
            let Some(was) = was.filter(|_| field.is_auto(computed)) else {
                continue;
            };
            let mut fit = Fit::new(field, was, None, timing);
            if fit.aim((size.width, size.height), now) {
                let anim = slot.get_or_insert_with(|| NodeAnim::new(computed.clone()));
                fit.hold(computed);
                anim.fits.push(fit);
                started = true;
            }
        }
        (goal, started)
    }

    /// Starts or redirects the move from an old place: `delta` is old minus new.
    pub fn glide(
        slot: &mut Option<Box<NodeAnim>>,
        current: &Computed,
        delta: Point,
        timing: Timing,
        now: Option<Instant>,
    ) {
        let anim = slot.get_or_insert_with(|| NodeAnim::new(current.clone()));
        let (from, speed) = match &anim.glide {
            Some(g) => (
                Point::new(g.value()[0] + delta.x, g.value()[1] + delta.y),
                Some(g.speed().to_vec()),
            ),
            None => (delta, None),
        };
        anim.glide = Some(Running::new(
            vec![from.x, from.y],
            vec![0.0, 0.0],
            speed,
            now,
            timing,
        ));
    }

    /// Advances everything. The node needs a restyle afterwards.
    pub fn tick(&mut self, now: Instant) {
        self.fields.retain_mut(|f| f.run.tick(now, f.field.rest()));
        self.fits.retain_mut(|f| f.tick(now));
        if let Some(glide) = &mut self.glide
            && !glide.tick(now, 0.05)
        {
            self.glide = None;
        }
        if let Some(morph) = &mut self.morph
            && !morph.tick(now)
        {
            self.morph = None;
        }
    }

    pub fn motion(&self, now: Instant) -> Motion {
        self.fields
            .iter()
            .map(|f| &f.run)
            .chain(&self.glide)
            .map(|run| run.motion(now))
            .chain(self.fits.iter().map(|fit| fit.motion(now)))
            .chain(self.morph.iter().map(|morph| morph.motion(now)))
            .fold(Motion::Still, Motion::and)
    }

    pub fn offset(&self) -> Point {
        let glide = self
            .glide
            .as_ref()
            .map_or(Point::ZERO, |g| Point::new(g.value()[0], g.value()[1]));
        // One that is lifted out of its parent is moved in the window instead.
        let own = self.morph.as_ref().filter(|m| !m.lifted);
        own.and_then(|m| m.shown()).map_or(glide, |m| {
            Point::new(glide.x + m.shift.x, glide.y + m.shift.y)
        })
    }

    /// Whether the picture is being moved, so that pixel snapping must stop.
    pub fn moves(&self) -> bool {
        self.glide.is_some()
            || self.morph.as_ref().is_some_and(|m| !m.lifted)
            || self.fields.iter().any(|f| f.field.moves())
    }
}
