//! What shines on a scene.

use crate::material::light_of;
use crate::math::Vec3;
use mara_types::Color;

/// Something that shines on a scene. With a strength of 1, a white surface that faces a light
/// comes out white.
///
/// ```
/// use mara_3d::Light;
/// use mara_ui::Color;
///
/// let sun = Light::sun((-1.0, -2.0, -1.0)).strength(0.9).shadow();
/// let lamp = Light::point((0.0, 1.5, 0.0)).color(Color::hex(0xffd9a0)).reach(6.0);
/// let sky = Light::around(Color::hex(0xcfe3ff), Color::hex(0x6b6257)).strength(0.4);
/// # let _ = (sun, lamp, sky);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub(crate) kind: Kind,
    color: Color,
    strength: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Sun {
        along: Vec3,
        /// How soft the edge of the shadow is, if there is one.
        shadow: Option<f32>,
    },
    Point {
        at: Vec3,
        reach: f32,
    },
    Around {
        ground: Color,
    },
}

impl Light {
    /// Parallel light that travels along `along`, as from the sun. A scene has one; a second
    /// takes its place.
    pub fn sun(along: impl Into<Vec3>) -> Self {
        Self {
            kind: Kind::Sun {
                along: along.into(),
                shadow: None,
            },
            color: Color::WHITE,
            strength: 1.0,
        }
    }

    /// Light from a place to all sides. Its strength is that at distance 1, and it fades to
    /// nothing at its [`reach`](Self::reach), which is 10 at first. A scene takes eight.
    pub fn point(at: impl Into<Vec3>) -> Self {
        Self {
            kind: Kind::Point {
                at: at.into(),
                reach: 10.0,
            },
            color: Color::WHITE,
            strength: 1.0,
        }
    }

    /// Soft light from everywhere: `sky` from above, `ground` from below. A scene has one.
    pub fn around(sky: Color, ground: Color) -> Self {
        Self {
            kind: Kind::Around { ground },
            color: sky,
            strength: 1.0,
        }
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub fn strength(mut self, strength: f32) -> Self {
        self.strength = strength;
        self
    }

    /// How far a point light shines.
    pub fn reach(mut self, distance: f32) -> Self {
        if let Kind::Point { reach, .. } = &mut self.kind {
            *reach = distance;
        }
        self
    }

    /// The sun throws shadows, with edges a little soft.
    pub fn shadow(self) -> Self {
        self.soft(0.5)
    }

    /// The sun throws shadows whose edges are as soft as this says, from 0 to 1.
    pub fn soft(mut self, softness: f32) -> Self {
        if let Kind::Sun { shadow, .. } = &mut self.kind {
            *shadow = Some(softness.clamp(0.0, 1.0));
        }
        self
    }

    pub(crate) fn amount(&self) -> [f32; 3] {
        light_of(self.color).map(|v| v * self.strength.max(0.0))
    }

    pub(crate) fn ground(&self, ground: Color) -> [f32; 3] {
        light_of(ground).map(|v| v * self.strength.max(0.0))
    }

    /// What a scene is lit with that names no light.
    pub(crate) fn usual() -> Vec<Self> {
        let gray = |v| Color::new(v, v, v, 1.0);
        vec![
            Self::sun((-1.0, -2.0, -1.5)).strength(0.8),
            Self::around(gray(0.72), gray(0.5)),
        ]
    }
}
