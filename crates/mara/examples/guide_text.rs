//! Static text, reactive text, rich text spans, inline elements, and links.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let clicked = cx.signal(String::from("none"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(headline())
        .child(notes())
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

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Text").size(460.0, 340.0), view)
        .run()
}
