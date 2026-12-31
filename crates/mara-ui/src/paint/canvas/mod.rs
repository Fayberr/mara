//! The painter handed to [`canvas`](crate::canvas) closures.

use super::brush::brush_for;
use crate::style::{Background, Shadow};
use mara_scene::{
    BorderOp, FillRule, Image, ImageOp, LineCap, LineJoin, Op, Path, PathOp, PathPaint, RectOp,
    ShadowOp, Shape, Stroke,
};
use mara_types::{Color, Corners, Point, Rect};
use std::sync::Arc;

/// Draws into a canvas. Coordinates are logical pixels from the canvas's top
/// left corner; later calls are on top.
///
/// Gradients fit themselves to the shape they paint.
#[derive(Debug, Default)]
pub struct Painter {
    ops: Vec<Op>,
}

impl Painter {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn finish(self) -> Vec<Op> {
        self.ops
    }

    pub fn fill_rect(&mut self, rect: Rect, fill: impl Into<Background>) {
        self.fill_rounded(rect, 0.0, fill);
    }

    pub fn fill_rounded(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        fill: impl Into<Background>,
    ) {
        let shape = Shape::rounded(rect, radius);
        match fill.into() {
            Background::Image(image) => {
                self.ops.push(Op::Image(ImageOp::new(image, shape)));
            }
            fill => {
                let brush = brush_for(&fill, rect, 1.0);
                self.ops.push(Op::Rect(RectOp::new(shape, brush)));
            }
        }
    }

    pub fn circle(&mut self, center: Point, radius: f32, fill: impl Into<Background>) {
        let rect = Rect::new(
            center.x - radius,
            center.y - radius,
            2.0 * radius,
            2.0 * radius,
        );
        self.fill_rounded(rect, radius, fill);
    }

    /// An outline on the inside of `rect`.
    pub fn stroke_rect(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        width: f32,
        color: Color,
    ) {
        self.ops.push(Op::Border(BorderOp::new(
            Shape::rounded(rect, radius),
            width,
            color,
        )));
    }

    pub fn fill_path(&mut self, path: impl Into<Arc<Path>>, fill: impl Into<Background>) {
        let path = path.into();
        let Some(bounds) = path.bounds() else {
            return;
        };
        let brush = brush_for(&fill.into(), bounds, 1.0);
        self.ops.push(Op::Path(PathOp::new(
            path,
            PathPaint::Fill(FillRule::NonZero),
            brush,
        )));
    }

    /// Strokes with full control over caps, joins and dashes.
    pub fn stroke(&mut self, path: impl Into<Arc<Path>>, stroke: Stroke, color: Color) {
        self.ops.push(Op::Path(PathOp::new(
            path,
            PathPaint::Stroke(stroke),
            color,
        )));
    }

    /// Strokes with round caps and joins.
    pub fn stroke_path(&mut self, path: impl Into<Arc<Path>>, width: f32, color: Color) {
        let mut stroke = Stroke::new(width);
        stroke.cap = LineCap::Round;
        stroke.join = LineJoin::Round;
        self.stroke(path, stroke, color);
    }

    pub fn line(&mut self, from: Point, to: Point, width: f32, color: Color) {
        let mut path = Path::new();
        path.move_to(from).line_to(to);
        self.stroke_path(path, width, color);
    }

    /// The shadow of a rounded rectangle. Draw it before the shape.
    pub fn shadow(&mut self, rect: Rect, radius: impl Into<Corners>, shadow: Shadow) {
        let mut op = ShadowOp::new(
            Shape::rounded(rect, radius),
            shadow.color,
            shadow.offset,
            shadow.blur,
        );
        op.spread = shadow.spread;
        op.inset = shadow.inset;
        self.ops.push(Op::Shadow(op));
    }

    pub fn image(&mut self, image: Image, dest: Rect) {
        self.ops.push(Op::Image(ImageOp::new(image, dest)));
    }
}
