//! Bounded waveform-similarity overlap/add for interleaved PCM. The same
//! offset is applied to all channels, preserving their relative phase.

use std::collections::VecDeque;

pub(super) struct Stretch {
    channels: usize,
    hop: usize,
    search: usize,
    speed: f64,
    input: VecDeque<f32>,
    output: VecDeque<f32>,
    tail: Vec<f32>,
    /// Nominal analysis position relative to the remaining input. Search
    /// offsets never feed back into it, so they cannot cause clock drift.
    cursor: f64,
    received: u64,
    generated: u64,
}

impl Stretch {
    pub(super) fn new(rate: u32, channels: usize, speed: f32) -> Self {
        Self {
            channels,
            hop: (rate / 100) as usize,
            search: (rate / 250) as usize,
            speed: f64::from(speed),
            input: VecDeque::new(),
            output: VecDeque::new(),
            tail: Vec::new(),
            cursor: 0.0,
            received: 0,
            generated: 0,
        }
    }

    pub(super) fn push(&mut self, values: impl ExactSizeIterator<Item = f32>) {
        self.received += (values.len() / self.channels) as u64;
        self.input.extend(values);
    }

    pub(super) fn buffered(&self) -> usize {
        self.input.len() / self.channels
    }

    pub(super) fn take(&mut self, frames: usize, end: bool, out: &mut Vec<f32>) {
        out.clear();
        let count = frames * self.channels;
        if self.speed == 1.0 {
            let count = count.min(self.input.len());
            out.extend(self.input.drain(..count));
            return;
        }
        while self.output.len() < count && self.grain(end) {}
        let count = count.min(self.output.len());
        out.extend(self.output.drain(..count));
    }

    pub(super) fn drained(&self, end: bool) -> bool {
        end && self.output.is_empty()
            && if self.speed == 1.0 {
                self.input.is_empty()
            } else {
                self.generated >= (self.received as f64 / self.speed).ceil() as u64
            }
    }

    fn grain(&mut self, end: bool) -> bool {
        let buffered = self.buffered();
        let expected = self.cursor.round() as usize;
        let hi = if self.tail.is_empty() {
            expected
        } else {
            expected + self.search
        };
        let want = hi + self.hop * 2;
        if want > buffered && !end {
            return false;
        }
        let target = (self.received as f64 / self.speed).ceil() as u64;
        let emit = (target.saturating_sub(self.generated) as usize).min(self.hop);
        if emit == 0 {
            return false;
        }
        let first = self.tail.is_empty();
        let best = if first {
            expected
        } else {
            self.match_offset(expected.saturating_sub(self.search), hi)
        };
        for frame in 0..emit {
            let blend = if first {
                1.0
            } else {
                frame as f32 / self.hop as f32
            };
            for channel in 0..self.channels {
                let offset = frame * self.channels + channel;
                let old = self.tail.get(offset).copied().unwrap_or_default();
                let new = self
                    .input
                    .get(best * self.channels + offset)
                    .copied()
                    .unwrap_or_default();
                self.output.push_back(old + (new - old) * blend);
            }
        }
        self.tail.clear();
        let start = (best + self.hop) * self.channels;
        self.tail.extend(
            (start..start + self.hop * self.channels)
                .map(|index| self.input.get(index).copied().unwrap_or_default()),
        );
        self.generated += emit as u64;
        self.cursor += self.hop as f64 * self.speed;
        let discard = (self.cursor.floor() as usize)
            .saturating_sub(self.search + 1)
            .min(buffered);
        self.input.drain(..discard * self.channels);
        self.cursor -= discard as f64;
        true
    }

    fn match_offset(&self, lo: usize, hi: usize) -> usize {
        // Coarse correlation on one in four time samples, then refine within
        // that stride. Energy normalization avoids matching by loudness alone.
        let score = |start: usize| {
            let mut cross = 0.0;
            let mut power = 0.0;
            for frame in (0..self.hop).step_by(4) {
                for channel in 0..self.channels {
                    let offset = frame * self.channels + channel;
                    let a = self.tail[offset];
                    let b = self
                        .input
                        .get(start * self.channels + offset)
                        .copied()
                        .unwrap_or_default();
                    cross += a * b;
                    power += b * b;
                }
            }
            cross / (power + 1e-12).sqrt()
        };
        let mut best = lo + (hi - lo) / 2;
        let mut highest = score(best);
        for offset in (lo..=hi).step_by(4) {
            let candidate = score(offset);
            if candidate > highest {
                (best, highest) = (offset, candidate);
            }
        }
        for offset in best.saturating_sub(3).max(lo)..=(best + 3).min(hi) {
            let candidate = score(offset);
            if candidate > highest {
                (best, highest) = (offset, candidate);
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_changes_duration_without_changing_tone() {
        let rate = 48_000;
        for speed in [0.25, 0.5, 1.0, 1.25, 2.0, 4.0] {
            let mut stretch = Stretch::new(rate, 1, speed);
            let tone =
                (0..rate).map(|n| (std::f32::consts::TAU * 440.0 * n as f32 / rate as f32).sin());
            stretch.push(tone);
            let mut output = Vec::new();
            stretch.take(rate as usize * 4, true, &mut output);
            let want = (f64::from(rate) / f64::from(speed)).ceil() as usize;
            assert_eq!(output.len(), want, "{speed}x");
            let center = &output[1000..want - 1000];
            let crossings = center
                .windows(2)
                .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
                .count();
            let hz = crossings as f32 * rate as f32 / center.len() as f32;
            assert!((hz - 440.0).abs() < 12.0, "{speed}x: {hz} Hz");
        }
    }
}
