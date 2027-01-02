//! Scripts that run both ways, ligatures, marks, fallback fonts and color glyphs.

use mara::pdf::{Document, Error, Paper, Summary, mm};
use mara::prelude::*;
use std::io::Write;

fn sample(name: &'static str, content: impl IntoElement) -> Element {
    column()
        .gap(4.0)
        .child(text(name).font_size(11.0).color(Color::hex(0x64748b)))
        .child(content)
}

pub fn write(out: &mut dyn Write) -> Result<Summary, Error> {
    Document::new(Paper::A4)
        .margins(mm(20.0))
        .title("Scripts, كتابة, כתיבה")
        .language("en")
        .gap(18.0)
        .ui(super::fonts())
        .write(out, |flow| {
            flow.heading(text("Scripts").font_size(26.0).bold())?;
            flow.add(sample(
                "Arabic",
                text("السلام عليكم ورحمة الله وبركاته").font_size(24.0),
            ))?;
            flow.add(sample("Hebrew", text("שלום עולם, זה מסמך").font_size(24.0)))?;
            flow.add(sample(
                "Both directions in one line",
                text("The word שלום means peace, and سلام does too (2031).").font_size(18.0),
            ))?;
            flow.add(sample(
                "Latin letters with marks",
                text("Français, Español, Ærøskøbing, Œuvre, Straße").font_size(18.0),
            ))?;
            flow.add(sample(
                "Marks the font has to place itself",
                text("x\u{301} q\u{308} e\u{301}").font_size(18.0),
            ))?;
            flow.add(sample(
                "Arrows that are ligatures",
                text("a -> b => c != d")
                    .font_family("JetBrains Mono")
                    .font_size(18.0),
            ))?;
            flow.add(sample(
                "Color glyphs between letters",
                text("Good 👍🏽 or ❤\u{fe0f} under a 🌈, 👨\u{200d}👩\u{200d}👧").font_size(22.0),
            ))?;
            flow.add(sample(
                "Weights of one variable font, one slanted and one underlined",
                rich_text([
                    span("Light ").weight(300),
                    span("regular ").weight(400),
                    span("bold ").weight(700),
                    span("slanted ").italic(),
                    span("underlined").underline(),
                ])
                .font_size(18.0),
            ))?;
            flow.add(sample(
                "Capitals that are only shown",
                text("written small")
                    .text_case(TextCase::Uppercase)
                    .font_size(18.0),
            ))
        })
}
