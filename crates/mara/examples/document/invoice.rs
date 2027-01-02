//! An invoice: a letterhead, aligned numbers, a total that stays together, links.

use mara::pdf::{Document, Error, Paper, Summary, keep, link, mm};
use mara::prelude::*;
use std::io::Write;

const INK: Color = Color::hex(0x0f172a);
const SOFT: Color = Color::hex(0x64748b);
const ACCENT: Color = Color::hex(0x0f766e);

const ITEMS: [(&str, &str, u32, u32); 7] = [
    ("Site survey", "Two visits, report with photos", 2, 18_000),
    (
        "Oak table, 220 × 95 cm",
        "Solid oak, oiled finish",
        1,
        214_000,
    ),
    ("Dining chair “Alder”", "Natural leather seat", 6, 32_900),
    ("Wall shelf", "Brackets included", 3, 11_450),
    ("Delivery and assembly", "Third floor, no lift", 1, 24_000),
    (
        "Removal of old furniture",
        "Recycling certificate attached",
        1,
        9_500,
    ),
    ("Care set", "Oil, cloth, fine pad", 2, 2_490),
];

fn money(cents: u32) -> String {
    let (whole, rest) = (cents / 100, cents % 100);
    let mut digits = whole.to_string();
    let mut at = digits.len();
    while at > 3 {
        at -= 3;
        digits.insert(at, ',');
    }
    format!("€{digits}.{rest:02}")
}

fn line() -> Element {
    grid()
        .grid_columns(vec![fr(1.0), px(56.0), px(96.0), px(104.0)])
        .gap(8.0)
}

fn number(value: impl Into<SharedStr>) -> Element {
    text(value.into())
        .text_align(TextAlign::End)
        .tabular_nums(true)
}

fn head() -> Element {
    let label = |name: &'static str| text(name).font_size(11.0).color(SOFT).font_weight(600);
    line()
        .padding((8.0, 0.0))
        .border_bottom(1.0, Color::hex(0xcbd5e1))
        .child(label("Description"))
        .child(label("Quantity").text_align(TextAlign::End))
        .child(label("Price").text_align(TextAlign::End))
        .child(label("Amount").text_align(TextAlign::End))
}

fn item(&(name, detail, count, price): &(&'static str, &'static str, u32, u32)) -> Element {
    line()
        .padding((10.0, 0.0))
        .border_bottom(1.0, Color::hex(0xe2e8f0))
        .child(
            column()
                .gap(2.0)
                .child(text(name).color(INK).font_weight(500))
                .child(text(detail).font_size(12.0).color(SOFT)),
        )
        .child(number(count.to_string()))
        .child(number(money(price)))
        .child(number(money(price * count)))
}

fn letterhead() -> Element {
    row()
        .justify(Justify::SpaceBetween)
        .padding((0.0, 0.0, 32.0, 0.0))
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(
                    row()
                        .size(44.0)
                        .radius(12.0)
                        .bg(linear_gradient(
                            135.0,
                            [Color::hex(0x14b8a6), Color::hex(0x0f766e)],
                        ))
                        .justify(Justify::Center)
                        .align(Align::Center)
                        .child(text("A").font_size(24.0).bold().color(Color::WHITE)),
                )
                .child(
                    column()
                        .child(text("Alder & Finch").font_size(18.0).bold().color(INK))
                        .child(text("Furniture workshop").font_size(12.0).color(SOFT)),
                ),
        )
        .child(
            column()
                .align(Align::End)
                .font_size(12.0)
                .color(SOFT)
                .child("14 Mill Lane, Bristol")
                .child(link(
                    "https://example.com",
                    text("example.com").color(ACCENT),
                ))
                .child(link(
                    "mailto:hello@example.com",
                    text("hello@example.com").color(ACCENT),
                )),
        )
}

fn summary(net: u32) -> Element {
    let tax = net / 5;
    let entry = |name: &'static str, value: u32| {
        row()
            .justify(Justify::SpaceBetween)
            .child(text(name).color(SOFT))
            .child(number(money(value)))
    };
    row().justify(Justify::End).child(
        column()
            .width(260.0)
            .gap(8.0)
            .child(entry("Subtotal", net))
            .child(entry("VAT 20%", tax))
            .child(
                row()
                    .justify(Justify::SpaceBetween)
                    .padding((10.0, 12.0))
                    .radius(8.0)
                    .bg(Color::hex(0xf0fdfa))
                    .color(ACCENT)
                    .bold()
                    .child("Total due")
                    .child(number(money(net + tax))),
            ),
    )
}

pub fn write(out: &mut dyn Write) -> Result<Summary, Error> {
    Document::new(Paper::A4)
        .margins(mm(18.0))
        .title("Invoice 2031-0142")
        .author("Alder & Finch")
        .language("en")
        .gap(20.0)
        .ui(super::fonts())
        .footer(|page| {
            row()
                .justify(Justify::SpaceBetween)
                .font_size(11.0)
                .color(SOFT)
                .child("Payable within 14 days, IBAN GB00 0000 0000 0000 0000 00")
                .child(text(format!("Page {} of {}", page.number, page.count)))
        })
        .write(out, |flow| {
            flow.add(letterhead())?;
            flow.add(
                column()
                    .gap(4.0)
                    .child(text("Invoice 2031-0142").font_size(28.0).bold().color(INK))
                    .child(text("3 March 2031, for Ms. Zoë Åström, Besançon").color(SOFT)),
            )?;
            flow.table(head, ITEMS.iter().map(item))?;
            let net = ITEMS.iter().map(|i| i.2 * i.3).sum();
            flow.add(keep(summary(net)))?;
            flow.add(
                text("Thank you for your order. The office and the first delivery are fully covered by our five year warranty.")
                    .color(SOFT),
            )
        })
}
