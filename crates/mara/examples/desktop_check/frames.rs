//! When frames were handed to the screen, for the steps that judge movement.

use mara::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// More than 1/60 s, as waiting for the screen is never exact, and less than a frame left out.
const SLOW: f32 = 20.0;
/// Longer than this, nobody was moving anything.
const PAUSE: f32 = 250.0;

#[derive(Clone, Default)]
pub struct Frames(Rc<Inner>);

#[derive(Default)]
struct Inner {
    count: Cell<u64>,
    backend: Cell<Option<PresentBackend>>,
    /// Begun and handed over.
    times: RefCell<VecDeque<(Instant, Instant)>>,
}

impl Frames {
    pub fn presented(&self, frame: FramePresented) {
        self.0.count.set(frame.frame_number);
        self.0.backend.set(Some(frame.backend));
        let mut times = self.0.times.borrow_mut();
        if times.len() == 3000 {
            times.pop_front();
        }
        times.push_back((frame.started_at, frame.submitted_at));
    }

    pub fn count(&self) -> u64 {
        self.0.count.get()
    }

    pub fn backend(&self) -> Option<PresentBackend> {
        self.0.backend.get()
    }

    /// The frames from one moment to another.
    pub fn between(&self, from: Instant, to: Instant) -> Pace {
        let times = self.0.times.borrow();
        let inside = times
            .iter()
            .filter(|(_, done)| (from..=to).contains(done))
            .copied();
        Pace::of(inside)
    }
}

/// How evenly frames followed each other. Times in milliseconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pace {
    gaps: Vec<f32>,
    work: Vec<f32>,
}

impl Pace {
    fn of(frames: impl Iterator<Item = (Instant, Instant)>) -> Self {
        let ms = |d: Duration| d.as_secs_f32() * 1000.0;
        let mut pace = Self::default();
        let mut last: Option<Instant> = None;
        for (begun, done) in frames {
            pace.work.push(ms(done.saturating_duration_since(begun)));
            if let Some(last) = last.replace(done) {
                let gap = ms(done.saturating_duration_since(last));
                if gap < PAUSE {
                    pace.gaps.push(gap);
                }
            }
        }
        pace
    }

    pub fn add(&mut self, more: Self) {
        self.gaps.extend(more.gaps);
        self.work.extend(more.work);
    }

    /// The share of frames that came later than 60 in a second need.
    pub fn slow(&self) -> f32 {
        let slow = self.gaps.iter().filter(|&&gap| gap > SLOW).count();
        slow as f32 / self.gaps.len().max(1) as f32
    }

    pub fn enough(&self) -> bool {
        self.gaps.len() >= 10
    }

    pub fn words(&self) -> String {
        let middle = |list: &[f32]| {
            let mut list = list.to_vec();
            list.sort_by(f32::total_cmp);
            list.get(list.len() / 2).copied().unwrap_or(0.0)
        };
        let longest = self.gaps.iter().copied().fold(0.0, f32::max);
        format!(
            "{} frames, {:.0} % slower than 60 per second, usually {:.1} ms apart, at most \
             {longest:.1} ms, {:.1} ms of work each",
            self.work.len(),
            self.slow() * 100.0,
            middle(&self.gaps),
            middle(&self.work),
        )
    }
}

#[cfg(test)]
#[test]
fn a_late_frame_counts_and_a_pause_does_not() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let pace = Pace::of(
        [0, 16, 32, 72, 88, 2000, 2016]
            .map(|ms| (at(ms), at(ms + 2)))
            .into_iter(),
    );
    assert_eq!(pace.gaps.len(), 5);
    assert_eq!(pace.slow(), 0.2);
    assert!(
        pace.words().starts_with("7 frames, 20 % slower"),
        "{}",
        pace.words()
    );
}
