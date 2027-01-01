//! Playing the movements of a model.

use super::clip::{Clip, Pose, What};
use super::load::ModelFile;
use super::shape::Keys;
use crate::element::Shared;
use crate::node::Node;
use crate::tree::{Id, Tree};
use mara_reactive::{Reactive, Scope, untrack, with_owner};
use mara_ui::{Animated, Keyframes, Playback, PlaybackExt};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How a movement of a model file is played. A name alone plays it over and over.
///
/// ```
/// use mara_3d::{Play, model, scene3d};
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn view(cx: Scope) -> Element {
///     let runs = cx.signal(false);
///     let share = animated(move || if runs.get() { 1.0 } else { 0.0 }, ms(300));
///     let wave = cx.playback();
///     wave.pause();
///     let robot = model("robot.glb")
///         // From walking to running within 300 milliseconds.
///         .play(Play::new("Walk").mix(move || 1.0 - share.get()))
///         .play(Play::new("Run").mix(share))
///         // Once for every click on the button.
///         .play(Play::new("Wave").once().on(wave));
///     column()
///         .child(scene3d().node(robot).size(300.0))
///         .child(row().child("Run").on_click(move || runs.update(|runs| *runs = !*runs)))
///         .child(row().child("Wave").on_click(move || wave.restart()))
/// }
/// # let ui = Ui::new(view, UiConfig::default());
/// ```
#[must_use = "it does nothing until a model plays it"]
pub struct Play {
    name: Arc<str>,
    on: Option<Playback>,
    once: bool,
    mix: Option<Box<dyn Fn() -> f32>>,
}

impl std::fmt::Debug for Play {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Play")
            .field("name", &self.name)
            .field("once", &self.once)
            .finish_non_exhaustive()
    }
}

impl From<&str> for Play {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl Play {
    /// The movement of this name, see [`ModelFile::clips`].
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            on: None,
            once: false,
            mix: None,
        }
    }

    /// Lets `playback` pause it, move it to a time and set its speed.
    pub fn on(mut self, playback: Playback) -> Self {
        self.on = Some(playback);
        self
    }

    /// Plays it one time and stays at its end.
    pub fn once(mut self) -> Self {
        self.once = true;
        self
    }

    /// How much of it shows, from 0 to 1. Movements of the same part are mixed by these shares,
    /// and what is missing to 1 is the model at rest.
    pub fn mix(mut self, share: impl Reactive<f32>) -> Self {
        self.mix = Some(Box::new(move || share.get()));
        self
    }
}

impl Node {
    /// Plays a movement of a model: give its name, or a [`Play`] to control it. Several at a time
    /// are mixed. Frames are asked for only while something moves and the scene is in view.
    pub fn play(mut self, play: impl Into<Play>) -> Self {
        if let Some(model) = self.of_model("play") {
            model.plays.push(play.into());
        }
        self
    }
}

impl ModelFile {
    /// The names of its movements and how long they take.
    pub fn clips(&self) -> impl Iterator<Item = (&str, Duration)> {
        let clips = self.0.clips.iter();
        clips.map(|c| (&*c.name, Duration::from_secs_f32(c.length)))
    }
}

/// One movement that runs.
struct Running {
    clip: usize,
    on: Playback,
    once: bool,
    mix: Option<Box<dyn Fn() -> f32>>,
}

/// A shape whose form changes.
struct Form {
    id: Id,
    node: usize,
    keys: Arc<Keys>,
}

/// Seconds since the start of a movement.
fn script(clip: &Clip, run: &Running) -> Animated<f32> {
    let length = Duration::from_secs_f32(clip.length);
    let script = Keyframes::new(length, [(0.0, 0.0), (1.0, clip.length)]);
    let script = if run.once { script } else { script.forever() };
    script.play_on(run.on)
}

impl Shared {
    /// Plays `plays` on the nodes `places` of a model.
    pub(super) fn play(
        self: &Rc<Self>,
        file: &ModelFile,
        plays: Vec<Play>,
        places: Vec<Id>,
        forms: Vec<(Id, usize, Arc<Keys>)>,
        cx: Scope,
    ) {
        let mut runs = Vec::new();
        for play in plays {
            let known = file.0.clips.iter().position(|c| c.name == play.name);
            let Some(clip) = known else {
                super::mount::missing("movement", &play.name, file.clips().map(|c| c.0));
                continue;
            };
            runs.push(Running {
                clip,
                on: play.on.unwrap_or_else(|| cx.playback()),
                once: play.once,
                mix: play.mix,
            });
        }
        if runs.is_empty() {
            return;
        }
        // One that ends has to do so whether it is seen or not. One that does not may wait, and
        // is where it would be when it is seen again.
        let ending: Vec<Option<Animated<f32>>> = runs
            .iter()
            .map(|run| {
                run.once
                    .then(|| with_owner(cx, || script(&file.0.clips[run.clip], run)))
            })
            .collect();
        let forms: Vec<Form> = forms
            .into_iter()
            .map(|(id, node, keys)| Form { id, node, keys })
            .collect();
        let (runs, forms, places) = (Rc::new(runs), Rc::new(forms), Rc::new(places));
        let (shared, file) = (Rc::clone(self), file.clone());
        let mut moving: Option<Scope> = None;
        cx.effect(move || {
            if let Some(old) = moving.take() {
                old.dispose();
            }
            if shared.asleep.get() {
                return;
            }
            let scope = cx.child_scope();
            moving = Some(scope);
            let times: Vec<Animated<f32>> = untrack(|| {
                let all = runs.iter().zip(&ending);
                let script = |run: &Running| script(&file.0.clips[run.clip], run);
                all.map(|(run, ending)| ending.unwrap_or_else(|| with_owner(scope, || script(run))))
                    .collect()
            });
            let (shared, file) = (Rc::clone(&shared), file.clone());
            let (runs, forms, places) = (Rc::clone(&runs), Rc::clone(&forms), Rc::clone(&places));
            let mut shown: Vec<Vec<f32>> = vec![Vec::new(); forms.len()];
            scope.effect(move || {
                let now: Vec<(&Clip, f32, f32)> = runs
                    .iter()
                    .zip(&times)
                    .map(|(run, time)| {
                        let share = run.mix.as_ref().map_or(1.0, |mix| mix());
                        let share = if share.is_finite() {
                            share.max(0.0)
                        } else {
                            0.0
                        };
                        (&file.0.clips[run.clip], time.get(), share)
                    })
                    .collect();
                shared.animate(|tree| {
                    let moved = pose(tree, &file, &places, &now);
                    let bent = bend(tree, &file, &forms, &mut shown, &now);
                    moved | bent
                });
            });
        });
    }
}

/// Puts the nodes where the movements say.
fn pose(tree: &mut Tree, file: &ModelFile, places: &[Id], now: &[(&Clip, f32, f32)]) -> bool {
    let mut poses: BTreeMap<usize, Pose> = BTreeMap::new();
    for (clip, time, share) in now {
        for track in clip.tracks.iter().filter(|t| t.what != What::Keys) {
            // Also without any share, so that it comes to rest.
            let pose = poses.entry(track.node).or_default();
            pose.add(track, *time, *share);
        }
    }
    let mut changed = false;
    for (node, pose) in poses {
        let rest = &file.0.nodes[node];
        // A matrix cannot be moved in parts, and files do not ask for it.
        if rest.fixed.is_some() {
            continue;
        }
        let (at, turn, size) = pose.of(rest);
        changed |= tree.set_at(places[node], at);
        changed |= tree.set_turn(places[node], turn);
        changed |= tree.set_size(places[node], size);
    }
    changed
}

/// Gives shapes with keys the form the movements say.
fn bend(
    tree: &mut Tree,
    file: &ModelFile,
    forms: &[Form],
    shown: &mut [Vec<f32>],
    now: &[(&Clip, f32, f32)],
) -> bool {
    let mut changed = false;
    for (form, shown) in forms.iter().zip(shown) {
        let rest = &file.0.nodes[form.node].weights;
        let count = form.keys.count();
        let (mut sum, mut all) = (vec![0.0; count], 0.0);
        for (clip, time, share) in now {
            let own = |t: &&_| -> bool {
                let t: &super::clip::Track = t;
                t.what == What::Keys && t.node == form.node
            };
            for track in clip.tracks.iter().filter(own) {
                track.add(*time, *share, &mut sum);
                all += share;
            }
        }
        let missing = (1.0 - all).max(0.0);
        for (i, sum) in sum.iter_mut().enumerate() {
            let rest = rest.get(i).copied().unwrap_or(0.0);
            *sum = (*sum + rest * missing) / (all + missing);
        }
        if *shown != sum {
            changed |= tree.set_mesh(form.id, form.keys.bent(&sum));
            *shown = sum;
        }
    }
    changed
}
