//! A ticket with a caption in its border, lines between its facts and scooped corners.

use mara::prelude::*;

const LINE: Color = Color::rgb8(0x94, 0xa3, 0xb8);

fn fact(name: &'static str, value: &'static str) -> Element {
    column()
        .grow(1.0)
        .child(text(name).font_size(12.0).color(Color::hex(0x475569)))
        .child(text(value).bold())
}

pub fn view(cx: Scope) -> Element {
    let price_first = cx.signal(false);
    let facts = row()
        .gap(24.0)
        // In the middle of the gaps, and never at the edges.
        .gap_lines(GapLine::new(1.0, LINE).style(BorderStyle::Dashed))
        .child(fact("From", "Pier 4"))
        .child(fact("Departs", "09:40"))
        // Only the picture changes: Tab and screen readers still find it last.
        .child(fact("Price", "12 EUR").order_rx(move || if price_first.get() { -1 } else { 0 }));
    let ticket = column()
        .role(Role::Group)
        .aria_label("Ferry")
        .padding(16.0)
        .border(1.0, LINE)
        .radius(12.0)
        .corner_shape(CornerShape::Scoop)
        .bg(Color::WHITE)
        // The padding keeps the line away from the letters.
        .border_caption(Align::Center, text("Ferry").padding((0.0, 8.0)).bold())
        .child(facts);
    let waves = stack()
        .height(64.0)
        .child(
            column()
                .child(row().grow(1.0).bg(Color::hex(0x38bdf8)))
                .child(row().grow(1.0).bg(Color::hex(0x1d4ed8))),
        )
        // Everything in the box shows only inside these letters.
        .cut_to(
            text("ISLAND")
                .font_size(56.0)
                .line_height(1.0)
                .text_align(TextAlign::Center)
                .bold(),
        );
    column()
        .full()
        .padding(16.0)
        .gap(16.0)
        .bg(Color::hex(0xf1f5f9))
        .child(waves)
        .child(ticket)
        .child(
            row()
                .align_self(Align::Start)
                .padding((6.0, 14.0))
                .radius(8.0)
                .corner_shape(CornerShape::Cut)
                .bg(Color::hex(0x1e293b))
                .color(Color::WHITE)
                .role(Role::Button)
                .focusable(true)
                .on_click(move || price_first.update(|first| *first = !*first))
                .child("Move the price"),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Ticket").size(380.0, 260.0), view)
        .run()
}
