use crate::{Report, reference as r};
use mara_scene::{BorderOp, Image, ImageId, ImageOp, Op, RectOp, Scene, Shape};
use mara_types::{Affine, Color, Corners, Insets, Point, Rect};
use std::sync::Arc;

const N: usize = 48;

fn about_center(angle: f32) -> Affine {
    Affine::translate(24.0, 24.0)
        * Affine::rotate(angle.to_radians())
        * Affine::translate(-24.0, -24.0)
}

pub fn fringes(report: &mut Report) {
    use mara_scene::{Brush, GradientStop, ImagePattern, LinearGradient};

    let fill = Color::hex(0x20dd45);
    let rim = Color::hex(0x909090);
    for bg in [Color::hex(0xf4f4f4), Color::hex(0x141414)] {
        for angle in [0.0, 0.5, 28.0, 89.5] {
            for widths in [[0.35; 4], [1.0; 4], [1.25, 2.0, 3.0, 1.0]] {
                let m = about_center(angle);
                let rect = Rect::new(8.13, 9.79, 29.0, 27.0);
                let shape = Shape::new(rect, Corners::new(11.0, 6.0, 4.0, 0.0), 0.7);
                let [t, r, b, l] = widths;
                let inner = {
                    let mut contour = vec![r::inner(shape, widths.map(f64::from))];
                    r::map(&mut contour, m);
                    r::cover(N, N, &contour, false)
                };
                let mut outer = vec![r::shape(shape)];
                r::map(&mut outer, m);
                let outer = r::cover(N, N, &outer, false);
                let half = Insets::new(t * 0.5, r * 0.5, b * 0.5, l * 0.5);
                let [tl, tr, br, bl] = [11.0, 6.0, 4.0, 0.0_f32];
                let mid = Shape::new(
                    rect.inset(half),
                    Corners::new(
                        (tl - half.left.max(half.top)).max(0.0),
                        (tr - half.right.max(half.top)).max(0.0),
                        (br - half.right.max(half.bottom)).max(0.0),
                        (bl - half.left.max(half.bottom)).max(0.0),
                    ),
                    shape.smoothing,
                );
                let image = Image::new(ImageId(23), (2, 2), 0, vec![fill.to_premul_bgra8(); 4]);
                for brush in [
                    Some(Brush::Solid(fill)),
                    Some(Brush::Linear(Arc::new(LinearGradient::new(
                        Point::new(8.0, 0.0),
                        Point::new(36.0, 0.0),
                        [GradientStop::new(0.0, fill), GradientStop::new(1.0, fill)],
                    )))),
                    Some(Brush::Image(Arc::new(ImagePattern::new(image.clone())))),
                    None,
                ] {
                    let mut s = Scene::new((N as u32, N as u32), bg);
                    let dest = if widths.iter().all(|w| *w >= 1.0) {
                        mid
                    } else {
                        shape
                    };
                    if let Some(brush) = brush {
                        let mut op = RectOp::new(dest, brush);
                        op.transform = m;
                        s.push(Op::Rect(op));
                    } else {
                        let mut op = ImageOp::new(image.clone(), dest);
                        op.src = Some(Rect::new(0.3, 0.5, 1.2, 1.1));
                        op.transform = m;
                        s.push(Op::Image(op));
                    }
                    let mut op = BorderOp::new(shape, Insets::new(t, r, b, l), rim);
                    op.transform = m;
                    s.push(Op::Border(op));
                    let pixels = crate::render(&s);
                    for (i, &color) in pixels.iter().enumerate() {
                        if inner[i] <= 0.0001 && outer[i] > 0.001 {
                            let [blue, green, red, _] = color.to_le_bytes();
                            // The clear and the rim are both gray. A hint of
                            // the green fill takes the pixel off their line.
                            assert!(
                                blue.abs_diff(green) <= 1 && red.abs_diff(green) <= 1,
                                "fringe at ({}, {}) for {angle} deg and {widths:?}: {color:08x}",
                                i % N,
                                i / N
                            );
                        }
                    }
                    let channel = |out: f64, inside: f64| {
                        f64::from(bg.g) * (1.0 - out)
                            + f64::from(rim.g) * (out - inside)
                            + f64::from(fill.g) * inside
                    };
                    let expected: Vec<_> = outer
                        .iter()
                        .zip(&inner)
                        .map(|(&a, &b)| channel(a, b))
                        .collect();
                    report.check(
                        "fringe color",
                        || format!("{angle} deg {widths:?}"),
                        &s,
                        8,
                        &expected,
                    );
                }
            }
        }
    }
}

pub fn border_colors(report: &mut Report) {
    for widths in [[1.0; 4], [1.0, 2.4, 1.9, 3.8]] {
        let [t, r, b, l] = widths;
        let outer = Rect::new(7.21, 8.53, 29.0, 27.0);
        let inner = outer.inset(Insets::new(t, r, b, l));
        let top: r::Contour = vec![
            (outer.x, outer.y),
            (outer.right(), outer.y),
            (inner.right(), inner.y),
            (inner.x, inner.y),
        ]
        .into_iter()
        .map(|(x, y)| (f64::from(x), f64::from(y)))
        .collect();
        for angle in [0.0, 0.5, 6.0, 42.0, 89.0] {
            let m = about_center(angle);
            let mut contours = [top.clone()];
            r::map(&mut contours, m);
            let expected = r::cover(N, N, &contours, false);
            let mut op = BorderOp::new(outer, Insets::new(t, r, b, l), Color::BLACK);
            op.brushes[0] = Color::hex(0xff0000).into();
            op.transform = m;
            let mut s = Scene::new((N as u32, N as u32), Color::TRANSPARENT);
            s.push(Op::Border(op));
            report.check(
                "two-color joins",
                || format!("{angle} deg {widths:?}"),
                &s,
                16,
                &expected,
            );
        }
    }
}
