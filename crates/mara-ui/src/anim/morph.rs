//! One element taking the place of another, or its own new place: where it is shown meanwhile,
//! and the old picture that fades into the new one.

use super::node::{Motion, Running};
use super::{NodeAnim, Start, Timing};
use crate::anim::fields::Field;
use crate::anim::value::align;
use crate::style::{Computed, ImageFit, Inherited};
use mara_scene::{Image, Op};
use mara_types::{Affine, Point, Rect, Size};
use std::time::Instant;

/// Where an element is painted: `affine` takes its border box `rect` to the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub affine: Affine,
    pub rect: Rect,
}

impl Pose {
    fn center(&self) -> Point {
        self.affine.transform_point(self.rect.center())
    }

    /// How much larger the window shows it, across and down.
    fn scale(&self) -> (f32, f32) {
        let [a, b, c, d, _, _] = self.affine.0;
        let across = a.hypot(b).max(1e-4);
        (across, ((a * d - b * c).abs() / across).max(1e-4))
    }

    fn angle(&self) -> f32 {
        let [a, b, ..] = self.affine.0;
        b.atan2(a)
    }
}

/// Where a movement starts.
#[derive(Clone, Debug)]
pub(crate) struct Origin {
    pub pose: Pose,
    /// Of a text, whose letters keep their proportions instead of its box.
    pub font: Option<f32>,
    /// The place of the content in its box that stays put while it is scaled.
    pub anchor: Point,
    pub speed: Option<Vec<f32>>,
}

/// The picture of the old content, fading out.
pub(crate) struct Ghost {
    /// As it was painted in the window, in device pixels.
    pub ops: Vec<Op>,
    /// What `ops` cover, in logical pixels.
    pub area: Rect,
    /// A picture is fitted into the moving box again instead.
    pub image: Option<(Image, ImageFit)>,
    /// From the window to the content around its anchor.
    pub back: Affine,
    /// The box itself is in `ops`, as its background cannot change gradually.
    pub whole: bool,
    /// How many movements this picture was itself taken from while they ran.
    pub depth: u8,
    /// What it is scaled by where the new content has its own size. Known once it has begun.
    zoom: Option<f32>,
}

/// The state of a movement in one frame, as differences from the final place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shown {
    pub shift: Point,
    pub grow: Size,
    /// In radians.
    pub turn: f32,
    /// The scale of the content.
    pub zoom: f32,
    /// How much of the old picture is left.
    pub fade: f32,
    /// How far the anchor of the content is from its final place in the box.
    pub anchor: Point,
}

/// Turns, scales and shares change visibly in far smaller steps than pixels.
const FINE: f32 = 200.0;

enum State {
    /// The first painting tells where it goes.
    Waiting(Origin),
    Running(Running),
}

pub(crate) struct Morph {
    state: State,
    timing: Timing,
    /// Painted above everything in the window instead of in its parent.
    pub lifted: bool,
    /// Text that turns into text: the letters change their size, not their proportions.
    pub text: bool,
    pub ghost: Option<Ghost>,
    /// The content is the same as before. It is neither scaled nor faded, but laid out for the size
    /// the box has in each frame.
    pub laid: bool,
}

/// An angle as the shorter way round.
fn short_way(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

impl Morph {
    pub fn new(origin: Origin, timing: Timing, lifted: bool, ghost: Option<Ghost>) -> Self {
        Self {
            text: origin.font.is_some(),
            state: State::Waiting(origin),
            timing,
            lifted,
            ghost,
            laid: false,
        }
    }

    /// For content that only has to be laid out for another size.
    pub fn laid(origin: Origin, timing: Timing, lifted: bool) -> Self {
        let origin = Origin {
            font: None,
            anchor: Point::ZERO,
            ..origin
        };
        Self {
            laid: true,
            ..Self::new(origin, timing, lifted, None)
        }
    }

    /// The size the box is shown at, where `rest` is its final one.
    pub fn present_size(&self, rest: Size) -> Size {
        let grow = match &self.state {
            // Nothing is known yet of how the new one is scaled from outside.
            State::Waiting(from) => {
                let (across, down) = from.pose.scale();
                let was = from.pose.rect;
                return Size::new(was.width * across, was.height * down);
            }
            State::Running(_) => self.shown().map_or(Size::ZERO, |s| s.grow),
        };
        Size::new(
            (rest.width + grow.width).max(0.0),
            (rest.height + grow.height).max(0.0),
        )
    }

    pub fn waits(&self) -> bool {
        matches!(self.state, State::Waiting(_))
    }

    /// Takes up the final place, which has to be known to begin.
    pub fn begin(&mut self, to: Pose, font: Option<f32>, anchor: Point, now: Option<Instant>) {
        let State::Waiting(from) = &self.state else {
            return;
        };
        let (old, new) = (from.pose.scale(), to.scale());
        let (a, b) = (from.pose.center(), to.center());
        let larger = (old.0 / new.0, old.1 / new.1);
        let width = from.pose.rect.width * larger.0;
        let zoom = match (from.font, font) {
            _ if self.laid => 1.0,
            (Some(was), Some(is)) if is > 0.0 => was / is * larger.0,
            _ if to.rect.width > 0.0 => width / to.rect.width,
            _ => 1.0,
        }
        .max(1e-3);
        let fade = if self.ghost.is_some() { FINE } else { 0.0 };
        let start = vec![
            a.x - b.x,
            a.y - b.y,
            width - to.rect.width,
            from.pose.rect.height * larger.1 - to.rect.height,
            short_way(from.pose.angle() - to.angle()) * FINE,
            (zoom - 1.0) * FINE,
            fade,
            from.anchor.x * larger.0 - anchor.x,
            from.anchor.y * larger.1 - anchor.y,
        ];
        if let Some(ghost) = &mut self.ghost {
            ghost.zoom.get_or_insert(larger.0 / zoom);
        }
        let rest = vec![0.0; start.len()];
        let run = Running::new(start, rest, from.speed.clone(), now, self.timing);
        self.state = State::Running(run);
    }

    pub fn shown(&self) -> Option<Shown> {
        let State::Running(run) = &self.state else {
            return None;
        };
        let v = run.value();
        Some(Shown {
            shift: Point::new(v[0], v[1]),
            grow: Size::new(v[2], v[3]),
            turn: v[4] / FINE,
            zoom: (1.0 + v[5] / FINE).max(1e-3),
            fade: (v[6] / FINE).clamp(0.0, 1.0),
            anchor: Point::new(v[7], v[8]),
        })
    }

    /// The speed to go on with. The old picture of the next movement starts at rest.
    pub fn speed(&self) -> Option<Vec<f32>> {
        let State::Running(run) = &self.state else {
            return None;
        };
        let mut speed = run.speed().to_vec();
        speed[6] = 0.0;
        Some(speed)
    }

    /// `false` once it has arrived.
    pub fn tick(&mut self, now: Instant) -> bool {
        match &mut self.state {
            State::Waiting(_) => true,
            State::Running(run) => run.tick(now, 0.05),
        }
    }

    pub fn motion(&self, now: Instant) -> Motion {
        match &self.state {
            State::Waiting(_) => Motion::Moving,
            State::Running(run) => run.motion(now),
        }
    }
}

impl Ghost {
    pub fn new(ops: Vec<Op>, area: Rect, pose: Pose, anchor: Point) -> Self {
        let at = pose.rect.origin();
        let back = Affine::translate(-at.x - anchor.x, -at.y - anchor.y);
        Self {
            ops,
            area,
            image: None,
            // A box without an extent shows nothing that could be taken back.
            back: back * pose.affine.inverse().unwrap_or(Affine::IDENTITY),
            whole: false,
            depth: 0,
            zoom: None,
        }
    }

    /// From the old picture in the window to where it is shown: `affine` takes the moving box
    /// to the window, and `anchor` is in it.
    pub fn place(&self, affine: Affine, anchor: Point, zoom: f32) -> Affine {
        let k = self.zoom.unwrap_or(1.0) * zoom;
        affine * Affine::translate(anchor.x, anchor.y) * Affine::scale(k, k) * self.back
    }
}

/// What the box itself goes through on the way. The rest is in the pictures.
const BOX: &[Field] = &[
    Field::Bg,
    Field::BorderColor,
    Field::Radius,
    Field::Smoothing,
    Field::Oval,
    Field::Shadow,
    Field::Opacity,
    Field::Filter,
];

impl NodeAnim {
    /// Whether the background of one box can turn into that of another step by step.
    pub fn box_blends(old: &Computed, new: &Computed, parent: &Inherited) -> bool {
        let mut from = Field::Bg.resolve(old, parent);
        let mut to = Field::Bg.resolve(new, parent);
        !Field::Bg.changed(old, new) || align(&mut from, &mut to)
    }

    /// Lets the box look like `old` and turn into what it is, along with `morph`.
    pub fn morph(
        slot: &mut Option<Box<NodeAnim>>,
        computed: &mut Computed,
        old: Option<&Computed>,
        parent: &Inherited,
        start: Start,
        morph: Morph,
    ) {
        let anim = slot.get_or_insert_with(|| NodeAnim::new(computed.clone()));
        if let Some(old) = old {
            anim.take_over(old, parent, start, morph.timing, BOX);
        }
        anim.morph = Some(Box::new(morph));
        *computed = anim.shown();
    }
}
