use crate::{Case, Limits, case};
use mara_testing::TestApp;
use mara_types::WindowEvent;
use mara_ui::{high_contrast, prelude::*};
use mara_widgets::{Theme, button, card, checkbox, switch, text_input, themed};

const CENTER: &str = "centered text starts on a whole pixel in Mara and between pixels in Chromium; the chips and letters match at 3x";

pub const CASES: &[Case] = &[
    case(
        "color-alpha",
        alpha,
        r#"
        <div style="position: relative; width: 240px; height: 160px">
          <div style="position: absolute; left: 0; top: 40px; width: 240px; height: 30px; background: #111827"></div>
          <div style="position: absolute; left: 0; top: 100px; width: 240px; height: 30px; background: #facc15"></div>
          <div style="position: absolute; left: 14px; top: 14px; width: 100px; height: 100px; background: #dc2626"></div>
          <div style="position: absolute; left: 64px; top: 34px; width: 100px; height: 100px; background: #2563eb80"></div>
          <div style="position: absolute; left: 112px; top: 54px; width: 100px; height: 100px; background: #16a34a40"></div>
          <div style="position: absolute; left: 180px; top: 8px; width: 50px; height: 50px; background: #00000001"></div>
          <div style="position: absolute; left: 30px; top: 128px; width: 190px; height: 24px; background: #ffffffc0"></div>
        </div>
    "#,
    ),
    case(
        "color-oklch",
        oklch,
        r#"
        <style>.r { display: flex; gap: 6px; margin-bottom: 8px } .r div { width: 38px; height: 30px }</style>
        <div style="padding: 10px">
          <div class="r"><div style="background: oklch(0.7 0.15 30)"></div><div style="background: oklch(0.7 0.15 100)"></div><div style="background: oklch(0.7 0.15 170)"></div><div style="background: oklch(0.7 0.15 250)"></div><div style="background: oklch(0.7 0.15 320)"></div></div>
          <div class="r"><div style="background: oklch(0.3 0.1 260)"></div><div style="background: oklch(0.5 0.1 260)"></div><div style="background: oklch(0.7 0.1 260)"></div><div style="background: oklch(0.9 0.05 260)"></div><div style="background: oklch(0.6 0.4 145)"></div></div>
          <div class="r"><div style="background: #2563eb"></div><div style="background: color-mix(in srgb, #2563eb 75%, #facc15)"></div><div style="background: color-mix(in srgb, #2563eb, #facc15)"></div><div style="background: color-mix(in srgb, #2563eb 25%, #facc15)"></div><div style="background: #facc15"></div></div>
          <div class="r"><div style="background: #2563eb"></div><div style="background: color-mix(in oklch, #2563eb 75%, #facc15)"></div><div style="background: color-mix(in oklch, #2563eb, #facc15)"></div><div style="background: color-mix(in oklch, #2563eb 25%, #facc15)"></div><div style="background: #facc15"></div></div>
        </div>
    "#,
    ),
    case("color-theme", theme, "")
        .size(360, 260)
        .own("widgets have Mara's own look"),
    case("color-high-contrast", high_contrast_card, "")
        .size(240, 80)
        .prepare(ask_for_contrast)
        .own("the reference browser cannot be told to ask for high contrast"),
    case(
        "color-contrast",
        contrast,
        r#"
        <style>.r { display: flex; gap: 6px; margin-bottom: 6px }
          .r div { width: 68px; height: 32px; line-height: 32px; text-align: center; font-weight: 600 }</style>
        <div style="padding: 10px">
          <div class="r"><div style="background: #000000; color: white">000000</div><div style="background: #1d4ed8; color: white">1d4ed8</div><div style="background: #b91c1c; color: white">b91c1c</div></div>
          <div class="r"><div style="background: #16a34a; color: black">16a34a</div><div style="background: #facc15; color: black">facc15</div><div style="background: #7dd3fc; color: black">7dd3fc</div></div>
          <div class="r"><div style="background: #6b7280; color: white">6b7280</div><div style="background: #9ca3af; color: black">9ca3af</div><div style="background: #ffffff; color: black">ffffff</div></div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0309,
            mean: 1.18,
        },
        CENTER,
    ),
];

pub const FLAWS: &[Case] = &[];

fn block(left: f32, top: f32, width: f32, height: f32, color: Color) -> Element {
    row()
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
        .bg(color)
}

fn alpha(_: Scope) -> Element {
    stack()
        .width(240.0)
        .height(160.0)
        .child(block(0.0, 40.0, 240.0, 30.0, Color::hex(0x111827)))
        .child(block(0.0, 100.0, 240.0, 30.0, Color::hex(0xfacc15)))
        .child(block(14.0, 14.0, 100.0, 100.0, Color::hex(0xdc2626)))
        .child(block(
            64.0,
            34.0,
            100.0,
            100.0,
            Color::rgba8(0x25, 0x63, 0xeb, 0x80),
        ))
        .child(block(
            112.0,
            54.0,
            100.0,
            100.0,
            Color::hex(0x16a34a).with_alpha(0.25),
        ))
        .child(block(180.0, 8.0, 50.0, 50.0, Color::rgba8(0, 0, 0, 1)))
        .child(block(
            30.0,
            128.0,
            190.0,
            24.0,
            Color::rgba8(255, 255, 255, 0xc0),
        ))
}

fn oklch(_: Scope) -> Element {
    let line = |colors: [Color; 5]| {
        row()
            .gap(6.0)
            .children(colors.map(|c| row().width(38.0).height(30.0).bg(c)))
    };
    let (blue, yellow) = (Color::hex(0x2563eb), Color::hex(0xfacc15));
    column()
        .padding(10.0)
        .gap(8.0)
        .child(line(
            [30.0, 100.0, 170.0, 250.0, 320.0].map(|h| Color::oklch(0.7, 0.15, h)),
        ))
        .child(line([
            Color::oklch(0.3, 0.1, 260.0),
            Color::oklch(0.5, 0.1, 260.0),
            Color::oklch(0.7, 0.1, 260.0),
            Color::oklch(0.9, 0.05, 260.0),
            Color::oklch(0.6, 0.4, 145.0),
        ]))
        .child(line(
            [0.0, 0.25, 0.5, 0.75, 1.0].map(|t| blue.mix(yellow, t)),
        ))
        .child(line(
            [0.0, 0.25, 0.5, 0.75, 1.0].map(|t| blue.mix_oklch(yellow, t)),
        ))
}

fn theme(cx: Scope) -> Element {
    let side = |cx: Scope, dark: bool| {
        let theme = cx.signal(if dark { Theme::dark() } else { Theme::light() });
        themed(theme, move |cx| {
            let on = cx.signal(true);
            let name = cx.signal(String::from("Ada"));
            card()
                .child(text(if dark { "Dark" } else { "Light" }))
                .child(text_input(name))
                .child(checkbox(on).label("Checked"))
                .child(switch(on).label("On"))
                .child(button("Save").primary())
        })
        .width(170.0)
    };
    row()
        .align(Align::Start)
        .child(side(cx, false))
        .child(side(cx, true))
}

fn high_contrast_card(_: Scope) -> Element {
    column().padding(14.0).child(
        row()
            .width(212.0)
            .height(52.0)
            .radius(10.0)
            .center()
            .bg(Color::WHITE)
            .border_width_rx(|| if high_contrast() { 3.0 } else { 1.0 })
            .border_color_rx(|| {
                if high_contrast() {
                    Color::BLACK
                } else {
                    Color::hex(0xd0d0d4)
                }
            })
            .child(text_rx(|| {
                if high_contrast() {
                    "High contrast"
                } else {
                    "Usual contrast"
                }
            })),
    )
}

fn ask_for_contrast(app: &mut TestApp) {
    app.window_event(WindowEvent::HighContrastChanged(true));
    app.settle();
}

fn contrast(_: Scope) -> Element {
    let chip = |rgb: u32| {
        let back = Color::hex(rgb);
        // WCAG: pick whichever of black and white contrasts more.
        let light = back.luminance();
        let fore = if 1.05 / (light + 0.05) >= (light + 0.05) / 0.05 {
            Color::WHITE
        } else {
            Color::BLACK
        };
        row()
            .width(68.0)
            .height(32.0)
            .center()
            .bg(back)
            .color(fore)
            .font_weight(600)
            .child(text(format!("{rgb:06x}")).line_height(LineHeight::Px(32.0)))
    };
    column().padding(10.0).gap(6.0).children(
        [
            [0x000000, 0x1d4ed8, 0xb91c1c],
            [0x16a34a, 0xfacc15, 0x7dd3fc],
            [0x6b7280, 0x9ca3af, 0xffffff],
        ]
        .map(|line| row().gap(6.0).children(line.map(chip))),
    )
}
