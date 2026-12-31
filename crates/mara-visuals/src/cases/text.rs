use crate::{Case, Limits, case, image::Picture, reference};
use mara_testing::TestApp;
use mara_ui::prelude::*;

const RASTER: &str = "FreeType and Skia cover stroke edges differently and round glyph origins differently; glyphs, line breaks and positions match at 8x";
const SNAP: &str = "at 1.25 the 21.25 px line box becomes 21 device px in Mara and 21 or 22 in Chromium, so some baselines differ by one device pixel";
const LINE: &str = "FreeType and Skia cover stroke edges differently and lines start on whole pixels in Mara; their height, thickness and gaps match at 8x";
const SLANT: &str = "the angle of a made-up italic is up to the renderer, and Chromium slants more steeply than FreeType";
const TURNED: &str =
    "Mara antialiases turned glyphs in gray while Chromium keeps colored subpixel edges";
const EMOJI: &str =
    "color glyph curves are antialiased differently; positions and colors match at 4x";

pub const CASES: &[Case] = &[
    case("text-display-case", display_case, DISPLAY_CASE).text(),
    case("text-display-case-125", display_case, DISPLAY_CASE).scale(1.25).text(),
    case("text-paragraph-spacing", paragraph_spacing, PARAGRAPH_SPACING).size(240, 184).text().loosen(SPACING_LIMITS, SPACING_DIFFERENCE),
    case("text-paragraph-spacing-125", paragraph_spacing, PARAGRAPH_SPACING).scale(1.25).size(240, 184).text().loosen(SPACING_LIMITS, SPACING_DIFFERENCE),
    case("text-decoration-patterns", decoration_patterns, DECORATION_PATTERNS)
        .text().loosen(DECORATION_LIMITS, DECORATION_DIFFERENCE),
    case("text-decoration-patterns-125", decoration_patterns, DECORATION_PATTERNS)
        .scale(1.25)
        .text().loosen(DECORATION_LIMITS, DECORATION_DIFFERENCE),
    case("text-baseline-positions", baseline_positions, BASELINE_POSITIONS).text().loosen(BASELINE_LIMITS, BASELINE_DIFFERENCE),
    case("text-baseline-positions-125", baseline_positions, BASELINE_POSITIONS)
        .scale(1.25).text().loosen(BASELINE_LIMITS, BASELINE_DIFFERENCE),
    case(
        "text-sizes",
        sizes,
        r#"
        <div style="padding: 12px; display: flex; flex-direction: column; gap: 5px">
          <div style="font-size: 11px; line-height: 16px">Sphinx of quartz</div>
          <div style="font-size: 16px; line-height: 22px">Sphinx of quartz</div>
          <div style="font-size: 24px; line-height: 32px">Sphinx of quartz</div>
        </div>
    "#,
    )
    .text(),
    case(
        "text-weights",
        weights,
        r#"
        <div style="padding: 12px; font-size: 19px; line-height: 26px">
          <div style="font-weight: 300">Light 300</div>
          <div style="font-weight: 500">Medium 500</div>
          <div style="font-weight: 800">Extra Bold 800</div>
        </div>
    "#,
    )
    .text(),
    case(
        "text-wrap",
        paragraph,
        r#"
        <div style="margin: 12px; width: 176px; font-size: 16px; line-height: 22px">
          The tide was still rising when the boats reached the far side of the bay.
        </div>
    "#,
    )
    .text(),
    case(
        "text-size-range",
        size_range,
        r#"
        <div style="padding: 8px; line-height: 1.2; white-space: nowrap">
          <div style="font-size: 5px; line-height: 7px">Five pixels: Hamburgefonstiv 0123456789</div>
          <div style="font-size: 7px; line-height: 9px">Seven pixels: Hamburgefonstiv 0123456789</div>
          <div style="font-size: 44px; line-height: 50px">Agfj 44</div>
          <div style="font-size: 96px; line-height: 100px">Rg8&amp;</div>
        </div>
    "#,
    )
    .size(240, 184)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0452,
            mean: 1.91,
        },
        RASTER,
    ),
    case(
        "text-italic",
        italic,
        r#"
        <div style="padding: 10px; font-style: italic; line-height: 34px">
          <div style="font-size: 26px">Slanted Agfj 0123</div>
          <div style="font-size: 26px; font-weight: 700">Bold slanted VWA</div>
          <div style="font-size: 14px">small slanted letters, lllll</div>
          <div style="font-size: 26px; font-family: 'JetBrains Mono'">mono italic {}</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0766,
            mean: 4.8,
        },
        SLANT,
    ),
    case(
        "text-mixed-styles",
        mixed,
        r#"
        <div style="margin: 10px; width: 216px; font-size: 14px; line-height: 30px">
          Small and <span style="font-size: 26px">big</span>, <b>bold</b>, <i>slanted</i>,
          <span style="font-family: 'JetBrains Mono'">mono</span>,
          <span style="font-weight: 300; font-size: 18px">light 18</span> share one wrapped paragraph.
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0096,
            mean: 0.94,
        },
        RASTER,
    ),
    case(
        "text-word-colors",
        word_colors,
        r#"
        <div style="margin: 12px; width: 200px; font-size: 20px; line-height: 28px; font-weight: 600">
          <span style="color: #c0262d">Red</span> <span style="color: #15803d">green</span>
          <span style="color: #1d4ed8">blue</span> <span style="color: #00000066">faded</span>
          and <span style="color: #b45309">am</span><span style="color: #7e22ce">ber</span> in one word.
        </div>
    "#,
    )
    .text(),
    case(
        "text-tint",
        tint,
        r#"
        <div style="margin: 12px; width: 200px; font-size: 17px; line-height: 27px">
          Run <span style="font-family: 'JetBrains Mono'; background: #e2e8f0; border-radius: 3px">cargo test</span> and tell
          <span style="background: #bfdbfe; color: #1e3a8a; border-radius: 3px">@sam who keeps a very long note</span>
          about <span style="background: #f9731655; border-radius: 3px">see-through orange</span>.
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0082,
            mean: 0.89,
        },
        RASTER,
    ),
    case(
        "text-search-hits",
        search_hits,
        r#"
        <div style="margin: 12px; width: 200px; font-size: 17px; line-height: 25px">
          The <span style="background: #fde047; border-radius: 3px">map</span> of the <span style="background: #fde047; border-radius: 3px">map</span>le
          forest is a <span style="background: #fde047; border-radius: 3px">map</span> too.
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0083,
            mean: 0.55,
        },
        RASTER,
    ),
    case(
        "text-decorations",
        decorations,
        r#"
        <div style="margin: 10px; line-height: 34px; font-size: 22px">
          <div><u>Underlined gypsy</u></div>
          <div><s>Struck through</s> <u><s>both</s></u></div>
          <div style="font-size: 12px"><u>small underline</u> <s>small strike</s></div>
          <div style="font-size: 34px; line-height: 44px; color: #1d4ed8"><u>Big</u> <s>Big</s></div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0051,
            mean: 0.78,
        },
        LINE,
    ),
    case(
        "text-glow",
        glow,
        r#"
        <div style="width: 240px; height: 160px; background: #101826; padding: 18px; font-size: 34px;
                    line-height: 46px; font-weight: 700">
          <div style="color: #e0f2fe; filter: drop-shadow(0 0 6px #38bdf8)">Glowing</div>
          <div style="color: #fff1f2; filter: drop-shadow(0 0 3px #f43f5e) drop-shadow(0 0 10px #f43f5e)">Twice as hot</div>
        </div>
    "#,
    )
    .text(),
    case(
        "text-letter-spacing",
        spacing,
        r#"
        <div style="margin: 10px; font-size: 18px; line-height: 30px">
          <div style="letter-spacing: -1px">Tight letters AVAW</div>
          <div>Normal letters AVAW</div>
          <div style="letter-spacing: 2.5px">Wide letters AVAW</div>
          <div style="letter-spacing: 9px; font-size: 14px">SPACED OUT</div>
          <div style="width: 150px; letter-spacing: 4px; text-align: right; background: #e2e8f0">right end</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0057,
            mean: 0.89,
        },
        RASTER,
    ),
    case(
        "text-line-height",
        line_height,
        r#"
        <div style="display: flex; gap: 8px; padding: 8px; align-items: flex-start; font-size: 14px">
          <div style="width: 70px; line-height: 1; background: #e2e8f0">tight lines of text set solid here</div>
          <div style="width: 70px; line-height: 1.75; background: #e2e8f0">airy lines of text set wide here</div>
          <div style="width: 70px; line-height: 11px; background: #e2e8f0">lines that overlap a bit on purpose</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0019,
            mean: 0.83,
        },
        RASTER,
    ),
    case(
        "text-align",
        align,
        r#"
        <div style="margin: 9px; width: 174px; font-size: 13px; line-height: 17px">
          <div style="text-align: left; background: #dbeafe">Left aligned lines of uneven length here.</div>
          <div style="text-align: center; background: #fef3c7; margin-top: 5px">Centered lines of uneven length here.</div>
          <div style="text-align: right; background: #dcfce7; margin-top: 5px">Right aligned lines of uneven length here.</div>
        </div>
    "#,
    )
    .size(192, 144)
    .scale(1.25)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0823,
            mean: 5.36,
        },
        SNAP,
    ),
    case(
        "text-justify",
        justify,
        r#"
        <div style="margin: 12px; width: 190px; font-size: 14px; line-height: 20px; text-align: justify;
                    background: #e2e8f0">
          Justified text stretches the spaces of every line so that both edges are straight, except the
          very last line of a paragraph.
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.004,
            mean: 1.05,
        },
        RASTER,
    ),
    case(
        "text-balance-pretty",
        balance,
        r#"
        <div style="margin: 10px; width: 200px; font-size: 17px; line-height: 22px">
          <div style="text-wrap: balance; background: #e2e8f0">A heading that should have two even lines</div>
          <div style="text-wrap: pretty; background: #fef3c7; margin-top: 8px">Pretty wrapping never leaves one little word alone at the end of it.</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0068,
            mean: 1.13,
        },
        RASTER,
    ),
    case(
        "text-long-word",
        long_word,
        r#"
        <div style="margin: 12px; width: 120px; font-size: 16px; line-height: 21px; background: #e2e8f0;
                    overflow-wrap: break-word">
          A Donaudampfschifffahrtsgesellschaftskapitaen and WWWWWWWWWWWWWWWWWW fit.
        </div>
    "#,
    )
    .text(),
    case(
        "text-keep-spaces",
        keep_spaces,
        r#"<div style="margin: 10px; font-size: 14px; line-height: 20px; white-space: pre-wrap; background: #e2e8f0; width: 200px">one  two   three    end
    four spaces of indent

an empty line above,   then a line long enough that it has to wrap   somewhere.</div>"#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0014,
            mean: 0.95,
        },
        RASTER,
    ),
    case(
        "text-ellipsis-line",
        one_line,
        r#"
        <div style="margin: 10px; width: 150px; font-size: 16px; line-height: 24px">
          <div style="white-space: nowrap; overflow: hidden; text-overflow: ellipsis; background: #e2e8f0">A very long file name that cannot fit.txt</div>
          <div style="white-space: nowrap; overflow: hidden; text-overflow: ellipsis; background: #fef3c7; margin-top: 6px; width: 97px">Wavy AVATAR WAVES</div>
          <div style="white-space: nowrap; overflow: hidden; text-overflow: ellipsis; background: #dcfce7; margin-top: 6px">Short one</div>
          <div style="white-space: nowrap; overflow: hidden; text-overflow: ellipsis; background: #dbeafe; margin-top: 6px; font-size: 22px; line-height: 30px">Big cut off text here</div>
        </div>
    "#,
    )
    .text(),
    case(
        "text-ellipsis-lines",
        some_lines,
        r#"
        <div style="margin: 10px; width: 170px; font-size: 15px; line-height: 21px">
          <div style="display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; background: #e2e8f0">Two lines of this paragraph are shown and everything after them is cut away with dots.</div>
          <div style="display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; overflow: hidden; background: #fef3c7; margin-top: 8px">Three lines here, and then the rest of this much longer paragraph disappears behind an ellipsis at the end of the third line.</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0018,
            mean: 0.84,
        },
        RASTER,
    ),
    case(
        "text-turned",
        turned,
        r#"
        <div style="position: relative; width: 240px; height: 160px">
          <div style="position: absolute; left: -26px; top: 66px; width: 100px; font-size: 16px; line-height: 20px; text-align: center; transform: rotate(-90deg); background: #e2e8f0">Upwards</div>
          <div style="position: absolute; left: 66px; top: 34px; width: 150px; font-size: 22px; line-height: 30px; text-align: center; transform: rotate(17deg)">Turned a little</div>
          <div style="position: absolute; left: 66px; top: 104px; width: 150px; font-size: 22px; line-height: 30px; text-align: center; transform: rotate(180deg)">Upside down</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0611,
            mean: 2.21,
        },
        TURNED,
    ),
    case(
        "text-bidi",
        bidi,
        r#"
        <div style="margin: 10px; width: 210px; font-family: Inter, 'Noto Sans Hebrew', 'Noto Sans Arabic'; font-size: 18px; line-height: 28px">
          <div style="background: #e2e8f0">Hello שלום עולם and 123 back.</div>
          <div dir="rtl" style="background: #fef3c7; margin-top: 6px">שלום world (42) עולם!</div>
          <div dir="rtl" style="background: #dcfce7; margin-top: 6px">مرحبا Mara 2.5 بالعالم.</div>
          <div style="background: #dbeafe; margin-top: 6px">The word مرحبا بكم means welcome.</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0144,
            mean: 1.1,
        },
        RASTER,
    ),
    case(
        "text-arabic",
        arabic,
        r#"
        <div dir="rtl" style="margin: 10px; width: 210px; font-family: 'Noto Sans Arabic'; font-size: 30px; line-height: 48px">
          <div>السلام عليكم</div>
          <div>اَلْعَرَبِيَّةُ لَا</div>
          <div style="font-size: 18px; line-height: 30px">هذا نص طويل يلتف على سطرين من أجل الاختبار.</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0295,
            mean: 1.61,
        },
        RASTER,
    ),
    case(
        "text-emoji",
        emoji,
        r#"
        <div style="margin: 10px; font-family: Inter, 'Noto Color Emoji'; font-size: 14px; line-height: 22px">
          <div>Small 😀 in a line 🌈 of text ❤️.</div>
          <div style="font-size: 28px; line-height: 40px">Big 👍🏽 and 🇩🇪 too</div>
          <div style="font-size: 48px; line-height: 64px">😀🌈👨‍👩‍👧👍</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0276,
            mean: 1.76,
        },
        EMOJI,
    ),
    case(
        "text-inline-elements",
        inline_elements,
        r#"
        <div style="margin: 10px; width: 216px; font-size: 16px; line-height: 30px">
          A dot <span style="display: inline-block; width: 12px; height: 12px; vertical-align: 0; border-radius: 6px; background: #16a34a"></span>
          sits on the line, a tag
          <span style="display: inline-block; padding: 0 8px; border-radius: 9px; background: #1d4ed8; color: white; font-size: 12px; line-height: 18px">new</span>
          holds text, and a tall box
          <span style="display: inline-block; width: 26px; height: 44px; vertical-align: -16px; background: #b91c1c"></span>
          makes its line taller. A picture
          <img src="assets/boxes-photo.png" style="width: 24px; height: 18px; vertical-align: -3px">
          fits too.
        </div>
    "#,
    )
    .size(240, 180)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0203,
            mean: 1.17,
        },
        RASTER,
    ),
    case(
        "text-links",
        links,
        r#"
        <div style="margin: 10px; width: 190px; font-size: 16px; line-height: 26px">
          Read the <a style="color: #1d4ed8; text-decoration: underline">release notes of this very long version</a>
          or the <a style="color: #7e22ce; text-decoration: underline">changelog</a>.
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0011,
            mean: 0.4,
        },
        LINE,
    ),
    case("text-selection", selection, "")
        .prepare(select_all)
        .own("a selection cannot be made in the reference page without scripts"),
    case(
        "text-lists",
        lists,
        r#"
        <style>.r { display: flex; gap: 6px } .m { width: 20px; text-align: right; font-variant-numeric: tabular-nums }
          .d { width: 20px; display: flex; justify-content: flex-end; align-items: center; height: 20px }
          .d i { width: 6px; height: 6px; border-radius: 3px; background: black }</style>
        <div style="margin: 10px; font-size: 14px; line-height: 20px">
          <div class="r"><div class="d"><i></i></div><div>A bullet</div></div>
          <div class="r"><div class="d"><i></i></div><div style="width: 170px">A bullet whose text wraps and keeps its indent</div></div>
          <div class="r"><div class="m">8.</div><div>Numbers</div></div>
          <div class="r"><div class="m">9.</div><div>stay</div></div>
          <div class="r"><div class="m">10.</div><div>right aligned</div></div>
          <div class="r"><div class="m">11.</div><div>in their column</div></div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0038,
            mean: 0.9,
        },
        RASTER,
    ),
    case("text-error-marks", error_marks, "")
        .size(240, 100)
        .prepare(wait)
        .own("the headless browser draws no spelling marks"),
    case(
        "text-quotes-counters",
        quotes,
        r#"
        <div style="margin: 10px; font-size: 16px; line-height: 24px">
          <div>“Outer ‘inner “third” inner’ outer”</div>
          <div>„Deutsch ‚innen‘ außen“</div>
          <div>« French ‘inside’ done »</div>
          <div style="font-variant-numeric: tabular-nums">1. One</div>
          <div style="font-variant-numeric: tabular-nums; padding-left: 16px">1.1 Below one</div>
          <div style="font-variant-numeric: tabular-nums; padding-left: 16px">1.2 Also below</div>
        </div>
    "#,
    )
    .size(240, 170)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0036,
            mean: 0.97,
        },
        RASTER,
    ),
];

/// Cases that show where Mara differs from the browser.
pub const FLAWS: &[Case] = &[case(
    "text-inline-baseline",
    inline_baseline,
    r#"
    <div style="margin: 12px; font-size: 16px; line-height: 40px">
      Box <span style="display: inline-block; width: 24px; height: 30px; background: #b91c1c"></span>
      stands on the baseline, gypsy
      <span style="display: inline-block; width: 24px; height: 8px; background: #1d4ed8"></span>
    </div>
"#,
)
.text()];

fn inline_baseline(_: Scope) -> Element {
    column().padding(12.0).child(
        rich_text([
            span("Box "),
            inline(column().width(24.0).height(30.0).bg(Color::hex(0xb91c1c))),
            span(" stands on the baseline, gypsy "),
            inline(column().width(24.0).height(8.0).bg(Color::hex(0x1d4ed8))),
        ])
        .width(216.0)
        .font_size(16.0)
        .line_height(LineHeight::Px(40.0)),
    )
}

fn sizes(_: Scope) -> Element {
    column()
        .padding(12.0)
        .gap(5.0)
        .children(
            [(11.0, 16.0), (16.0, 22.0), (24.0, 32.0)].map(|(size, height)| {
                text("Sphinx of quartz")
                    .font_size(size)
                    .line_height(LineHeight::Px(height))
            }),
        )
}

fn weights(_: Scope) -> Element {
    column()
        .padding(12.0)
        .font_size(19.0)
        .line_height(LineHeight::Px(26.0))
        .children(
            [
                (300, "Light 300"),
                (500, "Medium 500"),
                (800, "Extra Bold 800"),
            ]
            .map(|(weight, label)| text(label).font_weight(weight)),
        )
}

fn paragraph(_: Scope) -> Element {
    column().padding(12.0).child(
        text("The tide was still rising when the boats reached the far side of the bay.")
            .width(176.0)
            .font_size(16.0)
            .line_height(LineHeight::Px(22.0)),
    )
}

fn line(content: &'static str, size: f32, height: f32) -> Element {
    text(content)
        .text_wrap(false)
        .font_size(size)
        .line_height(LineHeight::Px(height))
}

fn size_range(_: Scope) -> Element {
    column()
        .padding(8.0)
        .align(Align::Start)
        .child(line("Five pixels: Hamburgefonstiv 0123456789", 5.0, 7.0))
        .child(line("Seven pixels: Hamburgefonstiv 0123456789", 7.0, 9.0))
        .child(line("Agfj 44", 44.0, 50.0))
        .child(line("Rg8&", 96.0, 100.0))
}

fn italic(_: Scope) -> Element {
    column()
        .padding(10.0)
        .italic(true)
        .line_height(LineHeight::Px(34.0))
        .child(text("Slanted Agfj 0123").font_size(26.0))
        .child(text("Bold slanted VWA").font_size(26.0).bold())
        .child(text("small slanted letters, lllll").font_size(14.0))
        .child(
            text("mono italic {}")
                .font_size(26.0)
                .font_family("JetBrains Mono"),
        )
}

fn mixed(_: Scope) -> Element {
    column().padding(10.0).child(
        rich_text([
            span("Small and "),
            span("big").size(26.0),
            span(", "),
            span("bold").bold(),
            span(", "),
            span("slanted").italic(),
            span(", "),
            span("mono").family("JetBrains Mono"),
            span(", "),
            span("light 18").weight(300).size(18.0),
            span(" share one wrapped paragraph."),
        ])
        .width(216.0)
        .font_size(14.0)
        .line_height(LineHeight::Px(30.0)),
    )
}

fn word_colors(_: Scope) -> Element {
    column().padding(12.0).child(
        rich_text([
            span("Red").color(Color::hex(0xc0262d)),
            span(" "),
            span("green").color(Color::hex(0x15803d)),
            span(" "),
            span("blue").color(Color::hex(0x1d4ed8)),
            span(" "),
            span("faded").color(Color::rgba8(0, 0, 0, 0x66)),
            span(" and "),
            span("am").color(Color::hex(0xb45309)),
            span("ber").color(Color::hex(0x7e22ce)),
            span(" in one word."),
        ])
        .width(200.0)
        .font_size(20.0)
        .font_weight(600)
        .line_height(LineHeight::Px(28.0)),
    )
}

fn tint(_: Scope) -> Element {
    column().padding(12.0).child(
        rich_text([
            span("Run "),
            span("cargo test")
                .family("JetBrains Mono")
                .background(Color::hex(0xe2e8f0)),
            span(" and tell "),
            span("@sam who keeps a very long note")
                .background(Color::hex(0xbfdbfe))
                .color(Color::hex(0x1e3a8a)),
            span(" about "),
            span("see-through orange").background(Color::rgba8(0xf9, 0x73, 0x16, 0x55)),
            span("."),
        ])
        .width(200.0)
        .font_size(17.0)
        .line_height(LineHeight::Px(27.0)),
    )
}

fn search_hits(cx: Scope) -> Element {
    let query = cx.signal(String::from("map"));
    let source = "The map of the maple forest is a map too.";
    column().padding(12.0).child(
        rich_text_rx(move || {
            let query = query.get();
            let mut runs = Vec::new();
            let mut rest = source;
            while let Some(at) = rest.find(query.as_str()).filter(|_| !query.is_empty()) {
                runs.push(span(rest[..at].to_owned()));
                runs.push(span(query.clone()).background(Color::hex(0xfde047)));
                rest = &rest[at + query.len()..];
            }
            runs.push(span(rest.to_owned()));
            runs
        })
        .width(200.0)
        .font_size(17.0)
        .line_height(LineHeight::Px(25.0)),
    )
}

fn decorations(_: Scope) -> Element {
    column()
        .padding(10.0)
        .font_size(22.0)
        .line_height(LineHeight::Px(34.0))
        .child(rich_text([span("Underlined gypsy").underline()]))
        .child(rich_text([
            span("Struck through").strikethrough(),
            span(" "),
            span("both").underline().strikethrough(),
        ]))
        .child(
            rich_text([
                span("small underline").underline(),
                span(" "),
                span("small strike").strikethrough(),
            ])
            .font_size(12.0),
        )
        .child(
            rich_text([
                span("Big").underline(),
                span(" "),
                span("Big").strikethrough(),
            ])
            .font_size(34.0)
            .line_height(LineHeight::Px(44.0))
            .color(Color::hex(0x1d4ed8)),
        )
}

fn drop_glow(blur: f32, color: u32) -> Filter {
    Filter::DropShadow {
        offset: Point::new(0.0, 0.0),
        blur,
        color: Color::hex(color),
    }
}

fn glow(_: Scope) -> Element {
    column()
        .width(240.0)
        .height(160.0)
        .bg(Color::hex(0x101826))
        .padding(18.0)
        .align(Align::Start)
        .font_size(34.0)
        .font_weight(700)
        .line_height(LineHeight::Px(46.0))
        .child(
            text("Glowing")
                .align_self(Align::Stretch)
                .color(Color::hex(0xe0f2fe))
                .filter(drop_glow(6.0, 0x38bdf8)),
        )
        .child(
            text("Twice as hot")
                .align_self(Align::Stretch)
                .color(Color::hex(0xfff1f2))
                .filter([drop_glow(3.0, 0xf43f5e), drop_glow(10.0, 0xf43f5e)]),
        )
}

fn spacing(_: Scope) -> Element {
    column()
        .padding(10.0)
        .align(Align::Start)
        .font_size(18.0)
        .line_height(LineHeight::Px(30.0))
        .child(text("Tight letters AVAW").letter_spacing(-1.0))
        .child(text("Normal letters AVAW"))
        .child(text("Wide letters AVAW").letter_spacing(2.5))
        .child(text("SPACED OUT").letter_spacing(9.0).font_size(14.0))
        .child(
            text("right end")
                .width(150.0)
                .letter_spacing(4.0)
                .text_align(TextAlign::Right)
                .bg(Color::hex(0xe2e8f0)),
        )
}

fn line_height(_: Scope) -> Element {
    let tinted = |content: &'static str, height: LineHeight| {
        text(content)
            .width(70.0)
            .line_height(height)
            .bg(Color::hex(0xe2e8f0))
    };
    row()
        .padding(8.0)
        .gap(8.0)
        .align(Align::Start)
        .child(tinted(
            "tight lines of text set solid here",
            LineHeight::Factor(1.0),
        ))
        .child(tinted(
            "airy lines of text set wide here",
            LineHeight::Factor(1.75),
        ))
        .child(tinted(
            "lines that overlap a bit on purpose",
            LineHeight::Px(11.0),
        ))
}

fn align(_: Scope) -> Element {
    let block = |content: &'static str, align: TextAlign, color: u32| {
        text(content)
            .width(174.0)
            .text_align(align)
            .bg(Color::hex(color))
    };
    column()
        .padding(9.0)
        .gap(5.0)
        .font_size(13.0)
        .line_height(LineHeight::Px(17.0))
        .child(block(
            "Left aligned lines of uneven length here.",
            TextAlign::Left,
            0xdbeafe,
        ))
        .child(block(
            "Centered lines of uneven length here.",
            TextAlign::Center,
            0xfef3c7,
        ))
        .child(block(
            "Right aligned lines of uneven length here.",
            TextAlign::Right,
            0xdcfce7,
        ))
}

fn justify(_: Scope) -> Element {
    column().padding(12.0).child(
        text(
            "Justified text stretches the spaces of every line so that both edges are straight, \
             except the very last line of a paragraph.",
        )
        .width(190.0)
        .line_height(LineHeight::Px(20.0))
        .text_align(TextAlign::Justify)
        .bg(Color::hex(0xe2e8f0)),
    )
}

fn balance(_: Scope) -> Element {
    column()
        .padding(10.0)
        .gap(8.0)
        .font_size(17.0)
        .line_height(LineHeight::Px(22.0))
        .child(
            text("A heading that should have two even lines")
                .width(200.0)
                .wrap_balance()
                .bg(Color::hex(0xe2e8f0)),
        )
        .child(
            text("Pretty wrapping never leaves one little word alone at the end of it.")
                .width(200.0)
                .wrap_pretty()
                .bg(Color::hex(0xfef3c7)),
        )
}

fn long_word(_: Scope) -> Element {
    column().padding(12.0).child(
        text("A Donaudampfschifffahrtsgesellschaftskapitaen and WWWWWWWWWWWWWWWWWW fit.")
            .width(120.0)
            .font_size(16.0)
            .line_height(LineHeight::Px(21.0))
            .bg(Color::hex(0xe2e8f0)),
    )
}

fn keep_spaces(_: Scope) -> Element {
    column().padding(10.0).child(
        text(
            "one  two   three    end\n    four spaces of indent\n\nan empty line above,   then a \
             line long enough that it has to wrap   somewhere.",
        )
        .width(200.0)
        .line_height(LineHeight::Px(20.0))
        .bg(Color::hex(0xe2e8f0)),
    )
}

fn cut(content: &'static str, width: f32, color: u32) -> Element {
    text(content)
        .width(width)
        .text_wrap(false)
        .ellipsis(true)
        .bg(Color::hex(color))
}

fn one_line(_: Scope) -> Element {
    column()
        .padding(10.0)
        .gap(6.0)
        .align(Align::Start)
        .font_size(16.0)
        .line_height(LineHeight::Px(24.0))
        .child(cut(
            "A very long file name that cannot fit.txt",
            150.0,
            0xe2e8f0,
        ))
        .child(cut("Wavy AVATAR WAVES", 97.0, 0xfef3c7))
        .child(cut("Short one", 150.0, 0xdcfce7))
        .child(
            cut("Big cut off text here", 150.0, 0xdbeafe)
                .font_size(22.0)
                .line_height(LineHeight::Px(30.0)),
        )
}

fn some_lines(_: Scope) -> Element {
    let block = |content: &'static str, lines: u32, color: u32| {
        text(content)
            .width(170.0)
            .max_lines(lines)
            .ellipsis(true)
            .bg(Color::hex(color))
    };
    column()
        .padding(10.0)
        .gap(8.0)
        .font_size(15.0)
        .line_height(LineHeight::Px(21.0))
        .child(block(
            "Two lines of this paragraph are shown and everything after them is cut away with dots.",
            2,
            0xe2e8f0,
        ))
        .child(block(
            "Three lines here, and then the rest of this much longer paragraph disappears behind \
             an ellipsis at the end of the third line.",
            3,
            0xfef3c7,
        ))
}

fn turned(_: Scope) -> Element {
    let at = |content: &'static str, left: f32, top: f32, width: f32| {
        text(content)
            .absolute()
            .left(left)
            .top(top)
            .width(width)
            .text_align(TextAlign::Center)
    };
    stack()
        .width(240.0)
        .height(160.0)
        .child(
            at("Upwards", -26.0, 66.0, 100.0)
                .font_size(16.0)
                .line_height(LineHeight::Px(20.0))
                .bg(Color::hex(0xe2e8f0))
                .rotate(-90.0),
        )
        .child(
            at("Turned a little", 66.0, 34.0, 150.0)
                .font_size(22.0)
                .line_height(LineHeight::Px(30.0))
                .rotate(17.0),
        )
        .child(
            at("Upside down", 66.0, 104.0, 150.0)
                .font_size(22.0)
                .line_height(LineHeight::Px(30.0))
                .rotate(180.0),
        )
}

fn bidi(_: Scope) -> Element {
    let line = |content: &'static str, color: u32| text(content).width(210.0).bg(Color::hex(color));
    column()
        .padding(10.0)
        .gap(6.0)
        .font_family("Inter Variable, Noto Sans Hebrew, Noto Sans Arabic")
        .font_size(18.0)
        .line_height(LineHeight::Px(28.0))
        .child(line("Hello שלום עולם and 123 back.", 0xe2e8f0))
        .child(line("שלום world (42) עולם!", 0xfef3c7))
        .child(line("مرحبا Mara 2.5 بالعالم.", 0xdcfce7))
        .child(line("The word مرحبا بكم means welcome.", 0xdbeafe))
}

fn arabic(_: Scope) -> Element {
    let line = |content: &'static str| text(content).width(210.0);
    column()
        .padding(10.0)
        .font_family("Noto Sans Arabic")
        .font_size(30.0)
        .line_height(LineHeight::Px(48.0))
        .child(line("السلام عليكم"))
        .child(line("اَلْعَرَبِيَّةُ لَا"))
        .child(
            line("هذا نص طويل يلتف على سطرين من أجل الاختبار.")
                .font_size(18.0)
                .line_height(LineHeight::Px(30.0)),
        )
}

fn emoji(_: Scope) -> Element {
    column()
        .padding(10.0)
        .line_height(LineHeight::Px(22.0))
        .child(text("Small 😀 in a line 🌈 of text ❤️."))
        .child(
            text("Big 👍🏽 and 🇩🇪 too")
                .font_size(28.0)
                .line_height(LineHeight::Px(40.0)),
        )
        .child(
            text("😀🌈👨‍👩‍👧👍")
                .font_size(48.0)
                .line_height(LineHeight::Px(64.0)),
        )
}

fn inline_elements(_: Scope) -> Element {
    column().padding(10.0).child(
        rich_text([
            span("A dot "),
            inline(column().size(12.0).radius(6.0).bg(Color::hex(0x16a34a))),
            span(" sits on the line, a tag "),
            inline(
                text("new")
                    .padding((0.0, 8.0))
                    .radius(9.0)
                    .bg(Color::hex(0x1d4ed8))
                    .color(Color::WHITE)
                    .font_size(12.0)
                    .line_height(LineHeight::Px(18.0)),
            ),
            span(" holds text, and a tall box "),
            inline(column().width(26.0).height(44.0).bg(Color::hex(0xb91c1c))),
            span(" makes its line taller. A picture "),
            inline(image(photo()).width(24.0).height(18.0)),
            span(" fits too."),
        ])
        .width(216.0)
        .font_size(16.0)
        .line_height(LineHeight::Px(30.0)),
    )
}

fn photo() -> Image {
    let picture = Picture::load(&reference::root().join("assets/boxes-photo.png"))
        .unwrap_or_else(|error| panic!("photo: {error}"));
    Image::new(ImageId(5), picture.size, 0, picture.pixels)
}

fn links(cx: Scope) -> Element {
    let clicked = cx.signal(0u64);
    column().padding(10.0).child(
        rich_text([
            span("Read the "),
            span("release notes of this very long version")
                .link(1)
                .underline()
                .color(Color::hex(0x1d4ed8)),
            span(" or the "),
            span("changelog")
                .link(2)
                .underline()
                .color(Color::hex(0x7e22ce)),
            span("."),
        ])
        .width(190.0)
        .font_size(16.0)
        .line_height(LineHeight::Px(26.0))
        .test_id("links")
        .aria_value_rx(move || SharedStr::from(clicked.get().to_string()))
        .on_link(move |id| clicked.set(id)),
    )
}

fn selection(_: Scope) -> Element {
    column()
        .padding(10.0)
        .gap(6.0)
        .font_size(17.0)
        .line_height(LineHeight::Px(24.0))
        .selectable()
        .child(
            text("White on dark blue, chosen by the app.")
                .width(210.0)
                .selection_color(Color::hex(0x1e3a8a))
                .selection_text(Color::WHITE),
        )
        .child(
            text("A yellow wash keeps the text color.")
                .width(210.0)
                .selection_color(Color::hex(0xfde047)),
        )
        .child(rich_text([
            span("Mixed "),
            span("big").size(28.0),
            span(" sizes").color(Color::hex(0xb91c1c)),
        ]))
}

fn select_all(app: &mut TestApp) {
    app.click_at(20.0, 20.0);
    app.key("Ctrl+A");
    app.settle();
}

fn lists(_: Scope) -> Element {
    let bullet = || {
        row()
            .width(20.0)
            .height(20.0)
            .shrink(0.0)
            .align(Align::Center)
            .justify(Justify::End)
            .child(row().size(6.0).radius(3.0).bg(Color::BLACK))
    };
    let item = |marker: Element, content: &'static str| {
        row()
            .gap(6.0)
            .align(Align::Start)
            .child(marker)
            .child(text(content))
    };
    let number = |n: &'static str| {
        text(n)
            .width(20.0)
            .shrink(0.0)
            .text_align(TextAlign::Right)
            .tabular_nums(true)
    };
    column()
        .padding(10.0)
        .align(Align::Start)
        .line_height(LineHeight::Px(20.0))
        .child(item(bullet(), "A bullet"))
        .child(
            row()
                .gap(6.0)
                .align(Align::Start)
                .child(bullet())
                .child(text("A bullet whose text wraps and keeps its indent").width(170.0)),
        )
        .child(item(number("8."), "Numbers"))
        .child(item(number("9."), "stay"))
        .child(item(number("10."), "right aligned"))
        .child(item(number("11."), "in their column"))
}

fn error_marks(cx: Scope) -> Element {
    let draft = cx.signal(String::from("Teh cat sat on teh mat, and teh end."));
    column()
        .padding(10.0)
        .child(
            mara_widgets::text_area(draft)
                .width(220.0)
                .spell_check(|paragraph: &str| {
                    let lower = paragraph.to_ascii_lowercase();
                    lower
                        .match_indices("teh")
                        .map(|(at, word)| at..at + word.len())
                        .collect::<Vec<_>>()
                }),
        )
}

/// The speller checks after a pause in typing, on its own thread: wait for both.
fn wait(app: &mut TestApp) {
    for _ in 0..20 {
        app.advance(100);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn quotes(_: Scope) -> Element {
    column()
        .padding(10.0)
        .align(Align::Start)
        .font_size(16.0)
        .line_height(LineHeight::Px(24.0))
        .child(text("“Outer ‘inner “third” inner’ outer”"))
        .child(text("„Deutsch ‚innen‘ außen“"))
        .child(text("« French ‘inside’ done »"))
        .child(text("1. One").tabular_nums(true))
        .child(text("1.1 Below one").tabular_nums(true).padding_left(16.0))
        .child(text("1.2 Also below").tabular_nums(true).padding_left(16.0))
}

const DECORATION_PATTERNS: &str = r#"
<div style="padding: 10px; font-size: 19px; line-height: 28px">
  <div style="text-decoration: underline double #8a1b47 2px">Jump gaps</div>
  <div style="text-decoration: underline dotted #285e91 2px">Jump gaps</div>
  <div>Before <span style="text-decoration: overline dashed #285e91 2px">and after</span></div>
  <div style="text-decoration: line-through wavy #8a1b47 2px">Jump gaps</div>
  <div style="text-decoration: underline wavy #285e91 1px">Jump gaps</div>
</div>
"#;

fn decoration_patterns(_: Scope) -> Element {
    let line = |pattern, color| {
        TextDecoration::new(pattern)
            .color(Color::hex(color))
            .thickness(2.0)
    };
    column()
        .padding(10.0)
        .font_size(19.0)
        .line_height(LineHeight::Px(28.0))
        .child(text("Jump gaps").underline_with(line(DecorationStyle::Double, 0x8a1b47)))
        .child(text("Jump gaps").underline_with(line(DecorationStyle::Dotted, 0x285e91)))
        .child(rich_text([
            span("Before "),
            span("and after").overline_with(line(DecorationStyle::Dashed, 0x285e91)),
        ]))
        .child(text("Jump gaps").strikethrough_with(line(DecorationStyle::Wavy, 0x8a1b47)))
        .child(
            text("Jump gaps").underline_with(line(DecorationStyle::Wavy, 0x285e91).thickness(1.0)),
        )
}

const DECORATION_LIMITS: Limits = Limits {
    off_pixels: 0.0193,
    mean: 1.67,
};
const DECORATION_DIFFERENCE: &str = "Patterns start on a whole pixel in Mara and up to half a pixel beside it in Chromium, and wave edges are covered differently; rhythm, gaps and height match at 6x";

const BASELINE_POSITIONS: &str = r#"
<div style="padding: 10px; font-size: 24px; line-height: 28px">
  <div>H<sub>2</sub>O and x<sup>2</sup></div>
  <div>Left <span style="vertical-align: 7px">raised</span> right</div>
  <div>Left <span style="vertical-align: -4px">lower</span> right</div>
</div>
"#;

fn baseline_positions(_: Scope) -> Element {
    column()
        .padding(10.0)
        .font_size(24.0)
        .line_height(LineHeight::Px(28.0))
        .child(rich_text([
            span("H"),
            span("2").text_baseline(TextBaseline::Subscript),
            span("O and x"),
            span("2").text_baseline(TextBaseline::Superscript),
        ]))
        .child(rich_text([
            span("Left "),
            span("raised").text_baseline(TextBaseline::Shift(7.0)),
            span(" right"),
        ]))
        .child(rich_text([
            span("Left "),
            span("lower").text_baseline(TextBaseline::Shift(-4.0)),
            span(" right"),
        ]))
}

const BASELINE_LIMITS: Limits = Limits {
    off_pixels: 0.0237,
    mean: 2.02,
};
const BASELINE_DIFFERENCE: &str = "at 1.25 the third line is one device pixel lower, since Mara rounds the height of every line; the raised and lowered runs match at 6x";

const PARAGRAPH_SPACING: &str = r#"
<div style="padding: 8px; font-size: 16px; line-height: 24px">
  <div style="width: 170px; word-spacing: 5px; text-indent: 18px">One two three four five six seven eight.</div>
  <div style="width: 170px; text-indent: 18px hanging">One two three four five six seven eight.</div>
  <div style="white-space: pre; tab-size: 54px">i&#9;six&#9;nine</div>
  <div style="white-space: pre; tab-size: 54px">One&#9;two&#9;three</div>
</div>
"#;

fn paragraph_spacing(_: Scope) -> Element {
    const SAMPLE: &str = "One two three four five six seven eight.";
    column()
        .padding(8.0)
        .font_size(16.0)
        .line_height(LineHeight::Px(24.0))
        .child(
            text(SAMPLE)
                .width(170.0)
                .word_spacing(5.0)
                .text_indent(TextIndent::FirstLine(18.0)),
        )
        .child(
            text(SAMPLE)
                .width(170.0)
                .text_indent(TextIndent::Hanging(18.0)),
        )
        .child(text("i\tsix\tnine").tab_width(54.0).text_wrap(false))
        .child(rich_text([span("One\ttwo\tthree").tab_width(54.0)]).text_wrap(false))
}

const SPACING_LIMITS: Limits = Limits {
    off_pixels: 0.0045,
    mean: 0.67,
};
const SPACING_DIFFERENCE: &str =
    "Word positions and tab columns agree, with different horizontal subpixel rounding at 1.25";

const DISPLAY_CASE: &str = r#"
<div style="padding: 8px; font-size: 24px; line-height: 32px">
  <div style="text-transform: uppercase">Straße</div>
  <div>Before <span style="text-transform: lowercase">MIXED</span> After</div>
  <div style="text-transform: capitalize">don't stop now</div>
</div>
"#;

fn display_case(_: Scope) -> Element {
    column()
        .padding(8.0)
        .font_size(24.0)
        .line_height(LineHeight::Px(32.0))
        .child(text("Straße").text_case(TextCase::Uppercase))
        .child(rich_text([
            span("Before "),
            span("MIXED").text_case(TextCase::Lowercase),
            span(" After"),
        ]))
        .child(text("don't stop now").text_case(TextCase::Capitalize))
}
