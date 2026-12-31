//! Boxes with oval corners. The renderers know only circular ones, so what they would draw
//! as a shape is put together from paths, and shadows from a blurred path.

use super::contour::Contour;
use super::layers::round_out;
use super::tiles::clip_layer;
use crate::style::Shadow;
use mara_scene::{Brush, Clip, FillRule, Filter, Layer, Op, Path, PathOp, PathPaint};
use mara_types::{Color, Point, Rect};
use std::sync::Arc;

/// Grown by a shadow's spread, with small corners kept from growing round, as in CSS.
fn spread(contour: Contour, by: f32) -> Contour {
    if contour.bends != [1.0; 4] {
        return contour.outset(by);
    }
    let grow = |r: f32| match by > 0.0 && r < by {
        true => r + by * (1.0 - (1.0 - r / by).powi(3)),
        false => (r + by).max(0.0),
    };
    Contour {
        rect: contour.rect.outset(by),
        rx: contour.rx.map(grow),
        ry: contour.ry.map(grow),
        ..contour
    }
    .fitted()
}

fn fill(path: Path, rule: FillRule, color: Color) -> Op {
    let paint = PathPaint::Fill(rule);
    Op::Path(PathOp::new(path, paint, Brush::Solid(color)))
}

fn blurred(clip: Path, rule: FillRule, bounds: Rect, sigma: f32, op: Op, ops: &mut Vec<Op>) {
    let mut layer = Layer::new(round_out(bounds));
    layer.clip = Some(Clip::Path(Arc::new(clip), rule));
    if sigma > 0.0 {
        layer.filters = [Filter::Blur(sigma)].into();
    }
    ops.extend([Op::PushLayer(layer), op, Op::PopLayer]);
}

/// The shadow around a box. `covered` says that the box is opaque up to its edge, so that
/// the shadow can go on beneath it and shows no gap there.
pub(super) fn shadow(outer: Contour, shadow: &Shadow, covered: bool, s: f32, ops: &mut Vec<Op>) {
    let sigma = shadow.blur.max(0.0) * 0.5 * s;
    let offset = Point::new(shadow.offset.x * s, shadow.offset.y * s);
    let mut cast = spread(outer, shadow.spread * s);
    cast.rect = cast.rect.translate(offset);
    if cast.rect.is_empty() || shadow.color.a <= 0.0 {
        return;
    }
    let bounds = cast.rect.outset(3.0 * sigma + 2.0);
    let mut around = Path::rect(round_out(bounds.union(outer.rect)).outset(1.0));
    let hole = if covered { outer.outset(-1.0) } else { outer };
    hole.add_to(&mut around);
    let op = fill(cast.path(), FillRule::NonZero, shadow.color);
    blurred(around, FillRule::EvenOdd, bounds, sigma, op, ops);
}

/// The shadow inside a box. `inner` is its padding box.
pub(super) fn inset_shadow(inner: Contour, shadow: &Shadow, s: f32, ops: &mut Vec<Op>) {
    let sigma = shadow.blur.max(0.0) * 0.5 * s;
    if inner.rect.is_empty() || shadow.color.a <= 0.0 {
        return;
    }
    let mut hole = spread(inner, -shadow.spread * s);
    let offset = Point::new(shadow.offset.x * s, shadow.offset.y * s);
    hole.rect = hole.rect.translate(offset);
    // The blur needs what lies outside the box as well.
    let bounds = inner.rect.outset(3.0 * sigma + 2.0);
    let mut wall = Path::rect(round_out(bounds).outset(1.0));
    hole.add_to(&mut wall);
    let op = fill(wall, FillRule::EvenOdd, shadow.color);
    blurred(inner.path(), FillRule::NonZero, bounds, sigma, op, ops);
}

/// Cuts the operations from `from` on to an outline.
pub(super) fn cut(contour: &Contour, from: usize, ops: &mut Vec<Op>) {
    if ops.len() > from {
        ops.insert(from, Op::PushLayer(clip_layer(contour)));
        ops.push(Op::PopLayer);
    }
}
