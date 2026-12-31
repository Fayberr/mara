//! The six stages of the Visual Lab.

use mara::prelude::*;
use mara::scene::{BlendMode, Glass, Path};

use crate::style::*;
use mara::ui::Gradient;

use super::{DEEP, JADE, LILAC, Lab, PALE, ROSE, exhibit, parameter};

fn stage() -> Element {
    stack()
        .radius_rx(settings().radius)
        .overflow(Overflow::Hidden)
}

fn filled(element: Element) -> Element {
    element.full().absolute().top(0.0).left(0.0)
}

pub(super) fn glass_card(
    lab: Lab,
    motion: Keyframes<f32>,
    phase: Signal<f32>,
    running: Memo<bool>,
) -> Element {
    let art = stage()
        .center()
        .child(dynamic(move |_| {
            if running.get() {
                filled(glass_scene(motion.clone().forever().play()))
            } else {
                filled(glass_scene(phase))
            }
        }))
        .child(
            column()
                .width(340.0)
                .max_width(pct(92.0))
                .height(116.0)
                .center()
                .gap(6.0)
                .radius(28.0)
                .smoothing(0.8)
                .bg(Color::rgba8(22, 18, 56, 105))
                .border(1.0, Color::rgba8(255, 255, 255, 190))
                .shadow(Shadow::new(0.0, 14.0, 34.0, Color::rgba8(8, 10, 40, 110)))
                .color(Color::WHITE)
                .glass_rx(move || Glass {
                    refraction: lab.glass.get(),
                    thickness: 26.0,
                    dispersion: 2.2,
                    rim_light: 0.7,
                    noise: 0.02,
                })
                .child(text("Sea glass").font_size(22.0).font_weight(700))
                .child(text("Bends what moves behind it").font_size(11.0)),
        );
    exhibit(
        "Refracting glass",
        "Real refraction with color fringes",
        art,
        [parameter("Refraction", lab.glass, 0.0, 40.0, 1.0)],
    )
}

/// Bold stripes that cover the whole panel, with drifting discs so the glass has work to show.
fn glass_scene(time: impl Reactive<f32>) -> Element {
    canvas(move |p, size| {
        let (w, h) = (size.width, size.height);
        let t = time.get() * std::f32::consts::TAU;
        // A plain ground and a vertical ramp: a slanted gradient costs far more per frame.
        p.fill_rect(
            Rect::new(0.0, 0.0, w, h),
            linear_gradient(180.0, [DEEP, Color::hex(0x4a2a6a)]),
        );
        let slant = h * 0.6;
        let step = 72.0;
        let colors = [JADE, PALE, ROSE, LILAC];
        let count = ((w + slant) / step).ceil() as i32 + 2;
        for i in 0..count {
            // The stripes stand still, so a frame repaints only where the discs move.
            let x = (i - 2) as f32 * step;
            let mut band = Path::new();
            band.move_to(Point::new(x, h))
                .line_to(Point::new(x + slant, 0.0))
                .line_to(Point::new(x + slant + step * 0.36, 0.0))
                .line_to(Point::new(x + step * 0.36, h))
                .close();
            p.fill_path(band, colors[i.rem_euclid(4) as usize].with_alpha(0.9));
        }
        for (i, color) in [PALE, JADE, ROSE].into_iter().enumerate() {
            let turn = t + i as f32 * 2.1;
            let center = Point::new(
                w * (0.24 + 0.26 * i as f32) + turn.cos() * w * 0.08,
                h * 0.5 + turn.sin() * h * 0.22,
            );
            p.circle(center, h * 0.17, color);
            p.circle(center, h * 0.07, Color::WHITE);
        }
    })
}

pub(super) fn soft_card(lab: Lab) -> Element {
    let ink = Color::hex(0x2a3150);
    let edge = Color::hex(0xd1345b);
    let shadow = move || {
        let blur = lab.shadow.get();
        Shadow::new(0.0, blur * 0.45, blur, Color::rgba8(30, 36, 80, 105))
    };
    let tile = move |label: &'static str, smoothing: Box<dyn Fn() -> f32>| {
        column()
            .gap(14.0)
            .align(Align::Center)
            .child(
                row()
                    .size(112.0)
                    .radius(40.0)
                    .smoothing_rx(smoothing)
                    .bg(linear_gradient(150.0, [LILAC, Color::hex(0x6c5ad6)]))
                    .shadow_rx(shadow),
            )
            .child(text(label).font_size(12.0).font_weight(650).color(ink))
    };
    let outline = move |smoothing: Box<dyn Fn() -> f32>, color: Color| {
        row()
            .size(112.0)
            .absolute()
            .top(0.0)
            .left(0.0)
            .radius(40.0)
            .smoothing_rx(smoothing)
            .border(1.5, color)
    };
    let art = stage()
        .bg(linear_gradient(
            180.0,
            [Color::hex(0xf3f4f9), Color::hex(0xdfe2ee)],
        ))
        .center()
        .child(
            row()
                .gap(34.0)
                .align(Align::Center)
                .justify(Justify::Center)
                .child(tile("Rounded", Box::new(|| 0.0)))
                .child(tile("Squircle", Box::new(move || lab.rounds.get())))
                .child(
                    column()
                        .gap(14.0)
                        .align(Align::Center)
                        .child(
                            stack()
                                .size(112.0)
                                .child(outline(Box::new(|| 0.0), edge))
                                .child(outline(Box::new(move || lab.rounds.get()), ink)),
                        )
                        .child(text("Outlines").font_size(12.0).font_weight(650).color(ink)),
                ),
        );
    exhibit(
        "Squircles and shadow",
        "A squircle eases into its corner, without a seam",
        art,
        [
            parameter("Smoothing", lab.rounds, 0.0, 1.0, 0.05),
            parameter("Shadow", lab.shadow, 0.0, 60.0, 1.0),
        ],
    )
}

const HEXAGON: [(f32, f32); 6] = [
    (25.0, 3.0),
    (75.0, 3.0),
    (100.0, 50.0),
    (75.0, 97.0),
    (25.0, 97.0),
    (0.0, 50.0),
];

/// A five pointed star whose inner corners sit `inner` percent from the middle.
fn star(inner: f32) -> ClipShape {
    let points: Vec<_> = (0..10)
        .map(|i| {
            let radius = if i % 2 == 0 { 52.0 } else { inner * 0.52 };
            let turn = std::f32::consts::TAU * i as f32 / 10.0;
            (
                pct(50.0 + radius * turn.sin()),
                pct(52.0 - radius * turn.cos()),
            )
        })
        .collect();
    ClipShape::polygon(points)
}

pub(super) fn clip_card(lab: Lab) -> Element {
    let shape = |element: Element, fill: Gradient| {
        element
            .size(132.0)
            .center()
            .bg(fill)
            .color(Color::WHITE)
            .cursor(CursorIcon::Pointer)
            .focusable(true)
            .role(Role::Button)
            .active(|s| s.opacity(0.8))
            .hover(|s| s.opacity(0.92))
            .on_click(move || lab.hits.update(|n| *n += 1))
    };
    let art = stage().bg_rx(tone(|p| p.sunken)).center().child(
        row()
            .gap(24.0)
            .align(Align::Center)
            .justify(Justify::Center)
            .child(
                shape(row(), conic_gradient(200.0, [ROSE, PALE, JADE, ROSE]))
                    .clip_rx(move || star(lab.shape.get()))
                    .aria_label("Star shaped button"),
            )
            .child(
                shape(row(), linear_gradient(140.0, [JADE, DEEP]))
                    .clip(ClipShape::polygon(HEXAGON.map(|(x, y)| (pct(x), pct(y)))))
                    .aria_label("Test the clip boundary")
                    .test_id("lab-clip")
                    .child(
                        text_rx(move || match lab.hits.get() {
                            1 => "1 hit".into(),
                            n => format!("{n} hits"),
                        })
                        .font_size(18.0)
                        .font_weight(700),
                    ),
            )
            .child(
                shape(row(), radial_gradient([PALE, ROSE, LILAC]))
                    .rounded_full()
                    .aria_label("Round button"),
            ),
    );
    exhibit(
        "Clip geometry",
        "Clicks follow the outline, not the box",
        art,
        [parameter("Star", lab.shape, 20.0, 75.0, 1.0)],
    )
}

pub(super) fn blend_card(lab: Lab) -> Element {
    let disc = move |x: f32, y: f32, color: Color| {
        row()
            .size(148.0)
            .rounded_full()
            .bg(color)
            .translate(x, y)
            .blend_rx(move || {
                [
                    BlendMode::Screen,
                    BlendMode::Multiply,
                    BlendMode::Difference,
                ][lab.blend.get()]
            })
    };
    let art = stage()
        .center()
        .bg_rx(move || {
            // Multiply needs a light ground and the others a dark one.
            if lab.blend.get() == 1 {
                Color::hex(0xf2f0ea)
            } else {
                Color::hex(0x0e0d16)
            }
        })
        .child(
            stack()
                .full()
                .absolute()
                .top(0.0)
                .left(0.0)
                .center()
                .mask_rx(move || {
                    linear_gradient(
                        90.0,
                        [
                            (0.0, Color::WHITE),
                            (lab.mask.get(), Color::WHITE),
                            (1.0, Color::TRANSPARENT),
                        ],
                    )
                })
                .child(disc(-92.0, 18.0, JADE))
                .child(disc(0.0, -30.0, ROSE))
                .child(disc(92.0, 18.0, Color::hex(0x5a6cf0))),
        );
    exhibit(
        "Blend and mask",
        "Blend modes, faded by a gradient mask",
        art,
        [
            segmented(lab.blend, ["Screen", "Multiply", "Difference"]).into_element(),
            parameter("Mask", lab.mask, 0.0, 1.0, 0.05),
        ],
    )
}

pub(super) fn tilt_card(cx: Scope, lab: Lab) -> Element {
    let hover = cx.signal(Point::new(0.35, -0.3));
    let spring = Spring::new(260.0, 25.0);
    let pitch = animated(move || -hover.get().y * lab.tilt.get(), spring);
    let yaw = animated(move || hover.get().x * lab.tilt.get(), spring);
    let art = stage()
        .center()
        .bg(linear_gradient(
            180.0,
            [Color::hex(0x17142b), Color::hex(0x2a1d45)],
        ))
        .on_pointer_move(move |e| {
            let p = e.local_position();
            let size = e.size();
            if size.width > 0.0 && size.height > 0.0 {
                hover.set(Point::new(
                    2.0 * p.x / size.width - 1.0,
                    2.0 * p.y / size.height - 1.0,
                ));
            }
        })
        .on_pointer_leave(move |_| hover.set(Point::new(0.35, -0.3)))
        .child(
            column()
                .width(360.0)
                .max_width(pct(92.0))
                .height(168.0)
                .padding(20.0)
                .justify(Justify::SpaceBetween)
                .radius(22.0)
                .perspective(520.0)
                .rotate_x_rx(pitch)
                .rotate_y_rx(yaw)
                .bg(linear_gradient(135.0, [ROSE, LILAC, JADE]))
                .border(1.0, Color::rgba8(255, 255, 255, 130))
                .shadow(Shadow::new(0.0, 18.0, 36.0, Color::rgba8(0, 0, 0, 120)))
                .color(Color::WHITE)
                .child(glyph(
                    "M3 16L12 3L21 16L12 21Z M3 16L21 16 M12 3V21",
                    44.0,
                    || Color::WHITE,
                ))
                .child(
                    column()
                        .gap(4.0)
                        .child(text("Pointer tilt").font_size(22.0).font_weight(700))
                        .child(text("Move across the stage").font_size(12.0)),
                ),
        );
    exhibit(
        "Perspective",
        "The card turns in three dimensions",
        art,
        [parameter("Tilt", lab.tilt, 0.0, 30.0, 1.0)],
    )
}

pub(super) fn wave_card(
    lab: Lab,
    motion: Keyframes<f32>,
    phase: Signal<f32>,
    running: Memo<bool>,
) -> Element {
    let art = stage()
        .bg(linear_gradient(
            180.0,
            [Color::hex(0x0b1026), Color::hex(0x1a1040)],
        ))
        .child(dynamic(move |_| {
            if running.get() {
                filled(wave(motion.clone().forever().play(), lab.wave))
            } else {
                filled(wave(phase, lab.wave))
            }
        }));
    exhibit(
        "Wave field",
        "A canvas drawn anew each frame",
        art,
        [parameter("Amplitude", lab.wave, 0.0, 1.0, 0.05)],
    )
}

fn wave(time: impl Reactive<f32>, amplitude: Signal<f32>) -> Element {
    canvas(move |p, size| {
        let t = time.get() * std::f32::consts::TAU;
        let level = amplitude.get();
        let (w, h) = (size.width, size.height);
        for track in 0..11 {
            let u = track as f32 / 10.0;
            let color = if u < 0.5 {
                JADE.mix(LILAC, u * 2.0)
            } else {
                LILAC.mix(PALE, u * 2.0 - 1.0)
            };
            let mut curve = Path::new();
            for point in 0..=60 {
                let x = point as f32 / 60.0;
                let harmonic = (x * 9.0 + u * 2.6 - t).sin();
                let y = h * (0.14 + u * 0.72)
                    + harmonic * (x * std::f32::consts::PI).sin() * h * 0.2 * level;
                let point = Point::new(x * w, y);
                if x == 0.0 {
                    curve.move_to(point);
                } else {
                    curve.line_to(point);
                }
            }
            p.stroke_path(curve, 2.0, color);
        }
    })
}
