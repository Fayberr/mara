#[cfg(feature = "effects")]
use crate::effect::ElementEffect;
use crate::{Brush, FillRule, Path, RgbaMatrix, Shape};
#[cfg(feature = "effects")]
use mara_types::Affine;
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

/// How a layer goes on what is below it: the CSS blend modes, and ways to add, cut and
/// swap that work with alpha instead of colors.
///
/// Those from [`In`](Self::In) to [`Keep`](Self::Keep) compare what the layer covers with
/// what the group around it covers so far. They are meant for a group of its own
/// ([`Layer::isolated`]): directly on an opaque window everything counts as covered, and
/// cutting leaves a hole in the window.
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
    /// Adds both, as two lights do.
    PlusLighter,
    /// The layer, only where something was below. The rest of the group is cleared.
    In,
    /// The layer, only where nothing was below. The rest of the group is cleared.
    Out,
    /// The layer over what is below, but only where that is.
    Atop,
    /// Both, but nothing where they overlap.
    Xor,
    /// Takes the layer out of what is below, as an eraser does.
    Erase,
    /// Keeps what is below only as far as the layer covers it, as a mask does.
    Keep,
}

impl BlendMode {
    /// For the modes that go by coverage: how much shows of the layer and of what is below.
    /// Each is an amount and the share of the other one's alpha that is added to it.
    pub fn shares(self) -> Option<[[i32; 2]; 2]> {
        Some(match self {
            Self::PlusLighter => [[1, 0], [1, 0]],
            Self::In => [[0, 1], [0, 0]],
            Self::Out => [[1, -1], [0, 0]],
            Self::Atop => [[0, 1], [1, -1]],
            Self::Xor => [[1, -1], [1, -1]],
            Self::Erase => [[0, 0], [1, -1]],
            Self::Keep => [[0, 0], [0, 1]],
            _ => return None,
        })
    }

    /// Whether what is below also changes where the layer is empty. It does so within the
    /// bounds of the layer.
    pub fn clears_outside(self) -> bool {
        matches!(self, Self::In | Self::Out | Self::Keep)
    }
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
    /// Sepia mixing amount in 0..=1.
    Sepia(f32),
    /// Inversion mixing amount in 0..=1.
    Invert(f32),
    /// Shadow of the filtered alpha, with Gaussian sigma in physical pixels.
    DropShadow {
        offset: Point,
        blur: f32,
        color: Color,
    },
    /// Any mix of the color channels and alpha.
    Matrix(RgbaMatrix),
}

impl Filter {
    /// Whether an opaque picture is still opaque after it.
    pub fn keeps_opaque(&self) -> bool {
        match self {
            Filter::Matrix(matrix) => matrix.keeps_opaque(),
            _ => true,
        }
    }

    /// Whether it leaves everything transparent that has nothing drawn near it.
    pub fn keeps_transparent(&self) -> bool {
        match self {
            Filter::Matrix(matrix) => matrix.keeps_transparent(),
            _ => true,
        }
    }

    /// The RGB rows applied to premultiplied RGBA bytes, with alpha passed through.
    /// The fourth column encodes a bias multiplied by alpha. Spatial effects and
    /// free matrices return the identity matrix and are evaluated by separate passes.
    pub fn rgb_rows(self) -> [[f32; 4]; 3] {
        fn diagonal(scale: f32, bias: f32) -> [[f32; 4]; 3] {
            [
                [scale, 0.0, 0.0, bias],
                [0.0, scale, 0.0, bias],
                [0.0, 0.0, scale, bias],
            ]
        }
        fn saturation(t: f32, weights: [f32; 3]) -> [[f32; 4]; 3] {
            std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    if j == 3 {
                        0.0
                    } else {
                        (1.0 - t) * weights[j] + if i == j { t } else { 0.0 }
                    }
                })
            })
        }
        match self {
            Filter::Brightness(t) => diagonal(t.max(0.0), 0.0),
            Filter::Contrast(t) => diagonal(t.max(0.0), (1.0 - t.max(0.0)) * 0.5),
            Filter::Saturate(t) => saturation(t.max(0.0), [0.213, 0.715, 0.072]),
            Filter::Grayscale(t) => saturation(1.0 - t.clamp(0.0, 1.0), [0.2126, 0.7152, 0.0722]),
            Filter::Sepia(t) => {
                let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
                let full = [
                    [0.393, 0.769, 0.189, 0.0],
                    [0.349, 0.686, 0.168, 0.0],
                    [0.272, 0.534, 0.131, 0.0],
                ];
                std::array::from_fn(|i| {
                    std::array::from_fn(|j| {
                        let identity = if i == j { 1.0 } else { 0.0 };
                        identity * (1.0 - t) + full[i][j] * t
                    })
                })
            }
            Filter::Invert(t) => {
                let t = t.clamp(0.0, 1.0);
                diagonal(1.0 - 2.0 * t, t)
            }
            Filter::HueRotate(theta) => {
                let (s, c) = theta.sin_cos();
                [
                    [
                        0.213 + c * 0.787 - s * 0.213,
                        0.715 - c * 0.715 - s * 0.715,
                        0.072 - c * 0.072 + s * 0.928,
                        0.0,
                    ],
                    [
                        0.213 - c * 0.213 + s * 0.143,
                        0.715 + c * 0.285 + s * 0.140,
                        0.072 - c * 0.072 - s * 0.283,
                        0.0,
                    ],
                    [
                        0.213 - c * 0.213 - s * 0.787,
                        0.715 - c * 0.715 + s * 0.715,
                        0.072 + c * 0.928 + s * 0.072,
                        0.0,
                    ],
                ]
            }
            Filter::Blur(_) | Filter::DropShadow { .. } | Filter::Matrix(_) => diagonal(1.0, 0.0),
        }
    }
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
    /// The box that the effect of an element belongs to, if that is not `shape` as it is:
    /// before a transform that turns it. Only used with [`ShaderEffect::element`].
    #[cfg(feature = "effects")]
    pub place: Option<(Shape, Affine)>,
}

impl Backdrop {
    pub fn new(shape: impl Into<Shape>) -> Self {
        Self {
            shape: shape.into(),
            radii_down: None,
            filters: Arc::default(),
            glass: None,
            shader: None,
            #[cfg(feature = "effects")]
            place: None,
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
    /// An effect of an element. It knows its box and its parameters, so `uniforms` and `cpu`
    /// are not used.
    #[cfg(feature = "effects")]
    pub element: Option<Arc<ElementEffect>>,
}

impl ShaderEffect {
    pub fn new(wgsl: impl Into<SharedStr>, uniforms: impl Into<Arc<[u8]>>) -> Self {
        Self {
            wgsl: wgsl.into(),
            uniforms: uniforms.into(),
            cpu: None,
            #[cfg(feature = "effects")]
            element: None,
        }
    }

    /// Whether the processor can run it.
    pub fn runs_on_cpu(&self) -> bool {
        #[cfg(feature = "effects")]
        if let Some(element) = &self.element {
            return element.code.cpu().is_some();
        }
        self.cpu.is_some()
    }
}

#[cfg(feature = "effects")]
impl From<Arc<ElementEffect>> for ShaderEffect {
    fn from(element: Arc<ElementEffect>) -> Self {
        Self {
            wgsl: element.code.wgsl().clone(),
            uniforms: Arc::default(),
            cpu: None,
            element: Some(element),
        }
    }
}

#[cfg(feature = "effects")]
impl Backdrop {
    /// The box of an element's effect and what moves it to where it is.
    pub fn placed(&self) -> (Shape, Affine) {
        self.place.unwrap_or((self.shape, Affine::IDENTITY))
    }

    /// How far the effect of an element reads, in whole pixels. `None` without one, or if
    /// it is a shader that may read anywhere.
    pub fn effect_halo(&self) -> Option<i32> {
        Some(self.shader.as_ref()?.element.as_ref()?.halo())
    }
}
