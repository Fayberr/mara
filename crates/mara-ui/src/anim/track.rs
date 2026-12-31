//! One running animation over a list of numbers.

use super::{Curve, Timing};
use std::time::{Duration, Instant};

/// Nothing runs longer than this, so an undamped spring cannot keep the loop awake.
const LIMIT: Duration = Duration::from_secs(30);

pub(crate) struct Track {
    from: Vec<f32>,
    to: Vec<f32>,
    /// Speed per second when this track replaced a running one.
    speed: Option<Vec<f32>>,
    /// The frame time it started at. A track made between frames has none yet
    /// and takes the first frame that samples it.
    start: Option<Instant>,
    timing: Timing,
}

/// Where a track is at one instant.
pub(crate) struct Sample {
    pub value: Vec<f32>,
    pub speed: Vec<f32>,
    /// The value is exactly the target and will not change again.
    pub done: bool,
}

impl Track {
    pub fn new(
        from: Vec<f32>,
        to: Vec<f32>,
        speed: Option<Vec<f32>>,
        start: Option<Instant>,
        timing: Timing,
    ) -> Self {
        let speed = speed.filter(|s| s.len() == to.len());
        Self {
            from,
            to,
            speed,
            start,
            timing,
        }
    }

    /// Moves the whole run, when what it measures from has moved.
    pub fn shift(&mut self, delta: &[f32]) {
        for (value, d) in self.from.iter_mut().zip(delta) {
            *value += d;
        }
        for (value, d) in self.to.iter_mut().zip(delta) {
            *value += d;
        }
    }

    pub fn target(&self) -> &[f32] {
        &self.to
    }

    /// Heads elsewhere without starting over: it still arrives on time.
    pub fn bend(&mut self, to: Vec<f32>) {
        self.to = to;
    }

    /// The start and the delay after it, once started.
    pub fn waits_from(&self) -> Option<(Instant, Duration)> {
        Some((self.start?, self.timing.delay))
    }

    /// `rest` is the distance from the target that can no longer be seen.
    pub fn sample(&mut self, now: Instant, rest: f32) -> Sample {
        let elapsed = now.saturating_duration_since(*self.start.get_or_insert(now));
        let Some(run) = elapsed.checked_sub(self.timing.delay) else {
            return Sample {
                value: self.from.clone(),
                speed: self
                    .speed
                    .clone()
                    .unwrap_or_else(|| vec![0.0; self.from.len()]),
                done: false,
            };
        };
        let arrived = || Sample {
            value: self.to.clone(),
            speed: vec![0.0; self.to.len()],
            done: true,
        };
        if run >= LIMIT {
            return arrived();
        }
        let count = self.from.len();
        let mut value = Vec::with_capacity(count);
        let mut speed = Vec::with_capacity(count);
        let t = run.as_secs_f32();
        match self.timing.curve {
            Curve::Tween(duration, ease) => {
                let total = duration.as_secs_f32();
                if t >= total {
                    return arrived();
                }
                let p = t / total;
                let (y, slope) = ease.at(p);
                let (_, first_slope) = ease.at(0.0);
                for i in 0..count {
                    let span = self.to[i] - self.from[i];
                    let mut x = self.from[i] + span * y;
                    let mut v = span * slope / total;
                    if let Some(old) = self.speed.as_ref().filter(|_| !ease.jumps()) {
                        // A cubic that starts with the old speed and fades
                        // out, so that interrupting never makes a kink.
                        let extra = old[i] - span * first_slope / total;
                        x += extra * total * p * (1.0 - p) * (1.0 - p);
                        v += extra * (1.0 - p) * (1.0 - 3.0 * p);
                    }
                    value.push(x);
                    speed.push(v);
                }
            }
            Curve::Spring(spring) => {
                let mut still = true;
                for i in 0..count {
                    let v0 = self.speed.as_ref().map_or(0.0, |s| s[i]);
                    let (x, v) = spring.at(self.from[i] - self.to[i], v0, t);
                    still &= x.abs() < rest && v.abs() < rest * 10.0;
                    value.push(self.to[i] + x);
                    speed.push(v);
                }
                if still {
                    return arrived();
                }
            }
        }
        Sample {
            value,
            speed,
            done: false,
        }
    }
}
