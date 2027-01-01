//! Movements of a file: which numbers of which nodes they change, and what those are at a time.

use super::buffers::Source;
use super::data::FileNode;
use super::error::{Result, broken, too_large};
use super::json::Value;
use crate::math::{Turn, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Clip {
    pub name: Arc<str>,
    /// Seconds.
    pub length: f32,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What {
    At,
    Turn,
    Size,
    /// How much of each shape key shows.
    Keys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Stays until the next one.
    Step,
    Linear,
    /// Each value has the slope before it and the one after it beside it.
    Curve,
}

/// The values one thing of one node has over time.
#[derive(Debug)]
pub(crate) struct Track {
    /// Among the nodes of the model.
    pub node: usize,
    pub what: What,
    way: Way,
    times: Arc<[f32]>,
    values: Arc<[f32]>,
    /// Numbers of one value.
    pub wide: usize,
}

impl Track {
    /// Adds what it is at `time`, `weight` times, to as many numbers as it is wide.
    pub fn add(&self, time: f32, weight: f32, out: &mut [f32]) {
        let (times, wide) = (&self.times, self.wide);
        let group = if self.way == Way::Curve {
            3 * wide
        } else {
            wide
        };
        // The value of a key, or its slope before or after it.
        let value = |key: usize, part: usize| &self.values[key * group + part * wide..][..wide];
        let own = usize::from(self.way == Way::Curve);
        let after = times.partition_point(|t| *t <= time);
        let (from, to) = (after.saturating_sub(1), after.min(times.len() - 1));
        let span = times[to] - times[from];
        let p = if span > 0.0 && self.way != Way::Step {
            ((time - times[from]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (a, b) = (value(from, own), value(to, own));
        let mut now = [0.0; 4];
        if self.what == What::Turn {
            now.copy_from_slice(a);
            if p > 0.0 && self.way == Way::Linear {
                now = between(now, [b[0], b[1], b[2], b[3]], p);
            } else if p > 0.0 {
                for (i, now) in now.iter_mut().enumerate() {
                    *now = curve([a[i], value(from, 2)[i], value(to, 0)[i], b[i]], p, span);
                }
            }
            let now = Turn::from_numbers(now).numbers();
            // A turn and its negative are the same; those added have to point the same way.
            let dot: f32 = now.iter().zip(&*out).map(|(a, b)| a * b).sum();
            let weight = if dot < 0.0 { -weight } else { weight };
            for (out, now) in out.iter_mut().zip(now) {
                *out += now * weight;
            }
            return;
        }
        for (i, out) in out.iter_mut().enumerate().take(wide) {
            let now = match self.way {
                Way::Curve if p > 0.0 => {
                    curve([a[i], value(from, 2)[i], value(to, 0)[i], b[i]], p, span)
                }
                _ => a[i] + (b[i] - a[i]) * p,
            };
            *out += now * weight;
        }
    }
}

/// From one value to the next, which have these slopes after and before them.
fn curve([a, leaves, arrives, b]: [f32; 4], p: f32, span: f32) -> f32 {
    let (p2, p3) = (p * p, p * p * p);
    (2.0 * p3 - 3.0 * p2 + 1.0) * a
        + (p3 - 2.0 * p2 + p) * span * leaves
        + (3.0 * p2 - 2.0 * p3) * b
        + (p3 - p2) * span * arrives
}

/// The turn a part `p` of the way from `a` to `b`, the short way around at an even speed.
fn between(a: [f32; 4], b: [f32; 4], p: f32) -> [f32; 4] {
    let dot: f32 = a.iter().zip(b).map(|(a, b)| a * b).sum();
    let side = if dot < 0.0 { -1.0 } else { 1.0 };
    let angle = (dot * side).min(1.0).acos();
    let (from, to) = if angle > 1e-3 {
        let whole = angle.sin();
        (((1.0 - p) * angle).sin() / whole, (p * angle).sin() / whole)
    } else {
        (1.0 - p, p)
    };
    std::array::from_fn(|i| a[i] * from + b[i] * to * side)
}

/// Reads all movements. `numbers` says where the nodes of the file are among `nodes`.
pub(super) fn read(
    source: &Source,
    numbers: &[Option<usize>],
    nodes: &[FileNode],
) -> Result<Vec<Clip>> {
    let mut known: HashMap<(usize, usize), Arc<[f32]>> = HashMap::new();
    let mut floats = |index: usize, wide: usize| -> Result<Arc<[f32]>> {
        if let Some(known) = known.get(&(index, wide)) {
            return Ok(Arc::clone(known));
        }
        let read: Arc<[f32]> = source.floats(index, wide)?.into();
        known.insert((index, wide), Arc::clone(&read));
        Ok(read)
    };
    let mut clips = Vec::new();
    for (number, clip) in source.json.list("animations").iter().enumerate() {
        let wrong = |what: &str| broken(format!("animation {number} {what}"));
        let samplers = clip.list("samplers");
        let (mut tracks, mut length) = (Vec::new(), 0.0_f32);
        if clip.list("channels").len() > 1 << 16 {
            return Err(too_large(format!(
                "animation {number} has over 65536 channels"
            )));
        }
        for channel in clip.list("channels") {
            let target = channel.get("target").unwrap_or(&Value::Null);
            let what = match target.text("path") {
                Some("translation") => What::At,
                Some("rotation") => What::Turn,
                Some("scale") => What::Size,
                Some("weights") => What::Keys,
                // Of an extension, which then goes on without it.
                _ => continue,
            };
            // One for a node that is in no scene moves nothing.
            let Some(node) = target.index("node")?.and_then(|n| *numbers.get(n)?) else {
                continue;
            };
            let sampler = channel.index("sampler")?.and_then(|s| samplers.get(s));
            let sampler = sampler.ok_or_else(|| wrong("has no values for a channel"))?;
            let input = sampler
                .index("input")?
                .ok_or_else(|| wrong("has no times"))?;
            let output = sampler
                .index("output")?
                .ok_or_else(|| wrong("has no values"))?;
            let way = match sampler.text("interpolation") {
                None | Some("LINEAR") => Way::Linear,
                Some("STEP") => Way::Step,
                Some("CUBICSPLINE") => Way::Curve,
                Some(_) => return Err(wrong("moves in an unknown way")),
            };
            let times = floats(input, 1)?;
            if times.is_empty() || !times.is_sorted() || times[0] < 0.0 {
                return Err(wrong("has times that do not run forward"));
            }
            let (each, wide) = match what {
                What::Keys => {
                    let shapes = nodes[node].shapes.iter();
                    (
                        1,
                        shapes.filter_map(|s| Some(s.keys.as_ref()?.count())).max(),
                    )
                }
                What::Turn => (4, Some(4)),
                What::At | What::Size => (3, Some(3)),
            };
            let Some(wide) = wide else {
                continue;
            };
            let values = floats(output, each)?;
            let group = if way == Way::Curve { 3 * wide } else { wide };
            if values.len() < times.len() * group {
                return Err(wrong("has fewer values than times"));
            }
            length = times.last().map_or(length, |last| length.max(*last));
            tracks.push(Track {
                node,
                what,
                way,
                times,
                values,
                wide,
            });
        }
        let name = clip.text("name");
        clips.push(Clip {
            name: name.map_or_else(|| number.to_string().into(), Arc::from),
            length,
            tracks,
        });
    }
    Ok(clips)
}

/// What clips move on one node, collected with their weights.
#[derive(Clone, Debug, Default)]
pub(super) struct Pose {
    pub at: Sum<3>,
    pub turn: Sum<4>,
    pub size: Sum<3>,
}

/// A sum of values, and of how much they weigh.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sum<const N: usize> {
    pub total: [f32; N],
    pub weight: f32,
}

impl<const N: usize> Default for Sum<N> {
    fn default() -> Self {
        Self {
            total: [0.0; N],
            weight: 0.0,
        }
    }
}

impl<const N: usize> Sum<N> {
    /// The mean. What is missing to a whole is taken from `rest`.
    fn mean(mut self, rest: [f32; N], turn: bool) -> Option<[f32; N]> {
        if self.weight <= 0.0 {
            return None;
        }
        let missing = (1.0 - self.weight).max(0.0);
        let dot: f32 = self.total.iter().zip(rest).map(|(a, b)| a * b).sum();
        let missing_side = if turn && dot < 0.0 { -missing } else { missing };
        for (total, rest) in self.total.iter_mut().zip(rest) {
            *total = (*total + rest * missing_side) / (self.weight + missing);
        }
        Some(self.total)
    }
}

impl Pose {
    pub fn add(&mut self, track: &Track, time: f32, weight: f32) {
        fn to<const N: usize>(sum: &mut Sum<N>, track: &Track, time: f32, weight: f32) {
            track.add(time, weight, &mut sum.total);
            sum.weight += weight;
        }
        match track.what {
            What::At => to(&mut self.at, track, time, weight),
            What::Turn => to(&mut self.turn, track, time, weight),
            What::Size => to(&mut self.size, track, time, weight),
            What::Keys => {}
        }
    }

    /// Where a node is that rests as `rest` says.
    pub fn of(&self, rest: &FileNode) -> (Vec3, Turn, Vec3) {
        let at = self.at.mean(rest.at.array(), false);
        let turn = self.turn.mean(rest.turn.numbers(), true);
        let size = self.size.mean(rest.size.array(), false);
        (
            at.map_or(rest.at, Vec3::from),
            turn.map_or(rest.turn, Turn::from_numbers),
            size.map_or(rest.size, Vec3::from),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(what: What, way: Way, times: &[f32], values: &[f32], wide: usize) -> Track {
        Track {
            node: 0,
            what,
            way,
            times: times.into(),
            values: values.into(),
            wide,
        }
    }

    fn at<const N: usize>(track: &Track, time: f32) -> [f32; N] {
        let mut out = [0.0; N];
        track.add(time, 1.0, &mut out);
        out.map(|v| (v * 1e4).round() / 1e4)
    }

    #[test]
    fn values_between_keys_follow_the_way_given() {
        let values = [0.0, 0.0, 0.0, 4.0, 8.0, 0.0];
        let linear = track(What::At, Way::Linear, &[1.0, 3.0], &values, 3);
        for (time, want) in [(0.0, 0.0), (1.0, 0.0), (1.5, 1.0), (3.0, 4.0), (9.0, 4.0)] {
            assert_eq!(at(&linear, time), [want, want * 2.0, 0.0], "{time}");
        }
        let step = track(What::At, Way::Step, &[1.0, 3.0], &values, 3);
        assert_eq!(at(&step, 2.9), [0.0; 3]);
        assert_eq!(at(&step, 3.0), [4.0, 8.0, 0.0]);
        // Slope, value, slope of each key. Halfway: the mean, and an eighth of the span times
        // the difference of the slopes: 1 + 2 / 8 * (3 - -1).
        let values = [0.0, 0.0, 3.0, -1.0, 2.0, 0.0];
        let curve = track(What::Keys, Way::Curve, &[0.0, 2.0], &values, 1);
        assert_eq!(at(&curve, 1.0), [2.0]);
        assert_eq!(at(&curve, 0.0), [0.0]);
        assert_eq!(at(&curve, 2.0), [2.0]);
        let one = track(What::Keys, Way::Linear, &[0.5], &[7.0], 1);
        assert_eq!((at(&one, 0.0), at(&one, 2.0)), ([7.0], [7.0]));
    }

    #[test]
    fn turns_take_the_short_way_at_an_even_speed() {
        let quarter = Turn::z(90.0).numbers();
        // The same turn with all signs changed.
        let values: Vec<f32> = Turn::NONE
            .numbers()
            .into_iter()
            .chain(quarter.map(|v| -v))
            .collect();
        let track = track(What::Turn, Way::Linear, &[0.0, 1.0], &values, 4);
        for (time, degrees) in [(0.25, 22.5), (0.5, 45.0), (1.0, 90.0)] {
            let mut out = [0.0; 4];
            track.add(time, 1.0, &mut out);
            let x = Turn::from_numbers(out).apply(Vec3::new(1.0, 0.0, 0.0));
            let want = Turn::z(degrees).apply(Vec3::new(1.0, 0.0, 0.0));
            assert!((x - want).length() < 1e-5, "{time} {x:?}");
        }
    }

    #[test]
    fn clips_are_mixed_by_weight_and_filled_up_from_rest() {
        let rest = FileNode {
            name: None,
            parent: None,
            at: Vec3::new(10.0, 0.0, 0.0),
            turn: Turn::NONE,
            size: Vec3::ONE,
            fixed: None,
            shapes: Vec::new(),
            weights: Arc::from([]),
        };
        let to = |x: f32| track(What::At, Way::Linear, &[0.0], &[x, 0.0, 0.0], 3);
        let turned = track(What::Turn, Way::Linear, &[0.0], &Turn::y(80.0).numbers(), 4);
        let x = |weights: [f32; 2]| {
            let mut pose = Pose::default();
            pose.add(&to(0.0), 0.0, weights[0]);
            pose.add(&to(4.0), 0.0, weights[1]);
            pose.of(&rest).0.x
        };
        assert_eq!(x([1.0, 0.0]), 0.0);
        assert_eq!(x([0.25, 0.75]), 3.0);
        assert_eq!(x([2.0, 2.0]), 2.0);
        assert_eq!(x([0.0, 0.5]), 7.0);
        assert_eq!(x([0.0, 0.0]), 10.0);
        let mut pose = Pose::default();
        pose.add(&turned, 0.0, 0.5);
        let half = pose.of(&rest).1.apply(Vec3::new(1.0, 0.0, 0.0));
        let want = Turn::y(40.0).apply(Vec3::new(1.0, 0.0, 0.0));
        assert!((half - want).length() < 1e-5);
    }
}
