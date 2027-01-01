//! Static text, reactive text, rich text spans, inline elements, and links.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let clicked = cx.signal(String::from("none"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(headline())
        .child(notes())
        .child(readings())
        .child(emphasis())
        .child(curved_label())
        .child(story())
        .child(text("Quiet tide").width(120.0).text_fit(TextFit::new(12.0, 32.0)))
        .child(
            text("Long paragraph truncated cleanly after two lines so the layout stays compact even on narrow windows.")
                .max_lines(2)
                .ellipsis(true)
                .line_height(1.4),
        )
        .child(
            rich_text([
                span("Read the ").color(Color::hex(0x475569)),
                span("release notes").bold().link(1).underline(),
                span(" "),
                inline(badge("new").tone(Tone::Accent)),
                span(" or ").color(Color::hex(0x475569)),
                span("changelog").italic().link(2).color(Color::hex(0x2563eb)),
                span("."),
            ])
            .on_link(move |id| {
                let label = if id == 1 { "release notes" } else { "changelog" };
                clicked.set(label.into());
            }),
        )
        .child(text_rx(move || format!("Last link: {}", clicked.get())))
}

/// Text filled with a gradient, outlined and shadowed.
fn headline() -> Element {
    let gold = linear_gradient(90.0, [Color::hex(0xfacc15), Color::hex(0xf97316)]);
    let blue = linear_gradient(90.0, [Color::hex(0x2563eb), Color::hex(0x7c3aed)]);
    column()
        .font_size(32.0)
        .font_weight(800)
        .child(rich_text([span("Read at "), span("night").fill(blue)]))
        .child(
            text("Outlined")
                .text_fill(gold)
                .text_stroke(TextStroke::new(3.0, Color::hex(0x1e293b)).behind())
                .text_shadow(Shadow::new(0.0, 3.0, 6.0, Color::rgba8(0, 0, 0, 90))),
        )
}

/// A wavy underline in its own color, a raised footnote mark and small capitals.
fn notes() -> Element {
    column()
        .child(rich_text([
            span("Search ").overline(),
            span("agian")
                .underline_with(
                    TextDecoration::new(DecorationStyle::Wavy)
                        .color(Color::hex(0x9c1760))
                        .thickness(1.5)
                        .offset(3.0),
                )
                .link(3),
            span("2").text_baseline(TextBaseline::Superscript),
        ]))
        .child(text("Small Capitals").small_caps(true))
}

/// A reading above two Japanese letters and a note below a letter.
fn readings() -> Element {
    rich_text([
        span("東京").ruby("とうきょう"),
        span(" in example "),
        span("A").ruby(Ruby::new("appendix").under()),
    ])
    .selectable()
}

/// Emphasis follows each visible grapheme, including joined letters.
fn emphasis() -> Element {
    text("Watch the tide").text_emphasis(TextEmphasis::new(EmphasisMark::Sesame).under())
}

/// A label centered on a curve.
fn curved_label() -> Element {
    let mut path = Path::new();
    path.move_to(Point::new(12.0, 60.0))
        .quad_to(Point::new(96.0, 12.0), Point::new(180.0, 60.0));
    let middle = Route::new(&path).length() * 0.5;
    text_on_path(
        "Harbor lights",
        path,
        PathText::new()
            .size(20.0)
            .start_offset(middle)
            .align(TextAlign::Center),
    )
    .width(192.0)
    .height(70.0)
}

/// A story in two columns with a big first letter, beside a mark as tall as its title.
fn story() -> Element {
    let letter = text("O")
        .font_size(41.0)
        .text_trim(TextTrim::Both)
        .margin_right(6.0);
    let title = text("Low tide").font_size(28.0).text_trim(TextTrim::Both);
    column()
        .gap(16.0)
        .child(
            row()
                .gap(10.0)
                .child(column().width(6.0).bg(Color::hex(0xf97316)))
                .child(title),
        )
        .child(
            rich_text([
                inline(letter).inline_align(InlineAlign::StartSide),
                span(
                    "nce the tide was out, the whole village walked over the wet sand to the old ",
                ),
                span("light\u{AD}house").bold(),
                span(", looked for shells and came back before dark."),
            ])
            .font_size(14.0)
            .line_height(LineHeight::Px(20.0))
            .text_trim(TextTrim::Top)
            .text_columns(TextColumns::min_width(160.0).at_most(2).gap(24.0))
            .selectable(),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Text").size(460.0, 480.0), view)
        .run()
}
