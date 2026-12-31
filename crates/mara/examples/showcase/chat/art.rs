use mara::prelude::*;
use mara::scene::Path;

use super::model::PEOPLE_DATA;

fn polygon(p: &mut Painter, points: &[(f32, f32)], color: Color) {
    if let Some((&(x, y), tail)) = points.split_first() {
        let mut path = Path::new();
        path.move_to(Point::new(x, y));
        for &(x, y) in tail {
            path.line_to(Point::new(x, y));
        }
        path.close();
        p.fill_path(path, color);
    }
}

pub fn avatar(person: usize, size: f32, online: bool) -> Element {
    let data = PEOPLE_DATA[person];
    let [base, ink] = data.colors.map(Color::hex);
    let dot = tone(|p| p.surface);
    stack()
        .size(size)
        .shrink(0.0)
        .child(
            canvas(move |p, _| {
                let bounds = Rect::new(0.0, 0.0, size, size);
                p.fill_rounded(
                    bounds,
                    size / 2.0,
                    linear_gradient(135.0, [base, base.mix(Color::BLACK, 0.35)]),
                );
                let at = |x, y| Point::new(size * x, size * y);
                let shade = base.mix(Color::BLACK, 0.66);
                let points = |list: &[(f32, f32)]| -> Vec<(f32, f32)> {
                    list.iter().map(|&(x, y)| (size * x, size * y)).collect()
                };
                let dot_at = |p: &mut Painter, x, y, r: f32, color| {
                    p.fill_path(Path::circle(at(x, y), size * r), color);
                };
                match person {
                    // A cat.
                    0 => {
                        let head = points(&[
                            (0.23, 0.55),
                            (0.25, 0.24),
                            (0.41, 0.35),
                            (0.61, 0.35),
                            (0.75, 0.21),
                            (0.79, 0.56),
                            (0.65, 0.76),
                            (0.35, 0.76),
                        ]);
                        polygon(p, &head, ink);
                        dot_at(p, 0.39, 0.53, 0.031, shade);
                        dot_at(p, 0.61, 0.53, 0.031, shade);
                        polygon(p, &points(&[(0.46, 0.6), (0.54, 0.6), (0.5, 0.66)]), shade);
                    }
                    // Rings of a ripple.
                    1 => {
                        for i in 0..4 {
                            let radius = size * (0.11 + 0.08 * i as f32);
                            p.stroke_path(
                                Path::circle(at(0.47, 0.52), radius),
                                1.0,
                                ink.with_alpha(0.9 - 0.13 * i as f32),
                            );
                        }
                        dot_at(p, 0.60, 0.34, 0.10, ink);
                    }
                    // A face with a fringe.
                    2 => {
                        dot_at(p, 0.5, 0.51, 0.27, ink);
                        dot_at(p, 0.40, 0.49, 0.035, shade);
                        dot_at(p, 0.61, 0.49, 0.035, shade);
                        p.line(at(0.44, 0.65), at(0.59, 0.61), 1.15, shade);
                        let fringe = points(&[
                            (0.23, 0.45),
                            (0.27, 0.26),
                            (0.55, 0.19),
                            (0.75, 0.38),
                            (0.48, 0.38),
                            (0.38, 0.48),
                        ]);
                        polygon(p, &fringe, shade);
                    }
                    // Sound bars.
                    3 => {
                        for (x, height) in [(0.27, 0.48), (0.50, 0.30), (0.73, 0.40)] {
                            p.line(
                                at(x, 0.52 - height / 2.0),
                                at(x, 0.52 + height / 2.0),
                                size * 0.075,
                                ink,
                            );
                        }
                    }
                    // A face with round glasses.
                    4 => {
                        dot_at(p, 0.5, 0.54, 0.28, ink);
                        for x in [0.39, 0.61] {
                            p.stroke_path(Path::circle(at(x, 0.51), size * 0.095), 1.2, shade);
                        }
                        p.line(at(0.47, 0.50), at(0.53, 0.50), 1.2, shade);
                        p.line(at(0.43, 0.69), at(0.57, 0.69), 1.2, shade);
                    }
                    // A bird.
                    6 => {
                        dot_at(p, 0.47, 0.56, 0.24, ink);
                        dot_at(p, 0.58, 0.37, 0.155, ink);
                        polygon(
                            p,
                            &points(&[(0.70, 0.32), (0.88, 0.38), (0.70, 0.45)]),
                            shade,
                        );
                        polygon(p, &points(&[(0.12, 0.42), (0.36, 0.48), (0.28, 0.66)]), ink);
                        dot_at(p, 0.61, 0.35, 0.035, shade);
                    }
                    // A quilt of diamonds.
                    7 => {
                        for (x, y, alpha) in [
                            (0.50, 0.26, 1.0),
                            (0.28, 0.50, 0.65),
                            (0.72, 0.50, 0.65),
                            (0.50, 0.74, 1.0),
                            (0.50, 0.50, 0.35),
                        ] {
                            polygon(
                                p,
                                &points(&[
                                    (x, y - 0.11),
                                    (x + 0.11, y),
                                    (x, y + 0.11),
                                    (x - 0.11, y),
                                ]),
                                ink.with_alpha(alpha),
                            );
                        }
                    }
                    // A flower.
                    8 => {
                        for i in 0..6 {
                            let turn = std::f32::consts::TAU * i as f32 / 6.0;
                            dot_at(p, 0.5 + 0.2 * turn.cos(), 0.5 + 0.2 * turn.sin(), 0.12, ink);
                        }
                        dot_at(p, 0.5, 0.5, 0.11, shade);
                    }
                    _ => {}
                }
            })
            .full(),
        )
        .children((person == 5).then(|| {
            row().full().absolute().top(0.0).center().child(
                text("KV")
                    .font_size(size * 0.31)
                    .font_weight(720)
                    .color(ink),
            )
        }))
        .children(online.then(|| {
            row()
                .absolute()
                .bottom(0.0)
                .right(0.0)
                .size(10.0)
                .rounded_full()
                .bg(Color::hex(0x56c895))
                .border_rx(move || (2.0, dot()))
        }))
}

use crate::style::tone;

pub const FRAMES: &[&str] = &["Jade Inlet", "Hollow Ridge", "Last Light"];
pub const INKS: [[u32; 5]; 3] = [
    [0x9fbfaf, 0x496e62, 0x527363, 0x244d46, 0x162f30],
    [0xb7bdcc, 0x646e8c, 0x737d99, 0x414c69, 0x252c43],
    [0xf8cb94, 0xaf695a, 0xbf836f, 0x794856, 0x412e44],
];

pub fn landscape(index: usize) -> Element {
    let [sky, horizon, far, near, bottom] = INKS[index].map(Color::hex);
    canvas(move |p, size| {
        let (w, h) = (size.width, size.height);
        let sun = h * 0.22;
        let center = Point::new(
            w * (0.65 - index as f32 * 0.13) + sun * 0.5,
            h * 0.15 + sun * 0.5,
        );
        p.fill_path(
            Path::circle(center, sun * 0.5),
            Color::hex(0xffe6bb).with_alpha(0.78),
        );
        for (i, paint) in [far, near, bottom].into_iter().enumerate() {
            let line = 0.44 + i as f32 * 0.18;
            let ridge = [
                (0.0, line + 0.04),
                (0.12, line - 0.05),
                (0.25, line - 0.23 + index as f32 * 0.03),
                (0.42, line - 0.02),
                (0.60, line + 0.08),
                (0.77, line - 0.15),
                (1.0, line),
                (1.0, 1.0),
                (0.0, 1.0),
            ];
            let coords = ridge.map(|(x, y)| (w * x, h * y));
            polygon(p, &coords, paint);
        }
        for i in 0..7 {
            let t = i as f32;
            let x = w * (0.36 + t * 0.043);
            let y = h * (0.79 + t * 0.026);
            p.fill_rounded(
                Rect::new(x.round(), y.round(), (w * (0.17 - t * 0.012)).round(), 1.0),
                0.5,
                sky.with_alpha(0.30),
            );
        }
    })
    .bg(linear_gradient(180.0, [sky, horizon]))
}
