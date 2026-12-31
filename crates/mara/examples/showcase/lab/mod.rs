//! What the engine draws, each thing on a wide stage with its own sliders.

mod stages;

use mara::prelude::*;

use crate::style::*;
use mara::ui::Gradient;

use self::stages::{blend_card, clip_card, glass_card, soft_card, tilt_card, wave_card};

#[derive(Clone, Copy)]
pub struct Lab {
    angle: Signal<f32>,
    space: Signal<usize>,
    shape: Signal<f32>,
    rounds: Signal<f32>,
    shadow: Signal<f32>,
    blend: Signal<usize>,
    mask: Signal<f32>,
    glass: Signal<f32>,
    tilt: Signal<f32>,
    wave: Signal<f32>,
    moving: Signal<bool>,
    hits: Signal<u32>,
}

impl Lab {
    pub fn new(cx: Scope) -> Self {
        Self {
            angle: cx.signal(120.0),
            space: cx.signal(3),
            shape: cx.signal(42.0),
            rounds: cx.signal(1.0),
            shadow: cx.signal(36.0),
            blend: cx.signal(0),
            mask: cx.signal(0.8),
            glass: cx.signal(16.0),
            tilt: cx.signal(16.0),
            wave: cx.signal(0.7),
            moving: cx.signal(true),
            hits: cx.signal(0),
        }
    }
}

pub fn view(cx: Scope, lab: Lab) -> Element {
    let motion = Keyframes::new(ms(6000), [(0.0, 0.0), (1.0, 1.0)]);
    let phase = cx.signal(0.0);
    let settings = settings();
    let running =
        cx.memo(move || lab.moving.get() && !settings.reduced.get() && !mara::ui::reduced_motion());
    page("visual-lab-scroll")
        .child(
            row()
                .align(Align::Center)
                .gap(16.0)
                .child(
                    page_title(
                        "Visual Lab",
                        "Explore how surfaces, color and motion are drawn.",
                    )
                    .grow(1.0),
                )
                .child(switch(lab.moving).label("Animate").test_id("lab-motion")),
        )
        .child(gradient_card(lab))
        .child(
            grid()
                .grid_columns(Tracks::auto_fill(440.0))
                .gap(14.0)
                .shrink(0.0)
                .child(glass_card(lab, motion.clone(), phase, running))
                .child(soft_card(lab))
                .child(clip_card(lab))
                .child(blend_card(lab))
                .child(tilt_card(cx, lab))
                .child(wave_card(lab, motion, phase, running)),
        )
}

const PALE: Color = Color::hex(0xf6c98b);
const ROSE: Color = Color::hex(0xe0607a);
const JADE: Color = Color::hex(0x2fb8a4);
const DEEP: Color = Color::hex(0x23306b);
const LILAC: Color = Color::hex(0xa58bea);

fn parameter(name: &'static str, sig: Signal<f32>, low: f32, high: f32, step: f32) -> Element {
    row()
        .height(28.0)
        .shrink(0.0)
        .gap(8.0)
        .align(Align::Center)
        .child(muted(name).width(78.0).font_size(12.0))
        .child(
            slider(sig)
                .range(low, high)
                .step(step)
                .grow(1.0)
                .aria_label(name),
        )
        .child(
            text_rx(move || {
                if step >= 1.0 {
                    format!("{:.0}", sig.get())
                } else {
                    format!("{:.2}", sig.get())
                }
            })
            .font_family("JetBrains Mono")
            .font_size(11.0)
            .width(42.0)
            .text_align(TextAlign::Right),
        )
}

fn gradient_card(lab: Lab) -> Element {
    let theme = use_theme();
    surface(column())
        .shrink(0.0)
        .padding(14.0)
        .gap(10.0)
        .child(
            row()
                .align(Align::Center)
                .gap(10.0)
                .child(text("Gradient atlas").font_weight(650).grow(1.0))
                .child(
                    select(lab.space, ["sRGB", "Linear sRGB", "OKLab", "OKLCH", "HSL"])
                        .width(136.0)
                        .test_id("lab-color-space"),
                ),
        )
        .child(
            grid()
                .grid_columns([fr(1.0), fr(1.0), fr(1.0), fr(1.0), fr(1.0)])
                .gap(8.0)
                .children(
                    ["Linear", "Radial", "Conic", "Reflect", "Repeat"]
                        .iter()
                        .enumerate()
                        .map(|(i, label)| {
                            column()
                                .min_width(0.0)
                                .gap(5.0)
                                .child(
                                    row()
                                        .height(128.0)
                                        .radius_rx(move || theme.with(|t| t.radius.md))
                                        .bg_rx(move || swatch(i, lab.angle.get(), lab.space.get())),
                                )
                                .child(muted(*label).font_size(11.0))
                        }),
                ),
        )
        .child(parameter("Angle", lab.angle, 0.0, 360.0, 1.0))
}

fn swatch(kind: usize, angle: f32, space: usize) -> Gradient {
    let gradient = match kind {
        0 => linear_gradient(angle, [DEEP, JADE, PALE]),
        1 => radial_gradient([PALE, ROSE, DEEP])
            .ellipse()
            .at(pct(angle / 4.0), pct(34.0)),
        2 => conic_gradient(angle, [DEEP, ROSE, PALE, JADE, DEEP]),
        3 => linear_gradient(angle, [(0.0, DEEP), (0.25, JADE), (0.42, PALE)]).reflect(),
        _ => linear_gradient(angle, [(0.0, DEEP), (0.25, JADE), (0.42, PALE)]).repeat(),
    };
    match space {
        1 => gradient.linear_srgb(),
        2 => gradient.oklab(),
        3 => gradient.oklch(),
        4 => gradient.hsl(),
        _ => gradient,
    }
}

/// A card with a stage that takes all the height its row leaves, above its controls.
fn exhibit<const N: usize>(
    title: &'static str,
    note: &'static str,
    art: Element,
    controls: [Element; N],
) -> Element {
    surface(column())
        .padding(14.0)
        .gap(10.0)
        .min_width(0.0)
        .child(
            row()
                .gap(10.0)
                .align(Align::Baseline)
                .child(text(title).font_weight(650))
                .child(muted(note).font_size(11.0).min_width(0.0).ellipsis(true)),
        )
        .child(art.grow(1.0).min_height(220.0).shrink(0.0))
        .children(controls)
}
