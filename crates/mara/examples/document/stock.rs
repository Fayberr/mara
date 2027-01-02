//! A long table whose heading is repeated on every page.

use mara::pdf::{Document, Error, Paper, Summary, mm};
use mara::prelude::*;
use std::io::Write;

const NAMES: [&str; 8] = [
    "Hex bolt M8 × 40",
    "Washer, stainless",
    "Cable tie, black, long enough to go around three pipes at once and still be closed by hand",
    "Linear bearing",
    "Stepper motor",
    "Power supply 24 V",
    "Ribbon cable",
    "Ball valve ½ in",
];

fn line() -> Element {
    grid()
        .grid_columns(vec![px(64.0), fr(1.0), px(90.0), px(80.0)])
        .gap(12.0)
        .padding((6.0, 10.0))
}

fn head() -> Element {
    line()
        .bg(Color::hex(0x1e293b))
        .color(Color::WHITE)
        .font_weight(600)
        .child("No.")
        .child("Part")
        .child(text("In stock").text_align(TextAlign::End))
        .child(text("Shelf").text_align(TextAlign::End))
}

fn part(n: usize) -> Element {
    let count = (n * 7919) % 950;
    line()
        .bg(if n.is_multiple_of(2) {
            Color::hex(0xf1f5f9)
        } else {
            Color::WHITE
        })
        .child(text(format!("{:04}", n + 1)).tabular_nums(true))
        .child(NAMES[n % NAMES.len()])
        .child(
            text(count.to_string())
                .text_align(TextAlign::End)
                .tabular_nums(true)
                .color(if count < 60 {
                    Color::hex(0xb91c1c)
                } else {
                    Color::hex(0x1f2937)
                }),
        )
        .child(text(format!("{}{}", ['A', 'B', 'C'][n % 3], n % 40 + 1)).text_align(TextAlign::End))
}

pub fn write(out: &mut dyn Write) -> Result<Summary, Error> {
    Document::new(Paper::A4)
        .margins(mm(16.0))
        .title("Stock list")
        .language("en")
        .gap(12.0)
        .ui(super::fonts())
        .header(|_| {
            row()
                .justify(Justify::SpaceBetween)
                .padding((0.0, 0.0, 12.0, 0.0))
                .font_size(11.0)
                .color(Color::hex(0x64748b))
                .child("Warehouse 3")
                .child("Stock list")
        })
        .footer(|page| {
            row()
                .justify(Justify::Center)
                .padding((12.0, 0.0, 0.0, 0.0))
                .font_size(11.0)
                .child(text(format!("{} / {}", page.number, page.count)))
        })
        .write(out, |flow| {
            flow.heading(text("Stock list").font_size(24.0).bold())?;
            flow.table(head, (0..200).map(part))
        })
}
