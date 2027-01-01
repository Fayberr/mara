use crate::{Case, Limits, case};
use mara_ui::prelude::*;

const RASTER: &str = "FreeType and Skia cover stroke edges differently and round glyph origins differently; glyphs, line breaks and positions match at 8x";
const SNAP: &str = "at 1.25 the 22.5 px line boxes are rounded to whole device pixels differently, so some baselines differ by one device pixel";

pub const CASES: &[Case] = &[
    case("fonts-typography-controls", typography_controls, TYPOGRAPHY_CONTROLS).text().loosen(TYPOGRAPHY_LIMITS, TYPOGRAPHY_DIFFERENCE),
    case("fonts-typography-controls-125", typography_controls, TYPOGRAPHY_CONTROLS)
        .scale(1.25).text().loosen(TYPOGRAPHY_LIMITS, TYPOGRAPHY_DIFFERENCE),
    case(
        "fonts-variable-weight",
        variable_weight,
        r#"
        <div style="padding: 8px; font-size: 22px; line-height: 29px">
          <div style="font-weight: 100">Weight 100 agfj</div>
          <div style="font-weight: 250">Weight 250 agfj</div>
          <div style="font-weight: 450">Weight 450 agfj</div>
          <div style="font-weight: 650">Weight 650 agfj</div>
          <div style="font-weight: 900">Weight 900 agfj</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0132,
            mean: 1.35,
        },
        RASTER,
    ),
    case(
        "fonts-fallback",
        fallback,
        r#"
        <div style="padding: 10px; font-size: 17px; line-height: 28px; font-family: 'JetBrains Mono', 'Noto Sans Hebrew', 'Noto Sans Arabic', 'Noto Color Emoji'">
          <div>mono שלום mono</div>
          <div>mono مرحبا mono</div>
          <div>mono 😀 🌈 mono</div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0453,
            mean: 4.51,
        },
        RASTER,
    ),
    case("fonts-scale-125", sample, SAMPLE)
        .size(192, 112)
        .scale(1.25)
        .text()
    .loosen(
        Limits {
            off_pixels: 0.0972,
            mean: 8.18,
        },
        SNAP,
    ),
    case("fonts-scale-150", sample, SAMPLE)
        .size(192, 112)
        .scale(1.5)
        .text()
    .loosen(
        Limits {
            off_pixels: 0.0076,
            mean: 1.16,
        },
        RASTER,
    ),
    case("fonts-scale-200", sample, SAMPLE)
        .size(192, 112)
        .scale(2.0)
        .text()
    .loosen(
        Limits {
            off_pixels: 0.0086,
            mean: 1.12,
        },
        RASTER,
    ),
    case("fonts-custom-palette", custom_palette, CUSTOM_PALETTE).text(),
    case("fonts-custom-palette-125", custom_palette, CUSTOM_PALETTE).scale(1.25).text(),
    case("fonts-fallback-size", fallback_size, FALLBACK_SIZE).text(),
    case("fonts-fallback-size-125", fallback_size, FALLBACK_SIZE).scale(1.25).text(),
];

pub const FLAWS: &[Case] = &[];

const SAMPLE: &str = r#"
    <div style="padding: 8px; line-height: 18px">
      <div style="font-size: 9px">Nine: minimum 0123456789</div>
      <div style="font-size: 12px">Twelve: Hamburgefonstiv</div>
      <div style="font-size: 14px">Fourteen: illicit mimicry</div>
      <div style="font-size: 17px; line-height: 24px; font-weight: 600">Seventeen AVAW</div>
      <div style="font-size: 13px; font-family: 'JetBrains Mono'">mono_13 == != &lt;=</div>
    </div>
"#;

fn sample(_: Scope) -> Element {
    column()
        .padding(8.0)
        .align(Align::Start)
        .line_height(LineHeight::Px(18.0))
        .child(text("Nine: minimum 0123456789").font_size(9.0))
        .child(text("Twelve: Hamburgefonstiv").font_size(12.0))
        .child(text("Fourteen: illicit mimicry").font_size(14.0))
        .child(
            text("Seventeen AVAW")
                .font_size(17.0)
                .line_height(LineHeight::Px(24.0))
                .font_weight(600),
        )
        .child(
            text("mono_13 == != <=")
                .font_size(13.0)
                .font_family("JetBrains Mono"),
        )
}

fn variable_weight(_: Scope) -> Element {
    column()
        .padding(8.0)
        .font_size(22.0)
        .line_height(LineHeight::Px(29.0))
        .children(
            [100, 250, 450, 650, 900]
                .map(|weight| text(format!("Weight {weight} agfj")).font_weight(weight)),
        )
}

fn fallback(_: Scope) -> Element {
    column()
        .padding(10.0)
        .align(Align::Start)
        .font_size(17.0)
        .line_height(LineHeight::Px(28.0))
        .font_family("JetBrains Mono, Noto Sans Hebrew, Noto Sans Arabic, Noto Color Emoji")
        .child(text("mono שלום mono"))
        .child(text("mono مرحبا mono"))
        .child(text("mono 😀 🌈 mono"))
}

const TYPOGRAPHY_CONTROLS: &str = r#"
<div style="padding: 8px; font-size: 23px; line-height: 31px">
  <div style="font-feature-settings: 'frac' 1, 'kern' 0">From 1/2 to 3/4</div>
  <div style="font-variation-settings: 'opsz' 30, 'wght' 710">Optical weight</div>
  <div style="font-optical-sizing: auto">Auto optical size</div>
  <div style="font-variant-caps: small-caps">Small Capitals</div>
</div>
"#;

fn typography_controls(_: Scope) -> Element {
    column()
        .padding(8.0)
        .font_size(23.0)
        .line_height(LineHeight::Px(31.0))
        .child(text("From 1/2 to 3/4").font_features([(*b"frac", 1), (*b"kern", 0)]))
        .child(rich_text([
            span("Optical weight").font_variations([(*b"opsz", 30.0), (*b"wght", 710.0)])
        ]))
        .child(text("Auto optical size").optical_sizing(true))
        .child(text("Small Capitals").small_caps(true))
}

const TYPOGRAPHY_LIMITS: Limits = Limits {
    off_pixels: 0.026,
    mean: 2.15,
};
const TYPOGRAPHY_DIFFERENCE: &str = "FreeType and Skia round glyph origins and cover edges differently, with a one-pixel baseline difference at 1.25";

const CUSTOM_PALETTE: &str = r#"
<style>
@font-palette-values --custom {
    font-family: 'Noto Color Emoji';
    base-palette: 0;
    override-colors: 7 #a71995, 29 #323495;
}
.palette { margin: 20px; font-family: 'Noto Color Emoji'; font-size: 24px; line-height: 36px }
</style>
<div class="palette"><div>🌈</div><div style="font-palette: --custom">🌈</div></div>
"#;

fn custom_palette(_: Scope) -> Element {
    column()
        .padding(20.0)
        .font_family("Noto Color Emoji")
        .font_size(24.0)
        .line_height(LineHeight::Px(36.0))
        .child(text("🌈").emoji_presentation(EmojiPresentation::Color))
        .child(
            text("🌈").font_palette(
                FontPalette::new(0)
                    .with_colors([(7, Color::hex(0xa71995)), (29, Color::hex(0x323495))]),
            ),
        )
}

const FALLBACK_SIZE: &str = r#"
<div style="margin:20px;font-family:'JetBrains Mono','Noto Sans Hebrew';font-size:20px;line-height:36px">
  <div>Sea <span style="font-size:24px">שלום</span> tide</div>
  <div>Sea שלום tide</div>
</div>
"#;

fn fallback_size(_: Scope) -> Element {
    column()
        .padding(20.0)
        .font_family("JetBrains Mono, Noto Sans Hebrew")
        .font_size(20.0)
        .line_height(LineHeight::Px(36.0))
        .child(
            text("Sea שלום tide")
                .font_size_adjust(FontSizeAdjust::Family("Noto Sans Hebrew".into(), 1.2)),
        )
        .child(text("Sea שלום tide"))
}
