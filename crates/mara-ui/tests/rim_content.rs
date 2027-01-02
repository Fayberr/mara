//! Content cut to the round corners of a box meets the border without letting
//! through what is behind the two.

mod common;

use common::{Harness, Pixels};
use mara_scene::Op;
use mara_types::{Color, Size};
use mara_ui::prelude::*;

const PAGE: u32 = 0xffffff;
const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
const SIZE: f32 = 64.0;
/// Where the box is, and how large.
const BOX: (f32, f32) = (8.0, 48.0);

fn ui(scale: f32, root: impl Fn() -> Element + 'static) -> Pixels {
    let config = UiConfig {
        size: Size::new(SIZE, SIZE),
        scale,
        ..UiConfig::default()
    };
    Harness::with(
        move |_| {
            stack().size(SIZE).bg(Color::hex(PAGE)).child(
                root()
                    .absolute()
                    .left(BOX.0)
                    .top(BOX.0)
                    .size(BOX.1)
                    .overflow(Overflow::Hidden),
            )
        },
        config,
    )
    .render()
}

/// Whether a point is in a square with round corners, `inset` from the box.
fn inside(x: f32, y: f32, scale: f32, radius: f32, inset: f32) -> bool {
    let (from, to) = (BOX.0 * scale + inset, (BOX.0 + BOX.1) * scale - inset);
    let r = (radius * scale - inset).max(0.0);
    let past = |v: f32| (from + r - v).max(v - (to - r)).max(0.0);
    let (dx, dy) = (past(x), past(y));
    x >= from && x <= to && y >= from && y <= to && dx * dx + dy * dy <= r * r
}

/// How much of each pixel of the upper left corner the border and its inside
/// take, from 32 by 32 samples, for the pixels an edge goes through.
fn corner(scale: f32, radius: f32, width: f32) -> Vec<(u32, u32, f32, f32)> {
    let inset = (width * scale).floor().max(1.0);
    let end = ((BOX.0 + radius) * scale).ceil() as u32;
    let kind = |x: f32, y: f32| {
        let within = |inset| inside(x, y, scale, radius, inset);
        u32::from(within(0.0)) + u32::from(within(inset))
    };
    let mut pixels = Vec::new();
    for (x, y) in (0..end).flat_map(|y| (0..end).map(move |x| (x, y))) {
        let at = |v: u32, n: u32| v as f32 + (n as f32 + 0.5) / 32.0;
        let counts = (0..1024).fold([0.0; 3], |mut counts, n| {
            counts[kind(at(x, n % 32), at(y, n / 32)) as usize] += 1.0 / 1024.0;
            counts
        });
        if counts.iter().all(|&share| share < 1.0) {
            pixels.push((x, y, counts[1], counts[2]));
        }
    }
    pixels
}

/// Mean and largest difference from the exact colors, as shares of full strength.
fn error(pixels: &Pixels, corner: &[(u32, u32, f32, f32)], line: u32, child: u32) -> (f32, f32) {
    let channel = |color: u32, i: usize| ((color >> (16 - 8 * i)) & 0xff) as f32 / 255.0;
    let (mut sum, mut worst) = (0.0, 0.0_f32);
    for &(x, y, rim, inner) in corner {
        for i in 0..3 {
            let exact = rim * channel(line, i)
                + inner * channel(child, i)
                + (1.0 - rim - inner) * channel(PAGE, i);
            let off = (f32::from(pixels.at(x, y)[i]) / 255.0 - exact).abs();
            sum += off;
            worst = worst.max(off);
        }
    }
    (sum / (3 * corner.len()) as f32, worst)
}

#[test]
fn the_page_does_not_show_between_a_border_and_what_it_surrounds() {
    for scale in SCALES {
        for (radius, width) in [(12.0, 1.0), (16.0, 2.0), (20.0, 4.0), (24.0, 1.0)] {
            let corner = corner(scale, radius, width);
            for (line, child) in [
                (0x000000, 0x000000),
                (0x111111, 0xff3355),
                (0xff3355, 0x111111),
            ] {
                let pixels = ui(scale, move || {
                    column()
                        .radius(radius)
                        .border(width, Color::hex(line))
                        .child(row().grow(1.0).bg(Color::hex(child)))
                });
                let (mean, worst) = error(&pixels, &corner, line, child);
                let limit = if (width * scale).floor() < 2.0 {
                    (0.02, 0.07)
                } else {
                    (0.005, 0.03)
                };
                assert!(
                    mean < limit.0 && worst < limit.1,
                    "scale {scale} radius {radius} width {width} {line:06x} around {child:06x}: {mean} {worst}"
                );
            }
        }
    }
}

/// Black content in a black border, on white: nothing within the outline may
/// be lighter than the same shape drawn in one piece.
#[test]
fn content_and_border_of_one_color_are_one_shape() {
    type Style = fn(Element) -> Element;
    let looks: [(&str, Style); 6] = [
        ("round", |e| e.radius(18.0)),
        ("oval", |e| e.radius_xy((22.0, 14.0))),
        ("cut", |e| e.radius(14.0).corner_shape(CornerShape::Cut)),
        ("turned", |e| e.radius(18.0).rotate(20.0)),
        ("faded", |e| e.radius(18.0).opacity(0.99)),
        ("sides", |e| {
            e.radius(18.0).border_width((2.0, 5.0, 3.0, 4.0))
        }),
    ];
    for scale in SCALES {
        for (name, look) in looks {
            let split = ui(scale, move || {
                // Larger than the box, so that only the clip ends it.
                let inner = row().absolute().left(-5.0).top(-5.0).size(60.0);
                let inner = inner.bg(Color::BLACK);
                look(column().border(3.0, Color::BLACK)).child(inner)
            });
            let whole = ui(scale, move || {
                look(column().border(3.0, Color::BLACK)).bg(Color::BLACK)
            });
            for (x, y) in (0..split.height).flat_map(|y| (0..split.width).map(move |x| (x, y))) {
                let (a, b) = (split.at(x, y)[0], whole.at(x, y)[0]);
                assert!(
                    a.abs_diff(b) <= 5,
                    "{name}, scale {scale}: {a}, not {b}, at {x}, {y}"
                );
            }
        }
    }
}

#[test]
fn bars_and_raised_children_stay_inside_the_border() {
    let red = Color::hex(0xff0000);
    for scale in SCALES {
        let pixels = ui(scale, move || {
            column()
                .radius(4.0)
                .border(4.0, Color::BLACK)
                .child(row().grow(1.0).bg(red))
                .child(
                    row()
                        .absolute()
                        .left(-10.0)
                        .top(10.0)
                        .width(70.0)
                        .height(10.0)
                        .z_index(1)
                        .bg(red),
                )
        });
        for y in [12.0, 24.0, 40.0] {
            let at = |x: f32| pixels.at((x * scale) as u32, ((BOX.0 + y) * scale) as u32);
            assert_eq!(at(BOX.0 + 3.5), [0; 3], "scale {scale}");
            assert_eq!(at(BOX.0 + 4.5), [255, 0, 0], "scale {scale}");
            assert_eq!(at(BOX.0 + BOX.1 - 3.5), [0; 3], "scale {scale}");
        }
    }
}

/// Only round corners need the border on top.
#[test]
fn a_box_with_square_corners_or_a_translucent_border_is_cut_inside_it() {
    let clip = |radius: f32, border: Color| {
        let ui = Harness::new(move |_| {
            column()
                .size(40.0)
                .radius(radius)
                .border(4.0, border)
                .overflow(Overflow::Hidden)
                .child(row().grow(1.0).bg(Color::WHITE))
        });
        let ops = ui.ui.scene().ops();
        let bounds = ops.iter().find_map(|op| match op {
            Op::PushLayer(layer) => Some(layer.bounds.width),
            _ => None,
        });
        bounds.expect("a clip")
    };
    assert_eq!(clip(0.0, Color::BLACK), 32.0);
    assert_eq!(clip(4.0, Color::BLACK), 32.0);
    assert_eq!(clip(12.0, Color::BLACK.with_alpha(0.5)), 32.0);
    assert_eq!(clip(12.0, Color::BLACK), 36.0);
}

/// Cutting children must not change the outer edge of a box, whose shadow would
/// otherwise show as a fringe around its corners.
#[test]
fn a_card_has_the_same_outer_edge_with_and_without_children() {
    for scale in SCALES {
        for (radius, width) in [(12.0, 1.0), (16.0, 2.0), (20.0, 4.0)] {
            for shadow in [None, Some(0.0), Some(6.0)] {
                let card = move |children: usize| {
                    ui(scale, move || {
                        let mut card = column()
                            .radius(radius)
                            .border(width, Color::hex(0xe2e8f0))
                            .bg(Color::WHITE);
                        if let Some(blur) = shadow {
                            card = card.shadow(Shadow::new(0.0, 2.0, blur, Color::BLACK));
                        }
                        card.children((0..children).map(|_| row().grow(1.0).bg(Color::WHITE)))
                    })
                };
                let (bare, filled) = (card(0), card(2));
                let limit = if (width * scale).floor() < 2.0 { 24 } else { 3 };
                for (x, y) in (0..bare.height).flat_map(|y| (0..bare.width).map(move |x| (x, y))) {
                    let (a, b) = (bare.at(x, y)[0], filled.at(x, y)[0]);
                    assert!(
                        a.abs_diff(b) <= limit,
                        "scale {scale}, border {width}, shadow {shadow:?}: {b}, not {a}, at {x}, {y}"
                    );
                }
            }
        }
    }
}
