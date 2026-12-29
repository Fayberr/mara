//! The running animations of one node.

use super::fields::Field;
use super::track::Track;
use super::value::{Value, align};
use super::{Timing, Transition};
use crate::style::{Computed, Inherited};
use mara_types::Point;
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
    target: Computed,
    fields: Vec<FieldAnim>,
    /// The offset from the laid out place, on its way to zero.
    glide: Option<Running>,
}

/// What a restyle needs to know to start transitions.
#[derive(Clone, Copy)]
pub(crate) struct Start {
    /// The time of the frame being made, if one is.
    pub now: Option<Instant>,
    /// Timing for changes no transition covers, on enter and exit.
    pub fallback: Option<Timing>,
    pub reduced: bool,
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
    fn new(target: Computed) -> Box<Self> {
        Box::new(Self {
            target,
            fields: Vec::new(),
            glide: None,
        })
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
                continue;
            };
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
        if anim.fields.is_empty() && anim.glide.is_none() {
            *slot = None;
        }
        shown
    }

    /// The target with the running values laid over it.
    fn shown(&self) -> Computed {
        let mut out = self.target.clone();
        for f in &self.fields {
            let value = Value {
                shape: f.value.shape.clone(),
                n: f.run.value().to_vec(),
            };
            f.field.set(&mut out, &value);
        }
        out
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
        if let Some(glide) = &mut self.glide
            && !glide.tick(now, 0.05)
        {
            self.glide = None;
        }
    }

    pub fn motion(&self, now: Instant) -> Motion {
        self.fields
            .iter()
            .map(|f| &f.run)
            .chain(&self.glide)
            .fold(Motion::Still, |m, run| m.and(run.motion(now)))
    }

    pub fn offset(&self) -> Point {
        self.glide
            .as_ref()
            .map_or(Point::ZERO, |g| Point::new(g.value()[0], g.value()[1]))
    }

    /// Whether the picture is being moved, so that pixel snapping must stop.
    pub fn moves(&self) -> bool {
        self.glide.is_some() || self.fields.iter().any(|f| f.field.moves())
    }
}
