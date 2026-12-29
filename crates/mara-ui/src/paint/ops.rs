//! Helpers over scene operations.

use mara_scene::{Brush, Clip, Glyph, Op};
use mara_types::{Affine, Point, Rect};
use std::sync::Arc;

/// Rounds glyph origins to the renderer's quarter pixel and whole rows, which
/// keeps them exact when they are moved by whole pixels later.
pub(crate) fn quantize(ops: &mut [Op]) {
    for op in ops {
        if let Op::Glyphs(run) = op
            && run.transform == Affine::IDENTITY
        {
            for glyph in Arc::make_mut(&mut run.glyphs) {
                glyph.x = (glyph.x * 4.0 + 0.5).floor() * 0.25;
                glyph.y = (glyph.y + 0.5).floor();
            }
        }
    }
}

/// Moves operations by whole pixels. Geometry moves where nothing else turns
/// or scales it, so renderers keep their fast paths.
pub(crate) fn translate_all(ops: &mut [Op], by: Point) {
    if by == Point::ZERO {
        return;
    }
    for op in ops {
        translate(op, by);
    }
}

fn translate(op: &mut Op, by: Point) {
    let shift = Affine::translate(by.x, by.y);
    let plain = |transform: Affine| transform == Affine::IDENTITY;
    match op {
        Op::Rect(o) if plain(o.transform) => {
            o.shape.rect = o.shape.rect.translate(by);
            translate_brush(&mut o.brush, by);
        }
        Op::Border(o) if plain(o.transform) => {
            o.shape.rect = o.shape.rect.translate(by);
            for brush in &mut o.brushes {
                translate_brush(brush, by);
            }
        }
        Op::Shadow(o) if plain(o.transform) => o.shape.rect = o.shape.rect.translate(by),
        Op::Image(o) if plain(o.transform) => o.dest.rect = o.dest.rect.translate(by),
        Op::Video(o) if plain(o.transform) => o.dest.rect = o.dest.rect.translate(by),
        Op::Shader(o) if plain(o.transform) => o.shape.rect = o.shape.rect.translate(by),
        Op::Glyphs(o) if plain(o.transform) => {
            for Glyph { x, y, .. } in Arc::make_mut(&mut o.glyphs) {
                *x += by.x;
                *y += by.y;
            }
            translate_brush(&mut o.brush, by);
        }
        Op::PushLayer(layer) => {
            layer.bounds = layer.bounds.translate(by);
            match &mut layer.clip {
                Some(Clip::Shape(shape)) => shape.rect = shape.rect.translate(by),
                Some(Clip::Path(path, _)) => {
                    *path = Arc::new(super::layers::transform_path(path, shift));
                }
                None => {}
            }
            if let Some(backdrop) = &mut layer.backdrop {
                let backdrop = Arc::make_mut(backdrop);
                backdrop.shape.rect = backdrop.shape.rect.translate(by);
            }
            if let Some(mask) = &mut layer.mask {
                translate_brush(&mut mask.brush, by);
            }
            if let Some(projection) = &mut layer.projection {
                *projection = mara_types::Homography::from(shift)
                    * *projection
                    * mara_types::Homography::from(Affine::translate(-by.x, -by.y));
            }
        }
        _ => transform(op, shift),
    }
}

/// Brushes are placed in the space of what they paint.
fn translate_brush(brush: &mut Brush, by: Point) {
    let moved = |p: Point| Point::new(p.x + by.x, p.y + by.y);
    match brush {
        Brush::Solid(_) => {}
        Brush::Linear(g) => {
            let g = Arc::make_mut(g);
            (g.start, g.end) = (moved(g.start), moved(g.end));
        }
        Brush::Radial(g) => {
            let g = Arc::make_mut(g);
            g.center = moved(g.center);
        }
        Brush::Conic(g) => {
            let g = Arc::make_mut(g);
            g.center = moved(g.center);
        }
        Brush::Image(pattern) => {
            let pattern = Arc::make_mut(pattern);
            pattern.transform = Affine::translate(by.x, by.y) * pattern.transform;
        }
    }
}

/// Applies `outer` after the operation's own transform. Layers are left alone.
pub(crate) fn transform(op: &mut Op, outer: Affine) {
    let own = match op {
        Op::Rect(o) => &mut o.transform,
        Op::Border(o) => &mut o.transform,
        Op::Shadow(o) => &mut o.transform,
        Op::Path(o) => &mut o.transform,
        Op::Glyphs(o) => &mut o.transform,
        Op::Image(o) => &mut o.transform,
        Op::Video(o) => &mut o.transform,
        Op::Shader(o) => &mut o.transform,
        Op::PushLayer(_) | Op::PopLayer => return,
    };
    *own = outer * *own;
}

/// A generous estimate of where a painter operation draws, in its own space.
pub(crate) fn bounds(op: &Op) -> Option<Rect> {
    let (rect, transform) = match op {
        Op::Rect(o) => (o.shape.rect, o.transform),
        Op::Border(o) => (o.shape.rect, o.transform),
        Op::Shadow(o) => {
            let grow = (o.spread + o.blur).max(0.0);
            (o.shape.rect.translate(o.offset).outset(grow), o.transform)
        }
        Op::Path(o) => {
            let grow = match &o.paint {
                mara_scene::PathPaint::Stroke(stroke) => stroke.width * stroke.miter_limit.max(1.0),
                mara_scene::PathPaint::Fill(_) => 0.0,
            };
            (o.path.bounds()?.outset(grow), o.transform)
        }
        Op::Image(o) => (o.dest.rect, o.transform),
        Op::Video(o) => (o.dest.rect, o.transform),
        Op::Shader(o) => (o.shape.rect, o.transform),
        Op::Glyphs(_) | Op::PushLayer(_) | Op::PopLayer => return None,
    };
    Some(transform.transform_rect(rect))
}
