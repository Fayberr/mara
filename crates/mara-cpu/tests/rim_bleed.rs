//! Rim-bleed regression tests: when a covering child paints over a contrasting
//! parent background inside a clip, every rim pixel must lie on the straight
//! mix between the canvas color and the child color (at most 2 of 255 away).

use mara_cpu::{CpuRenderer, Target};
use mara_scene::*;
use mara_types::{Color, Point, Rect};
use std::sync::Arc;

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

fn channels(px: u32) -> [f32; 3] {
    [
        ((px >> 16) & 0xff) as f32,
        ((px >> 8) & 0xff) as f32,
        (px & 0xff) as f32,
    ]
}

/// Shortest L-infinity distance from `px` to the segment connecting `a` and `b`.
fn segment_distance(px: u32, a: u32, b: u32) -> f32 {
    let p = channels(px);
    let a = channels(a);
    let b = channels(b);
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if len2 == 0.0 {
        return (p[0] - a[0])
            .abs()
            .max((p[1] - a[1]).abs())
            .max((p[2] - a[2]).abs());
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + (p[2] - a[2]) * d[2]) / len2)
        .clamp(0.0, 1.0);
    let er = a[0] + d[0] * t;
    let eg = a[1] + d[1] * t;
    let eb = a[2] + d[2] * t;
    (p[0] - er)
        .abs()
        .max((p[1] - eg).abs())
        .max((p[2] - eb).abs())
}

fn scene_for(kind: &str, scale: f32) -> (Scene, u32, u32) {
    let w = (120.0 * scale).round() as u32;
    let h = (120.0 * scale).round() as u32;
    let bg = Color::WHITE;
    let parent = Color::hex(0x0f172a);
    let child = Color::hex(0xf59e0b);
    let r = Rect::new(20.0 * scale, 20.0 * scale, 80.0 * scale, 80.0 * scale);
    let mut s = Scene::new((w, h), bg);
    let mut layer = Layer::new(r);
    layer.clip = Some(match kind {
        "circle" => Clip::Shape(Shape::rounded(r, 40.0 * scale)),
        "rounded" => Clip::Shape(Shape::rounded(r, 18.0 * scale)),
        "pentagon" => {
            let pts = [
                (0.5, 0.0),
                (1.0, 0.38),
                (0.82, 1.0),
                (0.18, 1.0),
                (0.0, 0.38),
            ];
            let mut p = Path::new();
            for (i, (fx, fy)) in pts.iter().enumerate() {
                let pt = Point::new(r.x + r.width * fx, r.y + r.height * fy);
                if i == 0 {
                    p.move_to(pt);
                } else {
                    p.line_to(pt);
                }
            }
            p.close();
            Clip::Path(Arc::new(p), FillRule::NonZero)
        }
        "hole" => {
            let mut p = Path::rect(r);
            let cx = r.x + r.width * 0.5;
            let cy = r.y + r.height * 0.5;
            let hole = Path::circle(Point::new(cx, cy), 22.0 * scale);
            for verb in hole.verbs() {
                match *verb {
                    PathVerb::MoveTo(pt) => {
                        p.move_to(pt);
                    }
                    PathVerb::LineTo(pt) => {
                        p.line_to(pt);
                    }
                    PathVerb::QuadTo(c, pt) => {
                        p.quad_to(c, pt);
                    }
                    PathVerb::CubicTo(a, b, pt) => {
                        p.cubic_to(a, b, pt);
                    }
                    PathVerb::Close => {
                        p.close();
                    }
                }
            }
            Clip::Path(Arc::new(p), FillRule::EvenOdd)
        }
        _ => unreachable!(),
    });
    s.push_layer(layer);
    s.push(Op::Rect(RectOp::new(r, parent)));
    s.push(Op::Rect(RectOp::new(r, child)));
    s.pop_layer();
    (s, bg.to_premul_bgra8(), child.to_premul_bgra8())
}

#[test]
fn covering_child_has_no_parent_bleed_on_cpu_rim() {
    let mut r = CpuRenderer::new();
    for scale in [1.0, 1.25] {
        for kind in ["circle", "rounded", "pentagon", "hole"] {
            let (scene, canvas, child) = scene_for(kind, scale);
            let (w, h) = scene.size;
            let mut px = vec![0u32; (w * h) as usize];
            r.render(
                &scene,
                &Damage::Full,
                &mut NoGlyphs,
                &mut Target::new(&mut px, w, h),
            );
            let worst = px
                .iter()
                .map(|&p| segment_distance(p, canvas, child))
                .fold(0.0f32, f32::max);
            assert!(
                worst <= 2.0,
                "cpu {kind} scale={scale}: worst rim bleed {worst:.2} > 2.0"
            );
        }
    }
}
