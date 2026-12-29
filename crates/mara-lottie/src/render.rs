//! Emits `mara_scene` ops for a Lottie composition at a given frame.

use crate::anim::BezierShape;
use crate::model::{Composition, LayerKind, LottieLayer, ShapeItem, Transform};
use crate::trim::trim_path;
use mara_scene::{
    Brush, Clip, FillRule, GradientStop, Layer, LineCap, LineJoin, LinearGradient, Op, Path,
    PathOp, PathPaint, PathVerb, RadialGradient, RectOp, Scene, Shape, Stroke,
};
use mara_types::{Affine, Color, Point, Rect};
use std::collections::HashMap;
use std::sync::Arc;

/// Draw ops and clip layers one frame may add. Elaborate stickers use a few
/// hundred.
const MAX_OPS: usize = 4096;
/// Layers, shape items, path segments and gradient numbers one frame may look
/// at. Precompositions can repeat each other, so the size of a document does
/// not bound this.
const MAX_WORK: usize = 500_000;
/// Mask layers per frame. Each one costs the renderer a clip.
const MAX_MASKS: usize = 64;
/// Device coordinates past any display. Geometry beyond is not drawn.
const MAX_COORD: f32 = 1.0e7;
/// In the units of the composition. Round joins of a wider stroke cost
/// thousands of segments each.
const MAX_STROKE: f32 = 4096.0;

/// What is left for the frame being drawn. Once something runs out, the rest
/// of the frame is left out.
struct Budget {
    ops: usize,
    work: usize,
    masks: usize,
}

impl Budget {
    fn work(&mut self, amount: usize) -> bool {
        match self.work.checked_sub(amount.max(1)) {
            Some(left) => {
                self.work = left;
                true
            }
            None => {
                self.work = 0;
                false
            }
        }
    }

    /// One draw op over a path of `segments` verbs.
    fn op(&mut self, segments: usize) -> bool {
        if self.ops == 0 || !self.work(segments) {
            return false;
        }
        self.ops -= 1;
        true
    }
}

fn drawable(xf: &Affine) -> bool {
    xf.0.iter().all(|v| v.abs() <= MAX_COORD)
}

fn drawable_path(path: &Path, xf: &Affine) -> bool {
    let ok = |p: Point| {
        let p = xf.transform_point(p);
        p.x.abs() <= MAX_COORD && p.y.abs() <= MAX_COORD
    };
    path.verbs().iter().all(|verb| match *verb {
        PathVerb::MoveTo(p) | PathVerb::LineTo(p) => ok(p),
        PathVerb::QuadTo(c, p) => ok(c) && ok(p),
        PathVerb::CubicTo(a, b, p) => ok(a) && ok(b) && ok(p),
        PathVerb::Close => true,
    })
}

pub(crate) fn render_composition(comp: &Composition, frame: f32, target: Rect, out: &mut Scene) {
    if target.is_empty() || comp.width <= 0.0 || comp.height <= 0.0 {
        return;
    }
    let scale = (target.width / comp.width).min(target.height / comp.height);
    let tx = target.x + (target.width - comp.width * scale) * 0.5;
    let ty = target.y + (target.height - comp.height * scale) * 0.5;
    let root_xf = Affine::new(scale, 0.0, 0.0, scale, tx, ty);

    let mut clip_layer = Layer::new(target);
    clip_layer.clip = Some(Clip::Shape(Shape::rect(target)));
    out.push(Op::PushLayer(clip_layer));
    let mut budget = Budget {
        ops: MAX_OPS,
        work: MAX_WORK,
        masks: MAX_MASKS,
    };
    render_layers(
        &comp.layers,
        comp,
        frame,
        root_xf,
        1.0,
        target,
        out,
        &mut budget,
        0,
    );
    out.push(Op::PopLayer);
}

#[allow(clippy::too_many_arguments)]
fn render_layers(
    layers: &[LottieLayer],
    comp: &Composition,
    frame: f32,
    parent_xf: Affine,
    parent_opacity: f32,
    bounds: Rect,
    out: &mut Scene,
    budget: &mut Budget,
    depth: usize,
) {
    if depth > 16 || !budget.work(layers.len()) {
        return;
    }
    let by_ind: HashMap<i32, &LottieLayer> = layers
        .iter()
        .filter_map(|l| l.ind.map(|id| (id, l)))
        .collect();

    // Lottie draws layers back-to-front in reverse array order.
    for layer in layers.iter().rev() {
        if frame < layer.in_point || frame >= layer.out_point {
            continue;
        }
        let (local_xf, local_op) = resolve_layer_transform(layer, &by_ind, frame, 0);
        let xf = parent_xf * local_xf;
        let opacity = (parent_opacity * local_op).clamp(0.0, 1.0);
        if opacity <= 0.0 || !drawable(&xf) {
            continue;
        }
        let masks = layer.masks.iter().filter(|m| m.mode_add).count();
        // A layer whose masks cannot all be applied is left out rather than
        // shown unmasked.
        if masks > budget.masks || !budget.work(layer.masks.len()) {
            continue;
        }
        budget.masks -= masks;

        let mut pushed_masks = 0usize;
        let mut mask_opacity = opacity;
        for mask in &layer.masks {
            if !mask.mode_add {
                continue;
            }
            let mo = (mask.opacity.eval(frame) / 100.0).clamp(0.0, 1.0);
            if mo <= 0.0 {
                mask_opacity = 0.0;
                break;
            }
            mask_opacity *= mo;
            let shape = mask.path.eval(frame);
            let mut path = bezier_to_path(&shape);
            if !budget.op(path.verbs().len()) || !drawable_path(&path, &xf) {
                mask_opacity = 0.0;
                break;
            }
            if xf != Affine::IDENTITY {
                path = transform_path(&path, xf);
            }
            let mut l = Layer::new(bounds);
            l.clip = Some(Clip::Path(Arc::new(path), FillRule::NonZero));
            out.push(Op::PushLayer(l));
            pushed_masks += 1;
        }
        let opacity = mask_opacity;
        if opacity <= 0.0 {
            for _ in 0..pushed_masks {
                out.push(Op::PopLayer);
            }
            continue;
        }

        match &layer.kind {
            LayerKind::Solid {
                color,
                width,
                height,
            } if budget.op(1) => {
                let c = color.with_alpha(color.a * opacity);
                let mut op = RectOp::new(Rect::new(0.0, 0.0, *width, *height), c);
                op.transform = xf;
                out.push(Op::Rect(op));
            }
            LayerKind::Null | LayerKind::Solid { .. } => {}
            LayerKind::Precomp { ref_id } => {
                if let Some(sub_layers) = comp.precomps.get(ref_id) {
                    let sub_frame = (frame - layer.start_time) / layer.time_stretch;
                    render_layers(
                        sub_layers,
                        comp,
                        sub_frame,
                        xf,
                        opacity,
                        bounds,
                        out,
                        budget,
                        depth + 1,
                    );
                }
            }
            LayerKind::Shape { items } => {
                render_shape_group(items, frame, xf, opacity, None, out, budget);
            }
        }

        for _ in 0..pushed_masks {
            out.push(Op::PopLayer);
        }
    }
}

fn resolve_layer_transform(
    layer: &LottieLayer,
    by_ind: &HashMap<i32, &LottieLayer>,
    frame: f32,
    depth: usize,
) -> (Affine, f32) {
    let (own_xf, own_op) = eval_transform(&layer.transform, frame);
    if depth >= 16 {
        return (own_xf, own_op);
    }
    if let Some(parent_id) = layer.parent
        && let Some(parent) = by_ind.get(&parent_id)
    {
        let (p_xf, _) = resolve_layer_transform(parent, by_ind, frame, depth + 1);
        return (p_xf * own_xf, own_op);
    }
    (own_xf, own_op)
}

fn eval_transform(tr: &Transform, frame: f32) -> (Affine, f32) {
    let anchor = tr.anchor.eval(frame);
    let pos = tr.position.eval(frame);
    let scale = tr.scale.eval(frame);
    let rot = tr.rotation.eval(frame).to_radians();
    let opacity = (tr.opacity.eval(frame) / 100.0).clamp(0.0, 1.0);
    let xf = Affine::translate(pos.x, pos.y)
        * Affine::rotate(rot)
        * Affine::scale(scale.x / 100.0, scale.y / 100.0)
        * Affine::translate(-anchor.x, -anchor.y);
    (xf, opacity)
}

fn render_shape_group(
    items: &[ShapeItem],
    frame: f32,
    xf: Affine,
    opacity: f32,
    inherited_trim: Option<(f32, f32, f32)>,
    out: &mut Scene,
    budget: &mut Budget,
) {
    if !budget.work(items.len()) {
        return;
    }
    // Lottie evaluates group items bottom-up for fills/strokes, with trim modifying paths.
    let mut active_trim = inherited_trim;
    for item in items {
        if let ShapeItem::Trim { start, end, offset } = item {
            let s = start.eval(frame) / 100.0;
            let e = end.eval(frame) / 100.0;
            let o = offset.eval(frame) / 360.0;
            active_trim = Some((s, e, o));
        }
    }

    // Shared by every fill and stroke that paints them.
    let mut paths: Vec<Arc<Path>> = Vec::new();
    for item in items {
        match item {
            ShapeItem::Group {
                items: sub,
                transform,
            } => {
                let (g_xf, g_op) = eval_transform(transform, frame);
                let xf = xf * g_xf;
                if drawable(&xf) {
                    render_shape_group(sub, frame, xf, opacity * g_op, active_trim, out, budget);
                }
            }
            ShapeItem::Path(prop) => {
                let p = bezier_to_path(&prop.eval(frame));
                add_path(&mut paths, p, active_trim, &xf, budget);
            }
            ShapeItem::Rect {
                position,
                size,
                roundness,
            } => {
                let pos = position.eval(frame);
                // A negative size draws the same box mirrored.
                let sz = size.eval(frame);
                let sz = Point::new(sz.x.abs(), sz.y.abs());
                let r = roundness.eval(frame);
                let rect = Rect::new(pos.x - sz.x * 0.5, pos.y - sz.y * 0.5, sz.x, sz.y);
                let radius = r.clamp(0.0, (sz.x * 0.5).min(sz.y * 0.5));
                let p = if radius > 0.0 {
                    Shape::rounded(rect, radius).to_path()
                } else {
                    Path::rect(rect)
                };
                add_path(&mut paths, p, active_trim, &xf, budget);
            }
            ShapeItem::Ellipse { position, size } => {
                let pos = position.eval(frame);
                let sz = size.eval(frame);
                let p = ellipse_path(pos, sz.x * 0.5, sz.y * 0.5);
                add_path(&mut paths, p, active_trim, &xf, budget);
            }
            ShapeItem::Fill {
                color,
                opacity: fop,
                rule,
            } => {
                let c = color.eval(frame);
                let a = (c.a * (fop.eval(frame) / 100.0) * opacity).clamp(0.0, 1.0);
                if a <= 0.0 {
                    continue;
                }
                let brush = Brush::Solid(c.with_alpha(a));
                let paint = PathPaint::Fill(*rule);
                paint_paths(&paths, &paint, &brush, xf, out, budget);
            }
            ShapeItem::Stroke {
                color,
                opacity: sop,
                width,
                cap,
                join,
                miter_limit,
            } => {
                let c = color.eval(frame);
                let a = (c.a * (sop.eval(frame) / 100.0) * opacity).clamp(0.0, 1.0);
                let w = width.eval(frame);
                if a <= 0.0 || w <= 0.0 {
                    continue;
                }
                let stroke = stroke_of(w, *cap, *join, *miter_limit);
                let brush = Brush::Solid(c.with_alpha(a));
                let paint = PathPaint::Stroke(stroke);
                paint_paths(&paths, &paint, &brush, xf, out, budget);
            }
            ShapeItem::GradientFill {
                radial,
                start,
                end,
                color_stops,
                raw_stops,
                opacity: gop,
                rule,
            } => {
                let a = ((gop.eval(frame) / 100.0) * opacity).clamp(0.0, 1.0);
                if a <= 0.0 {
                    continue;
                }
                let raw = raw_stops.eval(frame);
                if paths.is_empty() || !budget.work(raw.len()) {
                    continue;
                }
                let brush = build_gradient_brush(
                    *radial,
                    start.eval(frame),
                    end.eval(frame),
                    *color_stops,
                    &raw,
                    a,
                );
                if let Some(brush) = brush {
                    let paint = PathPaint::Fill(*rule);
                    paint_paths(&paths, &paint, &brush, xf, out, budget);
                }
            }
            ShapeItem::GradientStroke {
                radial,
                start,
                end,
                color_stops,
                raw_stops,
                opacity: gop,
                width,
                cap,
                join,
                miter_limit,
            } => {
                let a = ((gop.eval(frame) / 100.0) * opacity).clamp(0.0, 1.0);
                let w = width.eval(frame);
                if a <= 0.0 || w <= 0.0 {
                    continue;
                }
                let raw = raw_stops.eval(frame);
                if paths.is_empty() || !budget.work(raw.len()) {
                    continue;
                }
                if let Some(brush) = build_gradient_brush(
                    *radial,
                    start.eval(frame),
                    end.eval(frame),
                    *color_stops,
                    &raw,
                    a,
                ) {
                    let paint = PathPaint::Stroke(stroke_of(w, *cap, *join, *miter_limit));
                    paint_paths(&paths, &paint, &brush, xf, out, budget);
                }
            }
            ShapeItem::Trim { .. } => {}
        }
    }
}

/// Keeps `path` for the fills and strokes of its group, trimmed, if the frame
/// can still afford it and it lies somewhere a display could show.
fn add_path(
    paths: &mut Vec<Arc<Path>>,
    path: Path,
    trim: Option<(f32, f32, f32)>,
    xf: &Affine,
    budget: &mut Budget,
) {
    // Trimming measures every segment of the path.
    let cost = path.verbs().len() * if trim.is_some() { 16 } else { 1 };
    if !budget.work(cost) || !drawable_path(&path, xf) {
        return;
    }
    let path = match trim {
        Some((s, e, o)) => trim_path(&path, s, e, o),
        None => path,
    };
    paths.push(Arc::new(path));
}

fn paint_paths(
    paths: &[Arc<Path>],
    paint: &PathPaint,
    brush: &Brush,
    xf: Affine,
    out: &mut Scene,
    budget: &mut Budget,
) {
    for path in paths {
        if !budget.op(path.verbs().len()) {
            return;
        }
        let mut op = PathOp::new(Arc::clone(path), paint.clone(), brush.clone());
        op.transform = xf;
        out.push(Op::Path(op));
    }
}

fn stroke_of(width: f32, cap: LineCap, join: LineJoin, miter_limit: f32) -> Stroke {
    let mut stroke = Stroke::new(width.min(MAX_STROKE));
    stroke.cap = cap;
    stroke.join = join;
    stroke.miter_limit = miter_limit.min(100.0);
    stroke
}

fn build_gradient_brush(
    radial: bool,
    start: Point,
    end: Point,
    color_stops: usize,
    raw: &[f32],
    opacity: f32,
) -> Option<Brush> {
    if color_stops == 0 || raw.len() < color_stops * 4 {
        return None;
    }
    let alpha_base = color_stops * 4;
    let alpha_count = (raw.len().saturating_sub(alpha_base)) / 2;
    let mut stops = Vec::with_capacity(color_stops);
    for i in 0..color_stops {
        let base = i * 4;
        let offset = raw[base].clamp(0.0, 1.0);
        let r = raw[base + 1].clamp(0.0, 1.0);
        let g = raw[base + 2].clamp(0.0, 1.0);
        let b = raw[base + 3].clamp(0.0, 1.0);
        let mut a = opacity;
        if alpha_count > 0 {
            let mut matched = 1.0;
            for j in 0..alpha_count {
                let ao = raw[alpha_base + j * 2];
                let av = raw[alpha_base + j * 2 + 1];
                if (ao - offset).abs() < 1e-3 {
                    matched = av;
                    break;
                }
            }
            a = (matched * opacity).clamp(0.0, 1.0);
        }
        stops.push(GradientStop::new(offset, Color::new(r, g, b, a)));
    }
    if radial {
        let radius = (end.x - start.x).hypot(end.y - start.y).max(1e-3);
        Some(Brush::Radial(Arc::new(RadialGradient::new(
            start, radius, stops,
        ))))
    } else {
        Some(Brush::Linear(Arc::new(LinearGradient::new(
            start, end, stops,
        ))))
    }
}

fn bezier_to_path(shape: &BezierShape) -> Path {
    let mut path = Path::new();
    let n = shape.vertices.len();
    if n == 0 {
        return path;
    }
    path.move_to(shape.vertices[0]);
    let seg_count = if shape.closed { n } else { n - 1 };
    for i in 0..seg_count {
        let j = (i + 1) % n;
        let p0 = shape.vertices[i];
        let p1 = shape.vertices[j];
        let out_t = shape.out_tangents.get(i).copied().unwrap_or(Point::ZERO);
        let in_t = shape.in_tangents.get(j).copied().unwrap_or(Point::ZERO);
        if out_t == Point::ZERO && in_t == Point::ZERO {
            path.line_to(p1);
        } else {
            path.cubic_to(
                Point::new(p0.x + out_t.x, p0.y + out_t.y),
                Point::new(p1.x + in_t.x, p1.y + in_t.y),
                p1,
            );
        }
    }
    if shape.closed {
        path.close();
    }
    path
}

fn ellipse_path(center: Point, rx: f32, ry: f32) -> Path {
    if rx <= 0.0 || ry <= 0.0 {
        return Path::new();
    }
    const K: f32 = 0.552_284_8;
    let kx = rx * K;
    let ky = ry * K;
    let (cx, cy) = (center.x, center.y);
    let mut p = Path::new();
    p.move_to(Point::new(cx, cy - ry))
        .cubic_to(
            Point::new(cx + kx, cy - ry),
            Point::new(cx + rx, cy - ky),
            Point::new(cx + rx, cy),
        )
        .cubic_to(
            Point::new(cx + rx, cy + ky),
            Point::new(cx + kx, cy + ry),
            Point::new(cx, cy + ry),
        )
        .cubic_to(
            Point::new(cx - kx, cy + ry),
            Point::new(cx - rx, cy + ky),
            Point::new(cx - rx, cy),
        )
        .cubic_to(
            Point::new(cx - rx, cy - ky),
            Point::new(cx - kx, cy - ry),
            Point::new(cx, cy - ry),
        )
        .close();
    p
}

fn transform_path(path: &Path, xf: Affine) -> Path {
    let mut out = Path::new();
    for verb in path.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => {
                out.move_to(xf.transform_point(p));
            }
            PathVerb::LineTo(p) => {
                out.line_to(xf.transform_point(p));
            }
            PathVerb::QuadTo(c, p) => {
                out.quad_to(xf.transform_point(c), xf.transform_point(p));
            }
            PathVerb::CubicTo(c1, c2, p) => {
                out.cubic_to(
                    xf.transform_point(c1),
                    xf.transform_point(c2),
                    xf.transform_point(p),
                );
            }
            PathVerb::Close => {
                out.close();
            }
        }
    }
    out
}
