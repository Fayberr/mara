//! Scenes for what a GPU does differently from the CPU tier.

use std::sync::Arc;

use mara_scene::*;
use mara_types::{Affine, Color, Corners, Point};

use super::art::*;

fn transformed() -> Scene {
    let mut s = Scene::new((420, 300), Color::hex(0x121a26));
    let image = wallpaper((200, 120));
    for i in 0..5 {
        let angle = 0.13 + i as f32 * 0.37;
        let at = Affine::translate(80.0 + i as f32 * 65.0, 70.5)
            * Affine::rotate(angle)
            * Affine::translate(-30.0, -20.0);
        let mut op = RectOp::new(round(0.0, 0.0, 60.0, 40.0, 11.0), Color::hex(0x8fd5c4));
        op.transform = at;
        s.push(Op::Rect(op));
        let mut border = BorderOp::new(
            squircle(rect(-4.0, -4.0, 68.0, 48.0), 15.0),
            3.0,
            Color::hex(0xf2b880),
        );
        border.transform = at;
        s.push(Op::Border(border));
    }
    let mut op = ImageOp::new(image.clone(), round(0.0, 0.0, 150.0, 90.0, 18.0));
    op.transform = Affine::translate(60.0, 160.0) * Affine::rotate(-0.21);
    s.push(Op::Image(op));
    let mut op = ImageOp::new(image, round(0.0, 0.0, 50.0, 30.0, 6.0));
    op.transform = Affine::translate(250.25, 150.75) * Affine::scale(1.7, 1.9);
    op.opacity = 0.7;
    s.push(Op::Image(op));
    let brush = gradient(
        Point::new(0.0, 0.0),
        Point::new(120.0, 0.0),
        [Color::hex(0xe96999), Color::hex(0x6c8cff)],
    );
    let mut op = RectOp::new(
        Shape::new(rect(0.0, 0.0, 120.0, 36.0), Corners::from(18.0), 1.0),
        brush,
    );
    op.transform = Affine::translate(240.0, 250.0) * Affine::rotate(0.11);
    s.push(Op::Rect(op));
    s
}

/// Nested rounded clips, path clips, opacity groups and every blend mode.
fn groups() -> Scene {
    let mut s = Scene::new((480, 360), Color::hex(0xdfe4ea));
    let modes = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ];
    let image = wallpaper((480, 360));
    put_image(&mut s, image, round(0.0, 0.0, 480.0, 360.0, 0.0));
    for (i, mode) in modes.into_iter().enumerate() {
        let x = 8.0 + (i % 4) as f32 * 118.0;
        let y = 8.0 + (i / 4) as f32 * 88.0;
        let outer = rect(x, y, 108.0, 80.0);
        let mut layer = Layer::new(outer);
        layer.blend = mode;
        layer.opacity = 0.86;
        layer.clip = Some(Clip::Shape(Shape::rounded(outer, 22.0)));
        s.push_layer(layer);
        fill(&mut s, outer, Color::hex(0x3a6ea5));
        let inner = rect(x + 10.5, y + 12.0, 80.0, 50.0);
        let mut clip = Layer::new(inner);
        clip.clip = Some(Clip::Shape(Shape::rounded(inner, 25.0)));
        s.push_layer(clip);
        fill(&mut s, rect(x, y, 70.0, 80.0), Color::hex(0xf0a060));
        fill(
            &mut s,
            rect(x + 30.0, y + 20.0, 90.0, 80.0),
            Color::hex(0x70d0b0).with_alpha(0.7),
        );
        s.pop_layer();
        s.pop_layer();
    }
    s
}

/// Thousands of small overlapping primitives of several kinds, so that batching
/// reorders whatever it can.
fn many() -> Scene {
    let mut s = Scene::new((640, 480), Color::hex(0x0e131c));
    let image = wallpaper((64, 48));
    for i in 0..900_u32 {
        let x = (i * 37 % 610) as f32;
        let y = (i * 53 % 455) as f32 + 0.25 * (i % 4) as f32;
        let hue = Color::new(
            (i % 7) as f32 / 7.0,
            (i % 11) as f32 / 11.0,
            (i % 13) as f32 / 13.0,
            0.85,
        );
        match i % 6 {
            0 => fill(&mut s, round(x, y, 30.0, 22.0, 6.0), hue),
            1 => stroke(&mut s, round(x, y, 26.0, 26.0, 13.0), 2.0, hue),
            2 => shadow(&mut s, round(x, y, 24.0, 18.0, 5.0), 0.5, 6.0, 3.0),
            3 => label(&mut s, x, y + 12.0, 11.0, "MARA", hue),
            4 => put_image(&mut s, image.clone(), round(x, y, 20.0, 15.0, 4.0)),
            _ => {
                let mut path = Path::new();
                path.move_to(Point::new(x, y + 20.0));
                path.line_to(Point::new(x + 14.0, y));
                path.quad_to(
                    Point::new(x + 28.0, y + 4.0),
                    Point::new(x + 26.0, y + 22.0),
                );
                path.close();
                s.push(Op::Path(PathOp::new(
                    Arc::new(path),
                    PathPaint::Fill(FillRule::NonZero),
                    hue,
                )));
            }
        }
    }
    s
}

pub(super) fn scenes() -> [(&'static str, Scene); 3] {
    [
        ("transforms", transformed()),
        ("groups", groups()),
        ("many", many()),
    ]
}
