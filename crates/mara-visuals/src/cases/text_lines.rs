//! Elements inside lines, where lines break, how they end, and text in and around boxes.

use crate::{Case, case};
use mara_testing::TestApp;
use mara_ui::prelude::*;
use mara_widgets::{Caret, CaretShape, text_input};

pub const CASES: &[Case] = &[
    case(
        "text-automatic-hyphens",
        automatic_hyphens,
        AUTOMATIC_HYPHENS,
    )
    .text(),
    case(
        "text-automatic-hyphens-125",
        automatic_hyphens,
        AUTOMATIC_HYPHENS,
    )
    .scale(1.25)
    .text(),
    case("text-fit-width", fit_width, FIT_WIDTH).text(),
    case("text-fit-width-125", fit_width, FIT_WIDTH)
        .scale(1.25)
        .text(),
    case("text-inline-baseline", inline_baseline, INLINE_BASELINE).text(),
    case("text-inline-baseline-125", inline_baseline, INLINE_BASELINE)
        .scale(1.25)
        .text(),
    case("text-inline-align", inline_align, INLINE_ALIGN).text(),
    case("text-inline-align-125", inline_align, INLINE_ALIGN)
        .scale(1.25)
        .text(),
    case("text-soft-hyphens", soft_hyphens, SOFT_HYPHENS).text(),
    case("text-soft-hyphens-125", soft_hyphens, SOFT_HYPHENS)
        .scale(1.25)
        .text(),
    case("text-line-breaks", line_breaks, LINE_BREAKS).text(),
    case("text-line-breaks-125", line_breaks, LINE_BREAKS)
        .scale(1.25)
        .text(),
    case("text-endings", endings, ENDINGS).text(),
    case("text-endings-125", endings, ENDINGS)
        .scale(1.25)
        .text(),
    case("text-cut-to-height", cut_to_height, CUT_TO_HEIGHT).text(),
    case("text-cut-to-height-125", cut_to_height, CUT_TO_HEIGHT)
        .scale(1.25)
        .text(),
    case("text-caret-line", caret_line, "")
        .size(200, 60)
        .prepare(focused)
        .own(CARET),
    case("text-caret-block", caret_block, "")
        .size(200, 60)
        .prepare(to_the_g)
        .own(CARET),
    case("text-caret-block-125", caret_block, "")
        .size(200, 60)
        .scale(1.25)
        .prepare(to_the_g)
        .own(CARET),
    case("text-caret-underline", caret_underline, "")
        .size(200, 60)
        .prepare(to_the_g)
        .own(CARET),
    case("text-trim", trim, TRIM).text(),
    case("text-trim-125", trim, TRIM).scale(1.25).text(),
    case("text-columns", columns, COLUMNS).text(),
    case("text-columns-125", columns, COLUMNS)
        .scale(1.25)
        .text(),
    case("text-around-boxes", around, AROUND).text(),
    case("text-around-boxes-125", around, AROUND)
        .scale(1.25)
        .text(),
    case("text-first-letter", first_letter, FIRST_LETTER).text(),
    case("text-first-letter-125", first_letter, FIRST_LETTER)
        .scale(1.25)
        .text(),
    case("text-ruby", ruby, RUBY).text(),
    case("text-ruby-125", ruby, RUBY).scale(1.25).text(),
    case("text-ruby-lines", ruby_lines, RUBY_LINES).text(),
    case("text-ruby-lines-125", ruby_lines, RUBY_LINES)
        .scale(1.25)
        .text(),
    case("text-emphasis", emphasis, EMPHASIS).text(),
    case("text-emphasis-125", emphasis, EMPHASIS)
        .scale(1.25)
        .text(),
    case(
        "text-hanging-punctuation",
        hanging_punctuation,
        HANGING_PUNCTUATION,
    )
    .text(),
    case(
        "text-hanging-punctuation-125",
        hanging_punctuation,
        HANGING_PUNCTUATION,
    )
    .scale(1.25)
    .text(),
];

const INLINE_BASELINE: &str = r#"
    <div style="margin: 12px; font-size: 16px; line-height: 40px">
      Box <span style="display: inline-block; width: 24px; height: 30px; background: #b91c1c"></span>
      stands on the baseline, gypsy
      <span style="display: inline-block; width: 24px; height: 8px; background: #1d4ed8"></span>
    </div>
"#;

fn block(width: f32, height: f32, color: u32) -> Element {
    column().width(width).height(height).bg(Color::hex(color))
}

fn inline_baseline(_: Scope) -> Element {
    column().padding(12.0).child(
        rich_text([
            span("Box "),
            inline(block(24.0, 30.0, 0xb91c1c)).inline_align(InlineAlign::Baseline),
            span(" stands on the baseline, gypsy "),
            inline(block(24.0, 8.0, 0x1d4ed8)).inline_align(InlineAlign::Baseline),
        ])
        .width(216.0)
        .font_size(16.0)
        .line_height(LineHeight::Px(40.0)),
    )
}

/// One line for each place, and one that a box makes taller on both sides.
const INLINE_ALIGN: &str = r#"
    <style>i { display: inline-block; width: 16px; background: #1d4ed8 }</style>
    <div style="margin: 10px; font-size: 16px; line-height: 32px">
      <div style="background: #e2e8f0">Top <i style="height: 8px; vertical-align: top"></i>
        end <i style="height: 8px; vertical-align: bottom; background: #b91c1c"></i>
        mid <i style="height: 8px; vertical-align: middle; background: #16a34a"></i></div>
      <div style="background: #fef3c7">Up <i style="height: 8px; vertical-align: 8px"></i>
        down <i style="height: 8px; vertical-align: -8px; background: #b91c1c"></i>
        <span style="display: inline-block; vertical-align: baseline; padding: 4px 6px; background: #1d4ed8; color: white; font-size: 11px; line-height: 16px">tag</span></div>
      <div style="background: #dcfce7">Mid <i style="height: 48px; vertical-align: middle"></i>
        tall <i style="height: 24px; vertical-align: top; background: #b91c1c"></i></div>
    </div>
"#;

fn inline_align(_: Scope) -> Element {
    let at = |height, color, align| inline(block(16.0, height, color)).inline_align(align);
    let tag = text("tag")
        .padding((4.0, 6.0))
        .bg(Color::hex(0x1d4ed8))
        .color(Color::WHITE)
        .font_size(11.0)
        .line_height(LineHeight::Px(16.0));
    column()
        .padding(10.0)
        .font_size(16.0)
        .line_height(LineHeight::Px(32.0))
        .child(
            rich_text([
                span("Top "),
                at(8.0, 0x1d4ed8, InlineAlign::Top),
                span(" end "),
                at(8.0, 0xb91c1c, InlineAlign::Bottom),
                span(" mid "),
                at(8.0, 0x16a34a, InlineAlign::Middle),
            ])
            .bg(Color::hex(0xe2e8f0)),
        )
        .child(
            rich_text([
                span("Up "),
                at(8.0, 0x1d4ed8, InlineAlign::Shift(8.0)),
                span(" down "),
                at(8.0, 0xb91c1c, InlineAlign::Shift(-8.0)),
                span(" "),
                inline(tag).inline_align(InlineAlign::Baseline),
            ])
            .bg(Color::hex(0xfef3c7)),
        )
        .child(
            rich_text([
                span("Mid "),
                at(48.0, 0x1d4ed8, InlineAlign::Middle),
                span(" tall "),
                at(24.0, 0xb91c1c, InlineAlign::Top),
            ])
            .bg(Color::hex(0xdcfce7)),
        )
}

const SOFT_HYPHENS: &str = r#"
    <div style="margin: 10px; line-height: 20px">
      <div style="width: 116px; background: #e2e8f0">An un&shy;for&shy;get&shy;ta&shy;ble
        <u>light&shy;house</u> by the har&shy;bor</div>
      <div style="width: 96px; margin-top: 10px; background: #fef3c7; text-align: right">The
        un&shy;for&shy;get&shy;ta&shy;ble har&shy;bor</div>
    </div>
"#;

fn soft_hyphens(_: Scope) -> Element {
    column()
        .padding(10.0)
        .gap(10.0)
        .line_height(LineHeight::Px(20.0))
        .align(Align::Start)
        .child(
            rich_text([
                span("An un\u{AD}for\u{AD}get\u{AD}ta\u{AD}ble "),
                span("light\u{AD}house").underline(),
                span(" by the har\u{AD}bor"),
            ])
            .width(116.0)
            .bg(Color::hex(0xe2e8f0)),
        )
        .child(
            text("The un\u{AD}for\u{AD}get\u{AD}ta\u{AD}ble har\u{AD}bor")
                .width(96.0)
                .text_align(TextAlign::Right)
                .bg(Color::hex(0xfef3c7)),
        )
}

const LINE_BREAKS: &str = r#"
    <style>p { margin: 0 0 6px; width: 104px; line-height: 20px }</style>
    <div style="margin: 8px">
      <p style="background: #e2e8f0; word-break: break-all">Key 90417285530266184</p>
      <p style="background: #fef3c7; word-break: keep-all">Unbreakable4210 fits not</p>
      <p style="background: #dcfce7">Weighs just <span style="white-space: nowrap">12 kg net</span> now</p>
    </div>
"#;

fn line_breaks(_: Scope) -> Element {
    let part = |content: Element, color| content.width(104.0).bg(Color::hex(color));
    column()
        .padding(8.0)
        .gap(6.0)
        .line_height(LineHeight::Px(20.0))
        .align(Align::Start)
        .child(part(
            text("Key 90417285530266184").line_breaks(LineBreaks::Anywhere),
            0xe2e8f0,
        ))
        .child(part(
            text("Unbreakable4210 fits not").line_breaks(LineBreaks::KeepWords),
            0xfef3c7,
        ))
        .child(part(
            rich_text([
                span("Weighs just "),
                span("12 kg net").no_break(),
                span(" now"),
            ]),
            0xdcfce7,
        ))
}

/// The browser has no such endings. These are the lines as they have to come out.
const ENDINGS: &str = r#"
    <style>p { margin: 0 0 6px; width: 180px; line-height: 20px; white-space: nowrap; overflow: hidden }
      .fade { -webkit-mask-image: linear-gradient(to right, black calc(100% - 60px), transparent) }</style>
    <div style="margin: 8px">
      <p style="background: #e2e8f0">The lamp keeper walked<br>down to the harbor<b style="color: #1d4ed8; text-decoration: underline">&hellip; more</b></p>
      <p style="background: #fef3c7"><span class="fade" style="display: block">One line that is far too long</span></p>
    </div>
"#;

fn endings(_: Scope) -> Element {
    let part = |content: Element, color| content.width(180.0).bg(Color::hex(color));
    let more = span("\u{2026} more")
        .bold()
        .color(Color::hex(0x1d4ed8))
        .underline();
    column()
        .padding(8.0)
        .gap(6.0)
        .line_height(LineHeight::Px(20.0))
        .align(Align::Start)
        .child(part(
            text("The lamp keeper walked down to the harbor before the first ferry")
                .max_lines(2)
                .text_ending(more),
            0xe2e8f0,
        ))
        .child(part(
            text("One line that is far too long for its box")
                .text_wrap(false)
                .text_ending(fade_out(60.0)),
            0xfef3c7,
        ))
}

const CUT_TO_HEIGHT: &str = r#"
    <div style="margin: 8px; width: 180px; line-height: 20px; white-space: nowrap; background: #dcfce7; height: 50px">As
      many lines as there is<br>room for, the rest is cut a&hellip;</div>
"#;

fn cut_to_height(_: Scope) -> Element {
    column().padding(8.0).align(Align::Start).child(
        text("As many lines as there is room for, the rest is cut away without a number")
            .line_height(LineHeight::Px(20.0))
            .width(180.0)
            .height(50.0)
            .bg(Color::hex(0xdcfce7))
            .cut_to_height(true)
            .ellipsis(true),
    )
}

const CARET: &str = "the headless browser draws no blinking caret and knows no other shape";

fn with_caret(cx: Scope, caret: Caret) -> Element {
    let value = cx.signal(String::from("Text cursor, gypsy"));
    column()
        .padding(12.0)
        .child(text_input(value).caret(caret.blink(None)).autofocus())
}

fn caret_line(cx: Scope) -> Element {
    with_caret(cx, Caret::new().width(3.0).color(Color::hex(0xdc2626)))
}

fn caret_block(cx: Scope) -> Element {
    let green = Color::hex(0x166534);
    with_caret(cx, Caret::new().shape(CaretShape::Block).color(green))
}

fn caret_underline(cx: Scope) -> Element {
    with_caret(cx, Caret::new().shape(CaretShape::Underline).width(2.0))
}

/// Until the ring around the field has faded in.
fn focused(app: &mut TestApp) {
    app.advance(400);
}

fn to_the_g(app: &mut TestApp) {
    app.key("End");
    for _ in 0..5 {
        app.key("Left");
    }
    focused(app);
}

const TRIM: &str = r#"
    <style>.r { display: flex; gap: 10px; align-items: flex-start; margin-bottom: 14px }
      i { width: 22px; height: 22px; background: #1d4ed8 }
      p { margin: 0; text-box: trim-both cap alphabetic; background: #e2e8f0 }</style>
    <div style="margin: 12px">
      <div class="r"><i></i><p style="font-size: 30px; line-height: 44px">Height</p></div>
      <div class="r"><i style="height: 60px"></i>
        <p style="font-size: 16px; line-height: 24px; width: 130px">Hills and bays under a wide sky</p></div>
    </div>
"#;

fn trim(_: Scope) -> Element {
    let line = |height, content: Element| {
        row()
            .gap(10.0)
            .align(Align::Start)
            .child(block(22.0, height, 0x1d4ed8))
            .child(content.text_trim(TextTrim::Both).bg(Color::hex(0xe2e8f0)))
    };
    column()
        .padding(12.0)
        .gap(14.0)
        .child(line(
            22.0,
            text("Height")
                .font_size(30.0)
                .line_height(LineHeight::Px(44.0)),
        ))
        .child(line(
            60.0,
            text("Hills and bays under a wide sky")
                .font_size(16.0)
                .line_height(LineHeight::Px(24.0))
                .width(130.0),
        ))
}

const COLUMNS: &str = r#"
    <style>p { margin: 0 0 12px; font-size: 12px; line-height: 20px; orphans: 1; widows: 1 }</style>
    <div style="margin: 10px">
      <p style="columns: 2; column-gap: 16px; background: #e2e8f0">Boats come in with the tide, and gulls follow them to the pier.</p>
      <p dir="rtl" style="font-family: 'Noto Sans Hebrew'; columns: 2; column-gap: 16px; background: #fef3c7">שלום לכולם על המזח הישן ליד הים</p>
    </div>
"#;

fn columns(_: Scope) -> Element {
    let part = |content: &'static str, color| {
        text(content)
            .font_size(12.0)
            .line_height(LineHeight::Px(20.0))
            .text_columns(TextColumns::count(2).gap(16.0))
            .bg(Color::hex(color))
    };
    column()
        .padding(10.0)
        .gap(12.0)
        .child(part(
            "Boats come in with the tide, and gulls follow them to the pier.",
            0xe2e8f0,
        ))
        .child(part("שלום לכולם על המזח הישן ליד הים", 0xfef3c7).font_family("Noto Sans Hebrew"))
}

const AROUND: &str = r#"
    <style>p { margin: 0 0 8px; font-size: 12px; line-height: 20px; display: flow-root }
      i { width: 60px; height: 30px; background: #1d4ed8 }</style>
    <div style="margin: 8px">
      <p style="background: #e2e8f0"><i style="float: left; margin-right: 10px"></i>Boats come in with the tide, and gulls follow them to it.</p>
      <p style="background: #fef3c7"><i style="float: right; margin-left: 10px"></i>Later the market opens, and all walk down to look.</p>
    </div>
"#;

fn around(_: Scope) -> Element {
    let part = |picture: Element, align, content: &'static str, color| {
        rich_text([inline(picture).inline_align(align), span(content)])
            .font_size(12.0)
            .line_height(LineHeight::Px(20.0))
            .bg(Color::hex(color))
    };
    let picture = || block(60.0, 30.0, 0x1d4ed8);
    column()
        .padding(8.0)
        .gap(8.0)
        .child(part(
            picture().margin_right(10.0),
            InlineAlign::StartSide,
            "Boats come in with the tide, and gulls follow them to it.",
            0xe2e8f0,
        ))
        .child(part(
            picture().margin_left(10.0),
            InlineAlign::EndSide,
            "Later the market opens, and all walk down to look.",
            0xfef3c7,
        ))
}

/// A float starts at the top of the line there, also when that is trimmed. So the letter is
/// put where it belongs, and an empty float keeps its room.
const FIRST_LETTER: &str = r#"
    <div style="margin: 16px; position: relative">
    <b style="position: absolute; font-weight: 400; font-size: 34px; line-height: 40px; text-box: trim-both cap alphabetic">L</b>
    <p style="margin: 0; font-size: 12px; line-height: 16px; display: flow-root; text-box: trim-start cap alphabetic">
      <i style="float: left; width: 27px; height: 24px"></i>et the tide go out, and we walk over the wet sand to the old wreck.</p></div>
"#;

fn first_letter(_: Scope) -> Element {
    // One line of 16 and one capital, divided by how tall capitals are in this font. Above 48
    // pixels the browser smooths letters another way.
    let letter = text("L")
        .font_size(34.0)
        .line_height(LineHeight::Px(40.0))
        .text_trim(TextTrim::Both)
        .width(21.0)
        .margin_right(6.0);
    column().padding(16.0).child(
        rich_text([
            inline(letter).inline_align(InlineAlign::StartSide),
            span("et the tide go out, and we walk over the wet sand to the old wreck."),
        ])
        .font_size(12.0)
        .line_height(LineHeight::Px(16.0))
        .text_trim(TextTrim::Top),
    )
}

const RUBY: &str = r#"
    <style>
      .examples { margin: 20px; font-size: 24px; color: #152034 }
      rt { font-size: 50%; }
      .ruby-inverted { margin-top: 16px; padding: 8px; background: #152034; color: white; }
      .ruby-under { ruby-position: under; }
      ruby { ruby-align: center; ruby-overhang: none; }
      .ruby-line { display: flow-root; }
      .ruby-neighbor { display: inline-block; white-space: pre; }
    </style>
    <div class="examples">
      <div class="ruby-line"><ruby>an<rt>article</rt></ruby><span class="ruby-neighbor"> example</span></div>
      <div class="ruby-inverted"><div class="ruby-line"><span class="ruby-neighbor">See </span><ruby class="ruby-under">A<rt>example</rt></ruby><span class="ruby-neighbor"> today</span></div></div>
    </div>
"#;

fn ruby(_: Scope) -> Element {
    column()
        .padding(20.0)
        .gap(16.0)
        .font_size(24.0)
        .color(Color::hex(0x152034))
        .children([
            rich_text([span("an").ruby("article"), span(" example")]),
            rich_text([
                span("See "),
                span("A").ruby(Ruby::new("example").under()),
                span(" today"),
            ])
            .padding(8.0)
            .bg(Color::hex(0x152034))
            .color(Color::WHITE),
        ])
}

const EMPHASIS: &str = r#"
    <style>
      .emphasis { margin: 20px; font-size: 24px; color: #152034; }
      .emphasis-dark { background: #152034; color: white; padding: 8px; }
      .emphasis-line { display: flow-root; }
    </style>
    <div class="emphasis">
      <div class="emphasis-line" style="text-emphasis: filled dot">Quiet tide</div>
      <div class="emphasis-dark"><div class="emphasis-line"><span style="text-emphasis: open circle; text-emphasis-position: under">Dark</span> <span style="text-emphasis: '*'">sea</span></div></div>
    </div>
"#;

fn emphasis(_: Scope) -> Element {
    column()
        .padding(20.0)
        .font_size(24.0)
        .color(Color::hex(0x152034))
        .children([
            text("Quiet tide").text_emphasis(TextEmphasis::new(EmphasisMark::Dot)),
            rich_text([
                span("Dark").emphasis(TextEmphasis::new(EmphasisMark::Circle).under()),
                span(" "),
                span("sea").emphasis(TextEmphasis::new(EmphasisMark::Custom("*".into()))),
            ])
            .padding(8.0)
            .bg(Color::hex(0x152034))
            .color(Color::WHITE),
        ])
}

const RUBY_LINES: &str = r#"
<style>
  .ruby-lines { display: flow-root; margin: 12px; font-size: 24px; line-height: 36px; }
  .ruby-lines ruby { ruby-align: center; ruby-overhang: none; }
  .ruby-lines rt { font-size: 50%; line-height: normal; }
</style>
<div class="ruby-lines">Sea breeze<br><ruby>North<rt>direction</rt></ruby><br><ruby style="ruby-position:under">Late tide<rt>evening</rt></ruby></div>
"#;

fn ruby_lines(_: Scope) -> Element {
    rich_text([
        span("Sea breeze\n"),
        span("North").ruby("direction"),
        span("\n"),
        span("Late tide").ruby(Ruby::new("evening").under()),
    ])
    .margin(12.0)
    .font_size(24.0)
    .line_height(LineHeight::Px(36.0))
}

const HANGING_PUNCTUATION: &str = r#"
<style>
.hang { display: flex; flex-direction: column; gap: 12px; margin: 20px; font-size: 20px; font-family: 'JetBrains Mono'; }
.hang div { width: 144px; background: #e5e9f0; line-height: 28px; }
.hang .end { text-align: right; }
.hang .start-mark { margin-inline-start: -1ch; }
.hang .end-mark { margin-inline-end: -1ch; }
</style>
<div class="hang"><div><span class="start-mark">(</span>start)</div><div class="end">(end<span class="end-mark">)</span></div><div><span class="start-mark">(</span>both<span class="end-mark">)</span></div></div>
"#;

fn hanging_punctuation(_: Scope) -> Element {
    column()
        .padding(20.0)
        .gap(12.0)
        .font_size(20.0)
        .font_family("JetBrains Mono")
        .line_height(LineHeight::Px(28.0))
        .children(
            [
                text("(start)").hanging_punctuation(HangingPunctuation::Start),
                text("(end)")
                    .text_align(TextAlign::End)
                    .hanging_punctuation(HangingPunctuation::End),
                text("(both)").hanging_punctuation(HangingPunctuation::Both),
            ]
            .map(|line| line.width(144.0).bg(Color::hex(0xe5e9f0))),
        )
}

const FIT_WIDTH: &str = r#"
<style>
.fit { margin: 20px; font-family: 'JetBrains Mono'; font-size: 20px; line-height: 28px; }
.fit div { width: 120px; background: #e5e9f0; margin-bottom: 12px; }
</style>
<div class="fit"><div>Quiet tide</div><div>North wind Soft rains</div></div>
"#;

fn fit_width(_: Scope) -> Element {
    column()
        .padding(20.0)
        .gap(12.0)
        .font_family("JetBrains Mono")
        .line_height(LineHeight::Px(28.0))
        .children(
            [
                text("Quiet tide").text_fit(TextFit::new(8.0, 40.0)),
                text("North wind Soft rains").text_fit(TextFit::new(8.0, 40.0).lines(2)),
            ]
            .map(|line| line.width(120.0).bg(Color::hex(0xe5e9f0))),
        )
}

const AUTOMATIC_HYPHENS: &str = r#"
<style>
.hyphens { margin: 20px; font-size: 20px; font-family: 'JetBrains Mono'; line-height: 28px; }
.hyphens div { margin-bottom: 12px; background: #e5e9f0; }
</style>
<div class="hyphens"><div style="width: 62px">sea&shy;shore</div><div style="width: 120px">sea&shy;shore</div></div>
"#;

fn automatic_hyphens(_: Scope) -> Element {
    column()
        .padding(20.0)
        .gap(12.0)
        .font_size(20.0)
        .font_family("JetBrains Mono")
        .line_height(LineHeight::Px(28.0))
        .hyphenator(Hyphenator::new(|word| {
            if word == "seashore" {
                vec![3]
            } else {
                Vec::new()
            }
        }))
        .children([62.0, 120.0].map(|width| text("seashore").width(width).bg(Color::hex(0xe5e9f0))))
}
