use crate::{Brush, GlyphRun, ImageOp, Layer, Path, ShaderEffect, Shape, VideoOp};
use mara_types::{Affine, Color, Insets, Point};
use std::fmt;
use std::sync::Arc;

/// A display list in physical pixels. Large operation payloads are shared by clones.
#[derive(Clone, Debug)]
pub struct Scene {
    pub size: (u32, u32),
    pub clear: Color,
    ops: Vec<Op>,
}

impl Scene {
    pub const fn new(size: (u32, u32), clear: Color) -> Self {
        Self {
            size,
            clear,
            ops: Vec::new(),
        }
    }

    /// A scene of operations already in a list, without copying them.
    pub fn from_ops(size: (u32, u32), clear: Color, ops: Vec<Op>) -> Self {
        Self { size, clear, ops }
    }

    /// Takes the operations back, to fill the same list again.
    pub fn into_ops(self) -> Vec<Op> {
        self.ops
    }

    pub fn ops(&self) -> &[Op] {
        &self.ops
    }

    pub fn push(&mut self, op: Op) -> &mut Self {
        self.ops.push(op);
        self
    }

    pub fn push_layer(&mut self, layer: Layer) -> &mut Self {
        self.push(Op::PushLayer(layer))
    }

    pub fn pop_layer(&mut self) -> &mut Self {
        self.push(Op::PopLayer)
    }

    /// Verifies that every pop matches a preceding push and closes the last open layer.
    pub fn validate(&self) -> Result<(), SceneError> {
        let mut depth = 0;
        for (index, op) in self.ops.iter().enumerate() {
            match op {
                Op::PushLayer(_) => depth += 1,
                Op::PopLayer if depth == 0 => return Err(SceneError::UnexpectedPop { index }),
                Op::PopLayer => depth -= 1,
                _ => {}
            }
        }
        if depth == 0 {
            Ok(())
        } else {
            Err(SceneError::UnclosedLayers { count: depth })
        }
    }
}

/// An error in the push/pop structure of a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneError {
    UnexpectedPop { index: usize },
    UnclosedLayers { count: usize },
}

impl fmt::Display for SceneError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedPop { index } => {
                write!(formatter, "no layer to pop at operation {index}")
            }
            Self::UnclosedLayers { count } => write!(formatter, "{count} scene layer(s) left open"),
        }
    }
}

impl std::error::Error for SceneError {}

/// Builds a scene and asserts layer balance in debug builds when finished.
#[derive(Clone, Debug)]
pub struct SceneBuilder(Scene);

impl SceneBuilder {
    pub const fn new(size: (u32, u32), clear: Color) -> Self {
        Self(Scene::new(size, clear))
    }

    pub fn push(&mut self, op: Op) -> &mut Self {
        self.0.push(op);
        self
    }

    pub fn push_layer(&mut self, layer: Layer) -> &mut Self {
        self.push(Op::PushLayer(layer))
    }

    pub fn pop_layer(&mut self) -> &mut Self {
        self.push(Op::PopLayer)
    }

    pub fn build(self) -> Scene {
        #[cfg(debug_assertions)]
        if let Err(error) = self.0.validate() {
            panic!("invalid scene: {error}");
        }
        self.0
    }
}

/// A draw operation or layer boundary in a scene.
#[derive(Clone, Debug)]
pub enum Op {
    Rect(RectOp),
    Border(BorderOp),
    Shadow(ShadowOp),
    Path(PathOp),
    Glyphs(GlyphRun),
    Image(ImageOp),
    /// One picture of a video. Its own box is all a new picture damages.
    Video(VideoOp),
    Shader(ShaderOp),
    /// A 3D picture.
    #[cfg(feature = "3d")]
    Space(crate::SpaceOp),
    PushLayer(Layer),
    PopLayer,
}

/// Fills a rectangular, rounded, or smoothed shape.
#[derive(Clone, Debug, PartialEq)]
pub struct RectOp {
    pub shape: Shape,
    pub brush: Brush,
    pub transform: Affine,
}

impl RectOp {
    pub fn new(shape: impl Into<Shape>, brush: impl Into<Brush>) -> Self {
        Self {
            shape: shape.into(),
            brush: brush.into(),
            transform: Affine::IDENTITY,
        }
    }
}

/// Draws a border, with brushes in top, right, bottom, left order.
#[derive(Clone, Debug, PartialEq)]
pub struct BorderOp {
    pub shape: Shape,
    pub widths: Insets,
    pub brushes: [Brush; 4],
    pub style: BorderStyle,
    pub transform: Affine,
}

impl BorderOp {
    /// Creates a solid border with a single brush on all sides.
    pub fn new(
        shape: impl Into<Shape>,
        widths: impl Into<Insets>,
        brush: impl Into<Brush>,
    ) -> Self {
        let brush = brush.into();
        Self {
            shape: shape.into(),
            widths: widths.into(),
            brushes: std::array::from_fn(|_| brush.clone()),
            style: BorderStyle::Solid,
            transform: Affine::IDENTITY,
        }
    }
}

/// The pattern used to draw a border.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BorderStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// Draws an inset or outset shadow of a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowOp {
    pub shape: Shape,
    pub color: Color,
    pub offset: Point,
    pub blur: f32,
    pub spread: f32,
    pub inset: bool,
    pub transform: Affine,
}

impl ShadowOp {
    pub fn new(shape: impl Into<Shape>, color: Color, offset: Point, blur: f32) -> Self {
        Self {
            shape: shape.into(),
            color,
            offset,
            blur,
            spread: 0.0,
            inset: false,
            transform: Affine::IDENTITY,
        }
    }
}

/// Fills or strokes a path in its local coordinate space.
#[derive(Clone, Debug, PartialEq)]
pub struct PathOp {
    pub path: Arc<Path>,
    pub paint: PathPaint,
    pub brush: Brush,
    pub transform: Affine,
}

impl PathOp {
    pub fn new(path: impl Into<Arc<Path>>, paint: PathPaint, brush: impl Into<Brush>) -> Self {
        Self {
            path: path.into(),
            paint,
            brush: brush.into(),
            transform: Affine::IDENTITY,
        }
    }
}

/// The winding rule used to fill closed geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// Selects how a path is filled or outlined.
#[derive(Clone, Debug, PartialEq)]
pub enum PathPaint {
    Fill(FillRule),
    Stroke(Stroke),
}

/// Path stroking options in local pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter_limit: f32,
    /// Alternating painted and unpainted lengths. Empty means solid.
    pub dashes: Arc<[f32]>,
    pub dash_offset: f32,
}

impl Stroke {
    pub fn new(width: f32) -> Self {
        Self {
            width,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dashes: Arc::default(),
            dash_offset: 0.0,
        }
    }
}

/// How an open stroke end or dash is terminated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// How two consecutive stroke segments meet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// Draws a custom shader inside a shape.
#[derive(Clone, Debug)]
pub struct ShaderOp {
    pub shape: Shape,
    pub effect: ShaderEffect,
    pub transform: Affine,
}

impl ShaderOp {
    pub fn new(shape: impl Into<Shape>, effect: ShaderEffect) -> Self {
        Self {
            shape: shape.into(),
            effect,
            transform: Affine::IDENTITY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clip;
    use mara_types::Rect;

    #[test]
    fn scenes_validate_nested_layers_and_report_bad_boundaries() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 80.0);
        let mut scene = Scene::new((100, 80), Color::TRANSPARENT);
        scene
            .push_layer(Layer::new(bounds))
            .push_layer(Layer::new(bounds))
            .pop_layer();
        assert_eq!(
            scene.validate(),
            Err(SceneError::UnclosedLayers { count: 1 })
        );
        scene.pop_layer();
        assert_eq!(scene.validate(), Ok(()));
        scene.pop_layer().push_layer(Layer::new(bounds));
        assert_eq!(
            scene.validate(),
            Err(SceneError::UnexpectedPop { index: 4 })
        );
    }

    /// Every operation of a scene takes the room of the largest one.
    #[test]
    fn effects_do_not_make_every_operation_larger() {
        eprintln!(
            "sizes: Op={} Layer={} Mask={} Brush={} Filter={}",
            size_of::<Op>(),
            size_of::<Layer>(),
            size_of::<crate::Mask>(),
            size_of::<crate::Brush>(),
            size_of::<crate::Filter>(),
        );
        assert!(size_of::<Op>() <= 176);
        assert!(size_of::<Layer>() <= 160);
    }

    #[test]
    fn clip_only_layers_can_use_the_current_target() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 80.0);
        let mut layer = Layer::new(bounds);
        layer.clip = Some(Clip::Shape(Shape::rounded(bounds, 6.0)));
        assert!(!layer.requires_offscreen());
        layer.opacity = 0.5;
        assert!(layer.requires_offscreen());
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "no layer to pop at operation 0")]
    fn builder_asserts_invalid_layers_in_debug() {
        let mut builder = SceneBuilder::new((100, 80), Color::TRANSPARENT);
        builder.pop_layer();
        builder.build();
    }
}
