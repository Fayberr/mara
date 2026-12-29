//! Text that is filled, outlined or shadowed, beside `background-clip: text`,
//! `-webkit-text-stroke` and `text-shadow`.

use crate::{Case, Limits, case, image::Picture, reference};
use mara_ui::prelude::*;
use mara_ui::{Gradient, TextRun};

const GRAY: &str = "Chromium draws clipped text with gray smoothing, Mara keeps subpixel edges; shapes, line breaks and colors match at 8x";
const LINE: &str = "gray against subpixel smoothing as in the other fills, and CSS leaves underline and strike position to the renderer, 1 to 2 px apart";
const STROKE: &str = "Chromium miters the joins of an outline and Mara rounds them, and some baselines differ by one device pixel; edges match at 8x";
const SHADE: &str = "the blur differs by a few levels and Chromium rounds glyph origins differently; positions and colors match at 4x";
const TURNED: &str =
    "Mara antialiases turned glyphs in gray while Chromium keeps colored subpixel edges";

pub const CASES: &[Case] = &[
    case(
        "text-fill-gradient",
        gradient_headline,
        r#"
        <style>.f { color: transparent; -webkit-background-clip: text; background-clip: text }</style>
        <div style="padding: 10px; font-weight: 800; font-size: 40px; line-height: 44px">
          <div class="f" style="background-image: linear-gradient(90deg, #16a34a, #2563eb, #c026d3)">Northern lights rise</div>
          <div class="f" style="margin-top: 8px; background-image: linear-gradient(180deg, #f97316, #7c2d12)">Embers</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.049,
            mean: 1.4,
        },
        GRAY,
    ),
    case(
        "text-fill-word",
        gradient_word,
        r#"
        <style>.f { color: transparent; -webkit-background-clip: text; background-clip: text }</style>
        <div style="padding: 10px; font-weight: 700; font-size: 30px; line-height: 40px">
          <div>Paint the <span class="f" style="background-image: linear-gradient(90deg, #f97316, #db2777)">midnight</span> sky</div>
          <div style="margin-top: 10px">A <span class="f" style="background-image: linear-gradient(180deg, #22d3ee, #1e3a8a)">deep</span> blue sea</div>
          <div>The <span class="f" style="background-image: linear-gradient(90deg, #65a30d, #0f766e)">long way</span> home</div>
        </div>
    "#,
    )
    .size(240, 280)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.023,
            mean: 0.85,
        },
        GRAY,
    ),
    case(
        "text-fill-emoji-underline",
        emoji_underline,
        r#"
        <style>.f { color: transparent; -webkit-background-clip: text; background-clip: text;
          background-image: linear-gradient(90deg, #dc2626, #7c3aed) }</style>
        <div style="padding: 10px; font-weight: 600; font-size: 24px; line-height: 36px; text-decoration-skip-ink: none">
          <div class="f" style="text-decoration: underline">Sunny <span style="color: black">😀</span> days ahead</div>
          <div class="f" style="text-decoration: line-through">Cloudy and grey</div>
          <div class="f">Rain <span style="color: black">🌈</span> then sun</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.075,
            mean: 4.8,
        },
        LINE,
    ),
    case(
        "text-fill-picture",
        picture_fill,
        r#"
        <style>.f { color: transparent; -webkit-background-clip: text; background-clip: text;
          background: url(assets/boxes-photo.png) center / cover; -webkit-background-clip: text; text-align: center }</style>
        <div style="padding: 8px 0; font-weight: 900; font-size: 64px; line-height: 72px">
          <div class="f">MARA</div>
          <div class="f">shows</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.043,
            mean: 1.18,
        },
        GRAY,
    ),
    case(
        "text-fill-inherited",
        inherited_fill,
        r#"
        <style>.f { color: transparent; -webkit-background-clip: text; background-clip: text;
          background-image: linear-gradient(90deg, #ea580c, #9333ea) }</style>
        <div style="padding: 10px; font-weight: 700; font-size: 24px; line-height: 34px">
          <div class="f">Inherited by each line</div>
          <div class="f" style="width: 120px">A narrow one</div>
          <div style="color: #0f766e">A color of its own</div>
          <div class="f" style="background-image: linear-gradient(90deg, #2563eb, #0891b2)">A fill of its own</div>
        </div>
    "#,
    )
    .size(240, 230)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0285,
            mean: 0.85,
        },
        GRAY,
    ),
    case(
        "text-stroke",
        stroke,
        r#"
        <div style="padding: 8px; font-weight: 800; font-size: 44px; line-height: 50px; color: #fbbf24">
          <div style="-webkit-text-stroke: 1px #111827">Ogs 80&amp;Q</div>
          <div style="-webkit-text-stroke: 4px #1d4ed8">Ogs 80&amp;Q</div>
          <div style="-webkit-text-stroke: 7px #be123c">Ogs 80&amp;Q</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.138,
            mean: 5.0,
        },
        STROKE,
    ),
    case(
        "text-stroke-behind",
        stroke_behind,
        r#"
        <div style="padding: 8px; font-weight: 800; font-size: 44px; line-height: 50px; color: #fbbf24; paint-order: stroke fill">
          <div style="-webkit-text-stroke: 3px #111827">Ogs 80&amp;Q</div>
          <div style="-webkit-text-stroke: 8px #1d4ed8">Ogs 80&amp;Q</div>
          <div style="-webkit-text-stroke: 12px #be123c">Ogs 80&amp;Q</div>
        </div>
    "#,
    )
    .size(240, 180)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.075,
            mean: 3.5,
        },
        STROKE,
    ),
    case(
        "text-stroke-only",
        stroke_only,
        r#"
        <div style="padding: 8px; font-weight: 800; font-size: 44px; line-height: 50px; color: transparent">
          <div style="-webkit-text-stroke: 1px #111827">Hollow Oo</div>
          <div style="-webkit-text-stroke: 2px #2563eb">Hollow Oo</div>
          <div style="-webkit-text-stroke: 3px rgba(190, 18, 60, 0.5)">Hollow Oo</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.13,
            mean: 4.3,
        },
        STROKE,
    ),
    case(
        "text-shadow",
        shadows,
        r#"
        <div style="padding: 10px; font-weight: 700; font-size: 30px; line-height: 40px; color: #111827">
          <div style="text-shadow: 3px 3px 0 #fca5a5">Hard shadow</div>
          <div style="text-shadow: 2px 4px 6px rgba(0, 0, 0, 0.5)">Soft shadow</div>
          <div style="text-shadow: 2px 2px 0 #f97316, 4px 4px 0 #facc15, 6px 6px 0 #22c55e">Stacked three</div>
          <div style="text-shadow: 4px 4px 2px rgba(37, 99, 235, 0.6)">Both 😀🌈</div>
        </div>
    "#,
    )
    .size(240, 190)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0047,
            mean: 0.86,
        },
        SHADE,
    ),
    case(
        "text-shadow-neon",
        neon,
        r#"
        <div style="width: 240px; height: 160px; background: #0f172a; padding: 14px; font-weight: 700; font-size: 44px; line-height: 62px; text-align: center">
          <div style="color: #fdf4ff; text-shadow: 0 0 4px #f0abfc, 0 0 12px #d946ef, 0 0 24px #c026d3">OPEN</div>
          <div style="color: transparent; -webkit-text-stroke: 1.5px #67e8f9; text-shadow: 0 0 10px #06b6d4">LATE</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.018,
            mean: 1.95,
        },
        SHADE,
    ),
    case(
        "text-paint-scaled",
        together,
        r#"
        <style>.f { color: transparent; -webkit-background-clip: text; background-clip: text }</style>
        <div style="padding: 8px; font-weight: 800; font-size: 32px; line-height: 40px">
          <div class="f" style="background-image: linear-gradient(90deg, #16a34a, #2563eb)">Gradient text</div>
          <div style="color: #fde047; -webkit-text-stroke: 2px #111827">Outlined Oo</div>
          <div style="color: #111827; text-shadow: 2px 3px 4px rgba(0, 0, 0, 0.45)">Shadowed</div>
        </div>
    "#,
    )
    .size(240, 140)
    .scale(1.25)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.066,
            mean: 2.3,
        },
        STROKE,
    ),
    case(
        "text-paint-turned",
        turned,
        r#"
        <style>.f { color: transparent; -webkit-background-clip: text; background-clip: text }</style>
        <div style="position: relative; width: 240px; height: 160px">
          <div style="position: absolute; left: 20px; top: 22px; width: 200px; transform: rotate(17deg); text-align: center; font-weight: 800; font-size: 30px; line-height: 38px">
            <div class="f" style="background-image: linear-gradient(90deg, #f97316, #7c3aed)">Turned fill</div>
            <div style="color: white; -webkit-text-stroke: 2px #1d4ed8">Turned line</div>
            <div style="color: #111827; text-shadow: 3px 5px 3px rgba(0, 0, 0, 0.4)">In shade</div>
          </div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.062,
            mean: 2.2,
        },
        TURNED,
    ),
];

fn line(content: &'static str, height: f32) -> Element {
    text(content).line_height(LineHeight::Px(height))
}

fn page(padding: f32) -> Element {
    column().padding(padding).width(240.0)
}

fn gradient_headline(_: Scope) -> Element {
    page(10.0)
        .font_size(40.0)
        .font_weight(800)
        .child(
            line("Northern lights rise", 44.0).text_fill(linear_gradient(
                90.0,
                [
                    Color::hex(0x16a34a),
                    Color::hex(0x2563eb),
                    Color::hex(0xc026d3),
                ],
            )),
        )
        .child(
            line("Embers", 44.0)
                .margin_top(8.0)
                .text_fill(linear_gradient(
                    180.0,
                    [Color::hex(0xf97316), Color::hex(0x7c2d12)],
                )),
        )
}

fn two(angle: f32, from: u32, to: u32) -> Gradient {
    linear_gradient(angle, [Color::hex(from), Color::hex(to)])
}

fn gradient_word(_: Scope) -> Element {
    page(10.0)
        .font_size(30.0)
        .font_weight(700)
        .child(
            rich_text([
                span("Paint the "),
                span("midnight").fill(two(90.0, 0xf97316, 0xdb2777)),
                span(" sky"),
            ])
            .line_height(LineHeight::Px(40.0)),
        )
        .child(
            rich_text([
                span("A "),
                span("deep").fill(two(180.0, 0x22d3ee, 0x1e3a8a)),
                span(" blue sea"),
            ])
            .line_height(LineHeight::Px(40.0))
            .margin_top(10.0),
        )
        .child(
            rich_text([
                span("The "),
                span("long way").fill(two(90.0, 0x65a30d, 0x0f766e)),
                span(" home"),
            ])
            .line_height(LineHeight::Px(40.0)),
        )
}

fn emoji_underline(_: Scope) -> Element {
    let row = |run: TextRun| rich_text([run]).line_height(LineHeight::Px(36.0));
    page(10.0)
        .font_size(24.0)
        .font_weight(600)
        .text_fill(two(90.0, 0xdc2626, 0x7c3aed))
        .child(row(span("Sunny 😀 days ahead").underline()))
        .child(row(span("Cloudy and grey").strikethrough()))
        .child(row(span("Rain 🌈 then sun")))
}

fn picture_fill(_: Scope) -> Element {
    let picture = Picture::load(&reference::root().join("assets/boxes-photo.png"))
        .expect("the checked-in photo");
    let photo = Image::new(ImageId(1), picture.size, 0, picture.pixels);
    column()
        .width(240.0)
        .padding_y(8.0)
        .font_size(64.0)
        .font_weight(900)
        .text_align(TextAlign::Center)
        .text_fill(photo)
        .child(line("MARA", 72.0))
        .child(line("shows", 72.0))
}

fn inherited_fill(_: Scope) -> Element {
    page(10.0)
        .font_size(24.0)
        .font_weight(700)
        .text_fill(two(90.0, 0xea580c, 0x9333ea))
        .child(line("Inherited by each line", 34.0))
        .child(line("A narrow one", 34.0).width(120.0))
        .child(line("A color of its own", 34.0).color(Color::hex(0x0f766e)))
        .child(line("A fill of its own", 34.0).text_fill(two(90.0, 0x2563eb, 0x0891b2)))
}

fn lettering() -> Element {
    page(8.0)
        .font_size(44.0)
        .font_weight(800)
        .color(Color::hex(0xfbbf24))
}

fn stroked(strokes: [TextStroke; 3]) -> Element {
    lettering().children(
        strokes
            .into_iter()
            .map(|stroke| line("Ogs 80&Q", 50.0).text_stroke(stroke)),
    )
}

fn stroke(_: Scope) -> Element {
    stroked([
        TextStroke::new(1.0, Color::hex(0x111827)),
        TextStroke::new(4.0, Color::hex(0x1d4ed8)),
        TextStroke::new(7.0, Color::hex(0xbe123c)),
    ])
}

fn stroke_behind(_: Scope) -> Element {
    stroked([
        TextStroke::new(3.0, Color::hex(0x111827)).behind(),
        TextStroke::new(8.0, Color::hex(0x1d4ed8)).behind(),
        TextStroke::new(12.0, Color::hex(0xbe123c)).behind(),
    ])
}

fn stroke_only(_: Scope) -> Element {
    lettering()
        .color(Color::TRANSPARENT)
        .child(line("Hollow Oo", 50.0).text_stroke((1.0, Color::hex(0x111827))))
        .child(line("Hollow Oo", 50.0).text_stroke((2.0, Color::hex(0x2563eb))))
        .child(line("Hollow Oo", 50.0).text_stroke((3.0, Color::rgba8(190, 18, 60, 128))))
}

fn shadow(x: f32, y: f32, blur: f32, rgb: u32) -> Shadow {
    Shadow::new(x, y, blur, Color::hex(rgb))
}

fn shadows(_: Scope) -> Element {
    page(10.0)
        .font_size(30.0)
        .font_weight(700)
        .color(Color::hex(0x111827))
        .child(line("Hard shadow", 40.0).text_shadow(shadow(3.0, 3.0, 0.0, 0xfca5a5)))
        .child(line("Soft shadow", 40.0).text_shadow(Shadow::new(
            2.0,
            4.0,
            6.0,
            Color::rgba8(0, 0, 0, 128),
        )))
        .child(line("Stacked three", 40.0).text_shadow([
            shadow(2.0, 2.0, 0.0, 0xf97316),
            shadow(4.0, 4.0, 0.0, 0xfacc15),
            shadow(6.0, 6.0, 0.0, 0x22c55e),
        ]))
        .child(line("Both 😀🌈", 40.0).text_shadow(Shadow::new(
            4.0,
            4.0,
            2.0,
            Color::rgba8(37, 99, 235, 153),
        )))
}

fn neon(_: Scope) -> Element {
    column()
        .size(240.0)
        .height(160.0)
        .bg(Color::hex(0x0f172a))
        .padding(14.0)
        .font_size(44.0)
        .font_weight(700)
        .text_align(TextAlign::Center)
        .child(line("OPEN", 62.0).color(Color::hex(0xfdf4ff)).text_shadow([
            shadow(0.0, 0.0, 4.0, 0xf0abfc),
            shadow(0.0, 0.0, 12.0, 0xd946ef),
            shadow(0.0, 0.0, 24.0, 0xc026d3),
        ]))
        .child(
            line("LATE", 62.0)
                .color(Color::TRANSPARENT)
                .text_stroke((1.5, Color::hex(0x67e8f9)))
                .text_shadow(shadow(0.0, 0.0, 10.0, 0x06b6d4)),
        )
}

fn together(_: Scope) -> Element {
    page(8.0)
        .font_size(32.0)
        .font_weight(800)
        .color(Color::hex(0x111827))
        .child(line("Gradient text", 40.0).text_fill(two(90.0, 0x16a34a, 0x2563eb)))
        .child(
            line("Outlined Oo", 40.0)
                .color(Color::hex(0xfde047))
                .text_stroke((2.0, Color::hex(0x111827))),
        )
        .child(line("Shadowed", 40.0).text_shadow(Shadow::new(
            2.0,
            3.0,
            4.0,
            Color::rgba8(0, 0, 0, 115),
        )))
}

fn turned(_: Scope) -> Element {
    column().size(240.0).height(160.0).child(
        column()
            .absolute()
            .left(20.0)
            .top(22.0)
            .width(200.0)
            .rotate(17.0)
            .text_align(TextAlign::Center)
            .font_size(30.0)
            .font_weight(800)
            .child(line("Turned fill", 38.0).text_fill(two(90.0, 0xf97316, 0x7c3aed)))
            .child(
                line("Turned line", 38.0)
                    .color(Color::WHITE)
                    .text_stroke((2.0, Color::hex(0x1d4ed8))),
            )
            .child(
                line("In shade", 38.0)
                    .color(Color::hex(0x111827))
                    .text_shadow(Shadow::new(3.0, 5.0, 3.0, Color::rgba8(0, 0, 0, 102))),
            ),
    )
}
