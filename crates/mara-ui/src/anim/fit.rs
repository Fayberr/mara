//! Gliding to and from the size layout gives.
//!
//! `auto` is no number to blend with. A [`Fit`] therefore has layout run once
//! with the style the element is heading for, takes the size from there, and
//! holds the element at the size in between by its minimum and maximum. When it
//! arrives it lets go, and layout gives exactly what it was heading for.

use super::Timing;
use super::fields::Field;
use super::node::{Motion, Running};
use crate::style::Computed;
use std::time::{Duration, Instant};
use taffy::style::LengthPercentageAuto;

/// Goals that change faster than this move on their own, frame by frame. They
/// are followed without starting over, which would never arrive.
const STEADY: Duration = Duration::from_millis(60);

/// One side of an element on its way to a size only layout knows.
pub(crate) struct Fit {
    /// [`Field::Width`] or [`Field::Height`].
    pub field: Field,
    timing: Timing,
    from: f32,
    speed: Option<Vec<f32>>,
    /// `None` until layout has told the goal.
    run: Option<Running>,
    /// When the goal last changed.
    changed: Option<Instant>,
}

impl Fit {
    pub fn new(field: Field, from: f32, speed: Option<Vec<f32>>, timing: Timing) -> Self {
        Self {
            field,
            timing,
            from,
            speed,
            run: None,
            changed: None,
        }
    }

    pub fn value(&self) -> f32 {
        let value = self.run.as_ref().and_then(|run| run.value().first());
        value.copied().unwrap_or(self.from)
    }

    pub fn speed(&self) -> Option<Vec<f32>> {
        match &self.run {
            Some(run) => Some(run.speed().to_vec()),
            None => self.speed.clone(),
        }
    }

    pub fn goal(&self) -> Option<f32> {
        self.run.as_ref()?.target().first().copied()
    }

    /// Heads for what layout gave. `false` if it is there already.
    pub fn aim(&mut self, size: (f32, f32), now: Option<Instant>) -> bool {
        let to = match self.field {
            Field::Width => size.0,
            _ => size.1,
        };
        let same = |a: f32| (a - to).abs() <= 0.01;
        match &mut self.run {
            Some(run) => {
                if run.target().first().is_some_and(|&goal| same(goal)) {
                    return true;
                }
                let last = std::mem::replace(&mut self.changed, now);
                let creeping = last
                    .zip(now)
                    .is_some_and(|(last, now)| now.saturating_duration_since(last) < STEADY);
                if creeping {
                    run.bend(to);
                    return true;
                }
            }
            None if same(self.from) => return false,
            None => {}
        }
        self.run = Some(Running::new(
            vec![self.value()],
            vec![to],
            self.speed(),
            now,
            self.timing,
        ));
        true
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        self.run
            .as_mut()
            .is_none_or(|run| run.tick(now, self.field.rest()))
    }

    pub fn motion(&self, now: Instant) -> Motion {
        self.run
            .as_ref()
            .map_or(Motion::Moving, |run| run.motion(now))
    }

    /// Holds a style at the size in between.
    pub fn hold(&self, style: &mut Computed) {
        let size = LengthPercentageAuto::length(self.value().max(0.0));
        let layout = &mut *style.layout;
        match self.field {
            Field::Width => (layout.min_size.width, layout.max_size.width) = (size, size),
            _ => (layout.min_size.height, layout.max_size.height) = (size, size),
        }
    }
}
