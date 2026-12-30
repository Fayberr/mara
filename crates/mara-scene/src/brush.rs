use crate::Image;
use mara_types::{Affine, Color, Point};
use std::sync::Arc;

/// Paint in the local coordinates of the operation that uses it.
#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(Color),
    Linear(Arc<LinearGradient>),
    Radial(Arc<RadialGradient>),
    Conic(Arc<ConicGradient>),
    Image(Arc<ImagePattern>),
}

impl From<Color> for Brush {
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

/// The interpolation space for gradient stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    /// Premultiplied sRGB.
    #[default]
    Srgb,
    Oklch,
}

/// Behavior outside the gradient or image's base interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ExtendMode {
    #[default]
    Pad,
    Repeat,
    Reflect,
}

/// A gradient stop at a normalized position along the gradient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}

impl GradientStop {
    pub const fn new(offset: f32, color: Color) -> Self {
        Self { offset, color }
    }
}

/// A gradient from start at offset 0 to end at offset 1.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearGradient {
    pub start: Point,
    pub end: Point,
    /// Stops in nondecreasing offset order.
    pub stops: Arc<[GradientStop]>,
    pub space: ColorSpace,
    pub extend: ExtendMode,
}

impl LinearGradient {
    pub fn new(start: Point, end: Point, stops: impl Into<Arc<[GradientStop]>>) -> Self {
        Self {
            start,
            end,
            stops: stops.into(),
            space: ColorSpace::Srgb,
            extend: ExtendMode::Pad,
        }
    }
}

/// A gradient from the center at offset 0 to the radius at offset 1.
#[derive(Clone, Debug, PartialEq)]
pub struct RadialGradient {
    pub center: Point,
    /// Horizontal radius at offset 1.
    pub radius: f32,
    /// Vertical radius divided by horizontal radius (`1.0` for a circle).
    pub aspect: f32,
    /// Stops in nondecreasing offset order.
    pub stops: Arc<[GradientStop]>,
    pub space: ColorSpace,
    pub extend: ExtendMode,
}

impl RadialGradient {
    /// A circular radial gradient.
    pub fn new(center: Point, radius: f32, stops: impl Into<Arc<[GradientStop]>>) -> Self {
        Self {
            center,
            radius,
            aspect: 1.0,
            stops: stops.into(),
            space: ColorSpace::Srgb,
            extend: ExtendMode::Pad,
        }
    }

    /// An elliptical radial gradient with separate horizontal and vertical radii.
    pub fn ellipse(
        center: Point,
        radius_x: f32,
        radius_y: f32,
        stops: impl Into<Arc<[GradientStop]>>,
    ) -> Self {
        let aspect = if radius_x > 0.0 && radius_x.is_finite() {
            radius_y / radius_x
        } else {
            1.0
        };
        Self {
            center,
            radius: radius_x,
            aspect,
            stops: stops.into(),
            space: ColorSpace::Srgb,
            extend: ExtendMode::Pad,
        }
    }
}

/// A gradient sweeping clockwise once around its center.
#[derive(Clone, Debug, PartialEq)]
pub struct ConicGradient {
    pub center: Point,
    /// Offset-zero angle in radians, measured clockwise from the positive x axis.
    pub start_angle: f32,
    /// Stops in nondecreasing offset order.
    pub stops: Arc<[GradientStop]>,
    pub space: ColorSpace,
    pub extend: ExtendMode,
}

impl ConicGradient {
    pub fn new(center: Point, start_angle: f32, stops: impl Into<Arc<[GradientStop]>>) -> Self {
        Self {
            center,
            start_angle,
            stops: stops.into(),
            space: ColorSpace::Srgb,
            extend: ExtendMode::Pad,
        }
    }
}

/// Image sampling quality.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sampling {
    Nearest,
    #[default]
    Linear,
}

/// Paint sampled from an image, with independent horizontal and vertical extension.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePattern {
    pub image: Image,
    /// Maps image pixel coordinates into the operation's local space.
    pub transform: Affine,
    pub extend_x: ExtendMode,
    pub extend_y: ExtendMode,
    pub quality: Sampling,
}

impl ImagePattern {
    pub fn new(image: Image) -> Self {
        Self {
            image,
            transform: Affine::IDENTITY,
            extend_x: ExtendMode::Pad,
            extend_y: ExtendMode::Pad,
            quality: Sampling::Linear,
        }
    }
}
