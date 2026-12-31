use crate::{Brush, FillRule, Path, Shape};
use mara_types::{Color, Corners, Homography, Point, Rect, SharedStr};
use std::fmt;
use std::sync::Arc;

/// A group of operations bounded in device space.
#[derive(Clone, Debug)]
pub struct Layer {
    /// Device-space rectangle. Content outside this rectangle is clipped.
    pub bounds: Rect,
    /// Optional antialiased clip in device space.
    pub clip: Option<Clip>,
    /// Group opacity applied after the enclosed operations are composited.
    pub opacity: f32,
    pub blend: BlendMode,
    /// Draw enclosed operations against transparent pixels before compositing.
    pub isolated: bool,
    pub filters: Arc<[Filter]>,
    pub backdrop: Option<Arc<Backdrop>>,
    pub mask: Option<Mask>,
    pub projection: Option<Homography>,
}

impl Layer {
    pub fn new(bounds: Rect) -> Self {
        Self {
            bounds,
            clip: None,
            opacity: 1.0,
            blend: BlendMode::Normal,
            isolated: false,
            filters: Arc::default(),
            backdrop: None,
            mask: None,
            projection: None,
        }
    }

    /// Whether this layer needs a separate compositing surface. A clip alone uses the current target.
    pub fn requires_offscreen(&self) -> bool {
        self.isolated
            || self.opacity != 1.0
            || self.blend != BlendMode::Normal
            || !self.filters.is_empty()
            || self.backdrop.is_some()
            || self.mask.is_some()
            || self.projection.is_some()
    }
}

/// Geometry for antialiased clipping, with an explicit fill rule for paths.
#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    Shape(Shape),
    Path(Arc<Path>, FillRule),
}

/// The CSS separable and non-separable blend modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

/// Effects evaluated in order on a layer or backdrop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Filter {
    /// Gaussian standard deviation in physical pixels.
    Blur(f32),
    /// Brightness multiplier, with 1.0 as identity.
    Brightness(f32),
    /// Contrast multiplier, with 1.0 as identity.
    Contrast(f32),
    /// Saturation multiplier, with 1.0 as identity.
    Saturate(f32),
    /// Hue rotation in radians.
    HueRotate(f32),
    /// Grayscale mixing amount in 0..=1.
    Grayscale(f32),
    /// Inversion mixing amount in 0..=1.
    Invert(f32),
    /// Shadow of the filtered alpha, with Gaussian sigma in physical pixels.
    DropShadow {
        offset: Point,
        blur: f32,
        color: Color,
    },
}

/// Samples coverage from a device-space brush. Use an image brush for image masks.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub brush: Brush,
    pub mode: MaskMode,
}

impl Mask {
    pub fn new(brush: impl Into<Brush>, mode: MaskMode) -> Self {
        Self {
            brush: brush.into(),
            mode,
        }
    }
}

/// Determines how a sample from the mask brush becomes coverage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaskMode {
    #[default]
    Alpha,
    /// Relative luminance multiplied by the sample alpha.
    Luminance,
}

/// Captures and filters content drawn behind the layer, within a shape.
#[derive(Clone, Debug)]
pub struct Backdrop {
    pub shape: Shape,
    /// For oval corners: how far each one reaches down, where the radii of `shape` say how
    /// far it reaches across.
    pub radii_down: Option<Corners>,
    pub filters: Arc<[Filter]>,
    pub glass: Option<Glass>,
    pub shader: Option<ShaderEffect>,
}

impl Backdrop {
    pub fn new(shape: impl Into<Shape>) -> Self {
        Self {
            shape: shape.into(),
            radii_down: None,
            filters: Arc::default(),
            glass: None,
            shader: None,
        }
    }

    /// The radii across and down, top left, top right, bottom right, bottom left, scaled by
    /// one factor where neighbors would overlap.
    pub fn normalized_radii(&self) -> ([f32; 4], [f32; 4]) {
        let list = |c: Corners| [c.top_left, c.top_right, c.bottom_right, c.bottom_left];
        let Some(down) = self.radii_down else {
            let round = list(self.shape.normalized_radii());
            return (round, round);
        };
        let clean = |r: f32| if r.is_finite() { r.max(0.0) } else { 0.0 };
        let (across, down) = (list(self.shape.radii).map(clean), list(down).map(clean));
        let (width, height) = (self.shape.rect.width, self.shape.rect.height);
        let ([a, b, c, d], [e, f, g, h]) = (across, down);
        let factor = [
            (width, a + b),
            (width, c + d),
            (height, e + h),
            (height, f + g),
        ]
        .into_iter()
        .filter(|&(room, wanted)| wanted > room)
        .fold(1.0_f32, |least, (room, wanted)| {
            least.min(room.max(0.0) / wanted)
        });
        (across.map(|r| r * factor), down.map(|r| r * factor))
    }
}

/// Parameters for edge refraction and lighting of a backdrop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glass {
    /// Refraction displacement in physical pixels.
    pub refraction: f32,
    /// Width of the edge region in physical pixels.
    pub thickness: f32,
    /// Separation of color channels in physical pixels.
    pub dispersion: f32,
    /// Rim light strength.
    pub rim_light: f32,
    /// Noise strength.
    pub noise: f32,
}

/// A CPU pixel shader that returns straight-alpha, sRGB-encoded color.
pub type CpuShader = fn(&CpuShaderInput<'_>) -> Color;

/// CPU inputs for one shader pixel, in device coordinates.
pub struct CpuShaderInput<'a> {
    /// The center of the pixel being shaded.
    pub position: Point,
    pub bounds: Rect,
    pub uniforms: &'a [u8],
    /// For backdrop effects, samples the already filtered input in device coordinates.
    pub backdrop: Option<&'a dyn Fn(Point) -> Color>,
}

impl fmt::Debug for CpuShaderInput<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CpuShaderInput")
            .field("position", &self.position)
            .field("bounds", &self.bounds)
            .field("uniforms", &self.uniforms)
            .finish_non_exhaustive()
    }
}

/// Shader source, shared uniform bytes, and an optional CPU implementation.
#[derive(Clone, Debug)]
pub struct ShaderEffect {
    pub wgsl: SharedStr,
    pub uniforms: Arc<[u8]>,
    /// Without a CPU implementation, the CPU renderer skips the effect.
    pub cpu: Option<CpuShader>,
}

impl ShaderEffect {
    pub fn new(wgsl: impl Into<SharedStr>, uniforms: impl Into<Arc<[u8]>>) -> Self {
        Self {
            wgsl: wgsl.into(),
            uniforms: uniforms.into(),
            cpu: None,
        }
    }
}
