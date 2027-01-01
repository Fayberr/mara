//! Helpers over scene operations.

use mara_scene::{Brush, Clip, Glyph, LineCap, LineJoin, Op, Stroke};
use mara_types::{Affine, Point};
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
        #[cfg(feature = "3d")]
        Op::Space(o) if plain(o.transform) => o.dest.rect = o.dest.rect.translate(by),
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
                #[cfg(feature = "effects")]
                {
                    backdrop.place = backdrop.place.map(|(shape, own)| (shape, shift * own));
                }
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
            if let Some((from, _)) = &mut g.focus {
                *from = moved(*from);
            }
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

/// Applies `outer` after the operation's own transform. Layers have none, so what they cut
/// and blur is moved.
pub(crate) fn transform(op: &mut Op, outer: Affine) {
    let own = match op {
        Op::PushLayer(_) if is_translation(outer) => {
            return translate(op, Point::new(outer.0[4], outer.0[5]));
        }
        Op::PushLayer(layer) => return super::layers::transform_layer(layer, outer),
        Op::PopLayer => return,
        Op::Rect(o) => &mut o.transform,
        Op::Border(o) => &mut o.transform,
        Op::Shadow(o) => &mut o.transform,
        Op::Path(o) => &mut o.transform,
        Op::Glyphs(o) => &mut o.transform,
        Op::Image(o) => &mut o.transform,
        Op::Video(o) => &mut o.transform,
        Op::Shader(o) => &mut o.transform,
        #[cfg(feature = "3d")]
        Op::Space(o) => &mut o.transform,
    };
    *own = outer * *own;
}

/// Replays scene coordinates at the physical scale of the exported picture.
#[cfg(feature = "export")]
pub(crate) fn scale_for_export(op: &mut Op, scale: f32, to: Affine) {
    match op {
        Op::PushLayer(layer) => super::layers::scale_for_export(layer, scale, to),
        op => {
            #[cfg(feature = "effects")]
            if let Op::Shader(shader) = op {
                super::layers::scale_effect(&mut shader.effect, scale);
            }
            transform(op, to);
        }
    }
}

pub(crate) fn is_translation(transform: Affine) -> bool {
    transform.0[..4] == Affine::IDENTITY.0[..4]
}

/// How far a stroke reaches from its path, joins and caps included.
pub(crate) fn stroke_reach(stroke: &Stroke) -> f32 {
    let join = match stroke.join {
        LineJoin::Miter => stroke.miter_limit.max(1.0),
        LineJoin::Round | LineJoin::Bevel => 1.0,
    };
    let cap = match stroke.cap {
        LineCap::Square => std::f32::consts::SQRT_2,
        LineCap::Butt | LineCap::Round => 1.0,
    };
    (stroke.width * 0.5 * join.max(cap)).max(0.0)
}

/// Appends what a canvas drew, moved to `place`, which scales evenly and moves by whole
/// pixels.
pub(crate) fn place_drawing(drawn: &[Op], place: Affine, out: &mut Vec<Op>) {
    out.reserve(drawn.len());
    for op in drawn {
        let mut op = op.clone();
        let settles = match &op {
            Op::Glyphs(_) => true,
            Op::Rect(rect) => rect.transform != Affine::IDENTITY,
            _ => false,
        };
        transform(&mut op, place);
        if settles {
            settle(&mut op);
        }
        if let Op::PushLayer(layer) = &mut op {
            layer.bounds = super::layers::round_out(layer.bounds);
        }
        out.push(op);
    }
}

/// Text is laid out in device pixels and scaled back to the drawing's. Once it is only moved
/// again it needs no transform, and is then drawn exactly as the text of an element is.
fn settle(op: &mut Op) {
    let own = match op {
        Op::Rect(o) => &mut o.transform,
        Op::Glyphs(o) => &mut o.transform,
        _ => return,
    };
    let [a, b, c, d, e, f] = own.0;
    let near = |v: f32, one: f32| (v - one).abs() <= 1e-6;
    if near(a, 1.0) && near(d, 1.0) && near(b, 0.0) && near(c, 0.0) {
        *own = Affine::IDENTITY;
        translate(op, Point::new(e, f));
    }
}
