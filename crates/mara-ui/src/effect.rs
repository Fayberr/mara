//! Effects that the app writes: a small program for every pixel of an element.

use crate::style::Background;
use mara_scene::effect::{EffectCode, EffectCpu, EffectParam, ParamKind};
use mara_types::{Color, Point, SharedStr};
use std::panic::Location;
use std::sync::{Arc, OnceLock};

/// A program of your own that paints an element, changes how it looks, or changes what is
/// behind it. It is written in WGSL and runs on the graphics card for every pixel.
///
/// Make it once and use it for as many elements as you like, with
/// [`bg_effect`](crate::Styled::bg_effect), [`effect`](crate::Styled::effect) or
/// [`backdrop_effect`](crate::Styled::backdrop_effect). The program is one function,
/// `fn paint(at: Place) -> vec4<f32>`, that returns a color with straight alpha. It reads the
/// parameters as `params.name`, and `at` tells where it is: `at.pos` in logical pixels from
/// the corner of the element, `at.uv` the same from 0 to 1, `at.size` and `at.scale`.
/// `picture(pos)` is what the element, or what is behind it, looks like at a position.
///
/// [`with`](Self::with) gives the same effect with another value, which is what signals and
/// transitions move:
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_ui::Effect;
///
/// let cx = Scope::new_root();
/// let wave = Effect::new(
///     "fn paint(at: Place) -> vec4<f32> {
///         let shift = sin(at.pos.y * 0.2) * params.strength;
///         return picture(at.pos + vec2<f32>(shift, 0.0));
///     }",
/// )
/// .param("strength", 0.0)
/// .reach(8.0);
///
/// let strength = cx.signal(0.0);
/// let title = text("Under water").effect_rx(move || wave.with("strength", strength.get()));
/// ```
#[derive(Clone, Debug)]
pub struct Effect {
    body: Arc<Body>,
    /// The numbers of all parameters, one after the other.
    values: Arc<[f32]>,
}

#[derive(Clone, Debug)]
struct Body {
    source: SharedStr,
    params: Vec<EffectParam>,
    cpu: Option<EffectCpu>,
    reach: f32,
    stand_in: Option<Background>,
    origin: SharedStr,
    /// Put together when the effect is first painted.
    code: OnceLock<Arc<EffectCode>>,
}

impl PartialEq for Effect {
    fn eq(&self, other: &Self) -> bool {
        self.same_kind(other) && self.values == other.values
    }
}

impl Effect {
    /// An effect from WGSL source that has a function `paint`.
    #[track_caller]
    pub fn new(wgsl: impl Into<SharedStr>) -> Self {
        let at = Location::caller();
        Self {
            body: Arc::new(Body {
                source: wgsl.into(),
                params: Vec::new(),
                cpu: None,
                reach: 0.0,
                stand_in: None,
                origin: format!("made at {}:{}", at.file(), at.line()).into(),
                code: OnceLock::new(),
            }),
            values: Arc::default(),
        }
    }

    /// Declares a parameter with the value it has where nothing else is said. Its type is
    /// that of the value: a number (`f32` in WGSL), a [`Point`] (`vec2<f32>`), a [`Color`]
    /// (`vec4<f32>`, straight alpha) or an array of one of them. In WGSL all arrays are of
    /// `vec4<f32>`: `params.weights[2].x`, `params.corners[0].xy`.
    pub fn param(mut self, name: impl Into<SharedStr>, value: impl Into<EffectValue>) -> Self {
        let value = value.into();
        self.values = self.values.iter().chain(&value.n).copied().collect();
        self.change(|body| {
            body.params.push(EffectParam {
                name: name.into(),
                kind: value.kind,
                count: value.count,
            });
        })
    }

    /// The same effect with another value of a declared parameter. It must have the type
    /// and length it was declared with; otherwise nothing changes and a message says so.
    pub fn with(&self, name: &str, value: impl Into<EffectValue>) -> Self {
        let value = value.into();
        let mut start = 0;
        for param in &self.body.params {
            let end = start + param.floats();
            if *param.name == *name {
                if (param.kind, param.count) != (value.kind, value.count) {
                    break;
                }
                if self.values[start..end] == value.n[..] {
                    return self.clone();
                }
                let mut values: Arc<[f32]> = self.values.clone();
                Arc::make_mut(&mut values)[start..end].copy_from_slice(&value.n);
                return Self {
                    body: self.body.clone(),
                    values,
                };
            }
            start = end;
        }
        if self.code().tell() {
            eprintln!(
                "mara: the effect {} has no parameter `{name}` of this type: {:?}",
                self.body.origin, value.kind
            );
        }
        self.clone()
    }

    /// How far from a pixel it may read or move, in logical pixels. An effect over an element
    /// may also paint this far outside of it. `picture` reads no further, and when something
    /// changes, this much around it is painted again, so keep it as small as possible.
    pub fn reach(self, distance: f32) -> Self {
        self.change(|body| body.reach = distance.max(0.0))
    }

    /// The same program as a function, for windows that are painted by the processor. See
    /// [`EffectPixel`](crate::EffectPixel).
    pub fn cpu(self, paint: EffectCpu) -> Self {
        self.change(|body| body.cpu = Some(paint))
    }

    /// What is painted where the program cannot run: without a graphics card and without a
    /// [`cpu`](Self::cpu) function, or if the WGSL has a mistake. A background effect is
    /// replaced by it, and the other two are covered with it. Without it the element stays as
    /// it is.
    pub fn stand_in(self, paint: impl Into<Background>) -> Self {
        self.change(|body| body.stand_in = Some(paint.into()))
    }

    fn change(mut self, change: impl FnOnce(&mut Body)) -> Self {
        let body = Arc::make_mut(&mut self.body);
        body.code = OnceLock::new();
        change(body);
        self
    }

    pub(crate) fn code(&self) -> &Arc<EffectCode> {
        let body = &*self.body;
        body.code.get_or_init(|| {
            Arc::new(EffectCode::new(
                &body.source,
                body.params.clone(),
                body.cpu,
                body.origin.clone(),
            ))
        })
    }

    pub(crate) fn values(&self) -> &Arc<[f32]> {
        &self.values
    }

    /// The same effect with other numbers, as many as before.
    pub(crate) fn with_values(&self, values: &[f32]) -> Self {
        Self {
            body: self.body.clone(),
            values: values.into(),
        }
    }

    pub(crate) fn distance(&self) -> f32 {
        self.body.reach
    }

    pub(crate) fn stands_in(&self) -> Option<&Background> {
        self.body.stand_in.as_ref()
    }

    /// Whether only the values of the parameters may differ.
    pub(crate) fn same_kind(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.body, &other.body)
            || (self.body.reach == other.body.reach
                && self.body.stand_in == other.body.stand_in
                && self.code().id() == other.code().id())
    }
}

/// The value of a parameter of an [`Effect`]. Numbers, points, colors and arrays of them
/// convert into it.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectValue {
    kind: ParamKind,
    count: Option<usize>,
    n: Vec<f32>,
}

fn point(p: Point) -> [f32; 2] {
    [p.x, p.y]
}

fn color(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}

macro_rules! values {
    ($($from:ty, $kind:ident, $floats:expr;)*) => {$(
        impl From<$from> for EffectValue {
            fn from(value: $from) -> Self {
                Self { kind: ParamKind::$kind, count: None, n: $floats(value).to_vec() }
            }
        }

        impl From<&[$from]> for EffectValue {
            fn from(list: &[$from]) -> Self {
                let n = list.iter().flat_map(|&value| $floats(value)).collect();
                Self { kind: ParamKind::$kind, count: Some(list.len().max(1)), n }.filled()
            }
        }

        impl From<Vec<$from>> for EffectValue {
            fn from(list: Vec<$from>) -> Self {
                list.as_slice().into()
            }
        }

        impl<const N: usize> From<[$from; N]> for EffectValue {
            fn from(list: [$from; N]) -> Self {
                list.as_slice().into()
            }
        }
    )*};
}

values! {
    f32, Number, |v: f32| [v];
    Point, Point, point;
    Color, Color, color;
}

impl EffectValue {
    /// An empty list holds one zero, as WGSL has no empty arrays.
    fn filled(mut self) -> Self {
        if self.n.is_empty() {
            let each = match self.kind {
                ParamKind::Number => 1,
                ParamKind::Point => 2,
                ParamKind::Color => 4,
            };
            self.n.resize(each, 0.0);
        }
        self
    }
}

impl From<(f32, f32)> for EffectValue {
    fn from((x, y): (f32, f32)) -> Self {
        Point::new(x, y).into()
    }
}

/// Where an element uses an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EffectSlot {
    Background,
    Over,
    Behind,
}

/// The effects of one element.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Effects([Option<Effect>; 3]);

impl Effects {
    pub fn get(&self, slot: EffectSlot) -> Option<&Effect> {
        self.0[slot as usize].as_ref()
    }

    pub fn set(&mut self, slot: EffectSlot, effect: Option<Effect>) {
        self.0[slot as usize] = effect;
    }

    /// The numbers of all of them.
    pub fn values(&self) -> Vec<f32> {
        let used = self.0.iter().flatten();
        used.flat_map(|effect| effect.values.iter().copied())
            .collect()
    }

    /// The same effects with other numbers.
    pub fn with_values(&self, mut values: &[f32]) -> Self {
        Self(self.0.clone().map(|effect| {
            let effect = effect?;
            let (own, rest) = values.split_at_checked(effect.values.len())?;
            values = rest;
            Some(effect.with_values(own))
        }))
    }

    pub fn same_kind(&self, other: &Self) -> bool {
        let pairs = self.0.iter().zip(&other.0);
        pairs.into_iter().all(|pair| match pair {
            (Some(a), Some(b)) => a.same_kind(b),
            (None, None) => true,
            _ => false,
        })
    }
}
