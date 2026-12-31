//! Drawing without smoothing. Only paths can be drawn so, and all that has edges becomes one.

use mara_scene::{
    Brush, ExtendMode, FillRule, ImageOp, ImagePattern, Op, Path, PathOp, PathPaint, PathVerb,
    Shape,
};
use mara_types::{Affine, Color, Corners, Rect};
use std::sync::Arc;

pub(super) fn set(path: &mut Arc<Path>) {
    if !path.hard_edges() {
        Arc::make_mut(path).set_hard_edges(true);
    }
}

pub(super) fn path(shape: Shape) -> Path {
    let mut path = shape.to_path();
    path.set_hard_edges(true);
    path
}

fn fill(path: Path, rule: FillRule, brush: Brush, transform: Affine) -> Op {
    let mut op = PathOp::new(path, PathPaint::Fill(rule), brush);
    op.transform = transform;
    Op::Path(op)
}

/// `op` of a [`Painter`](super::Painter), not placed yet, with hard edges.
pub(super) fn harden(op: Op) -> Op {
    match op {
        Op::Rect(op) => fill(path(op.shape), FillRule::NonZero, op.brush, op.transform),
        Op::Border(op) => {
            // The painter draws only plain ones, the same on all sides.
            let [brush, ..] = op.brushes;
            let ring = ring(op.shape, op.widths.top);
            fill(ring, FillRule::EvenOdd, brush, op.transform)
        }
        Op::Path(mut op) => {
            set(&mut op.path);
            Op::Path(op)
        }
        Op::Image(op) => picture(op),
        other => other,
    }
}

fn ring(outer: Shape, width: f32) -> Path {
    let mut ring = path(outer);
    let (r, w) = (outer.rect, width.max(0.0));
    if r.width <= 2.0 * w || r.height <= 2.0 * w {
        return ring;
    }
    let inner = Rect::new(r.x + w, r.y + w, r.width - 2.0 * w, r.height - 2.0 * w);
    let c = outer.normalized_radii();
    let [a, b, c, d] =
        [c.top_left, c.top_right, c.bottom_right, c.bottom_left].map(|r| (r - w).max(0.0));
    let inner = Shape::new(inner, Corners::new(a, b, c, d), outer.smoothing).to_path();
    for verb in inner.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => ring.move_to(p),
            PathVerb::LineTo(p) => ring.line_to(p),
            PathVerb::QuadTo(c, p) => ring.quad_to(c, p),
            PathVerb::CubicTo(a, b, p) => ring.cubic_to(a, b, p),
            PathVerb::Close => ring.close(),
        };
    }
    ring
}

/// The painter has seen to the opacity, which a brush of this kind does not have.
fn picture(op: ImageOp) -> Op {
    let (width, height) = (op.image.size.0 as f32, op.image.size.1 as f32);
    let src = op.src.unwrap_or(Rect::new(0.0, 0.0, width, height));
    let dest = op.dest.rect;
    if src.is_empty() {
        let nothing = Brush::Solid(Color::TRANSPARENT);
        return fill(Path::new(), FillRule::NonZero, nothing, op.transform);
    }
    let mut pattern = ImagePattern::new(op.image);
    pattern.transform = Affine::translate(dest.x, dest.y)
        * Affine::scale(dest.width / src.width, dest.height / src.height)
        * Affine::translate(-src.x, -src.y);
    pattern.extend_x = ExtendMode::Pad;
    pattern.extend_y = ExtendMode::Pad;
    pattern.quality = op.quality;
    fill(
        path(op.dest),
        FillRule::NonZero,
        Brush::Image(Arc::new(pattern)),
        op.transform,
    )
}
