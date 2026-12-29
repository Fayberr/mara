use crate::{Report, reference as r};
use mara_scene::{
    BlendMode, Clip, FillRule, Layer, Mask, MaskMode, Op, Path, PathOp, PathPaint, RectOp, Scene,
    ShadowOp, Shape,
};
use mara_types::{Affine, Color, Point, Rect};
use std::sync::Arc;

const N: usize = 48;

fn scene(clear: Color) -> Scene {
    Scene::new((N as u32, N as u32), clear)
}

pub fn effects(report: &mut Report) {
    for offset in [0.1, 0.28, 0.5, 0.76] {
        let shift = Affine::translate(offset, 1.0 - offset);
        let shape = Shape::rounded(Rect::new(8.0, 9.0, 29.0, 25.0), 5.0);
        let mut world = shape;
        world.rect = shift.transform_rect(shape.rect);
        let white = Color::WHITE;
        let opacity = 0.6;
        let mask = 0.5;
        let mut layer = Layer::new(world.rect);
        layer.clip = Some(Clip::Shape(world));
        layer.opacity = opacity;
        layer.mask = Some(Mask::new(white.with_alpha(mask), MaskMode::Alpha));
        layer.blend = BlendMode::Multiply;
        let clear = Color::hex(0xbababa);
        let mut s = scene(clear);
        s.push_layer(layer);
        let mut op = RectOp::new(shape, Color::BLACK);
        op.transform = shift;
        s.push(Op::Rect(op));
        s.pop_layer();
        let coverage = r::cover(N, N, &[r::shape(world)], false);
        let expected = coverage
            .iter()
            .map(|&a| f64::from(clear.r) * (1.0 - a * f64::from(opacity * mask)))
            .collect::<Vec<_>>();
        report.check(
            "opacity, mask, blend",
            || format!("offset {offset}"),
            &s,
            16,
            &expected,
        );

        let path = Arc::new(Path::circle(world.rect.center(), 10.1));
        let expected = r::cover(N, N, &r::filled(&path), false);
        let mut s = scene(Color::TRANSPARENT);
        let mut layer = Layer::new(Rect::new(0.0, 0.0, N as f32, N as f32));
        layer.clip = Some(Clip::Path(path.clone(), FillRule::NonZero));
        s.push_layer(layer.clone());
        s.push_layer(layer);
        s.push(Op::Path(PathOp::new(
            path,
            PathPaint::Fill(FillRule::NonZero),
            white,
        )));
        s.pop_layer();
        s.pop_layer();
        report.check(
            "repeated path clip",
            || format!("offset {offset}"),
            &s,
            24,
            &expected,
        );
    }
    for inset in [false, true] {
        for angle in [0.5_f32, 3.0, 33.0, 88.0] {
            for offset in [Point::ZERO, Point::new(0.3, -0.5), Point::new(-1.7, 0.6)] {
                let shape = Rect::new(-10.6, -8.7, 22.1, 17.9);
                let moved = shape.translate(offset);
                let intersection = shape.intersect(moved).expect("shadow and box overlap");
                let transform = Affine::translate(24.0, 24.0) * Affine::rotate(angle.to_radians());
                let mut contours = vec![
                    r::shape(if inset { shape.into() } else { moved.into() }),
                    r::reversed(r::shape(intersection.into())),
                ];
                r::map(&mut contours, transform);
                let expected = r::cover(N, N, &contours, false);
                let mut s = scene(Color::TRANSPARENT);
                let mut op = ShadowOp::new(shape, Color::WHITE, offset, 0.0);
                op.transform = transform;
                op.inset = inset;
                s.push(Op::Shadow(op));
                report.check(
                    "hard shadow",
                    || format!("{angle} deg, {offset:?}, inset {inset}"),
                    &s,
                    24,
                    &expected,
                );
            }
        }
    }
}
