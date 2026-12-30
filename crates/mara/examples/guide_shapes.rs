//! Cutting elements to shapes: an animated circle, a frame with a hole, and a tag.

use mara::prelude::*;

pub fn shapes_demo(cx: Scope) -> Element {
    let open = cx.signal(false);
    let badge = stack()
        .size(96.0)
        .bg(Color::hex(0x2563eb))
        .cursor(CursorIcon::Pointer)
        .transition(Transition::new([Prop::Clip], ms(200), Ease::OUT))
        .clip_rx(move || ClipShape::circle(pct(if open.get() { 50.0 } else { 35.0 })))
        .on_click(move || open.update(|v| *v = !*v))
        .child(
            row()
                .absolute()
                .left(-6.0)
                .top(36.0)
                .width(108.0)
                .height(24.0)
                .bg(Color::hex(0xf59e0b)),
        );

    let frame = row().size(96.0).bg(Color::hex(0x0f172a)).clip(
        ClipShape::path(|s| {
            let mut p = Path::rect(Rect::new(0.0, 0.0, s.width, s.height));
            p.move_to(Point::new(20.0, 20.0))
                .line_to(Point::new(s.width - 20.0, 20.0))
                .line_to(Point::new(s.width - 20.0, s.height - 20.0))
                .line_to(Point::new(20.0, s.height - 20.0))
                .close();
            p
        })
        .fill_rule(FillRule::EvenOdd),
    );

    let tag = row()
        .size(96.0)
        .bg(Color::hex(0x16a34a))
        .clip(ClipShape::polygon([
            (pct(0.0), pct(0.0)),
            (pct(80.0), pct(0.0)),
            (pct(100.0), pct(50.0)),
            (pct(80.0), pct(100.0)),
            (pct(0.0), pct(100.0)),
        ]));

    row().gap(16.0).child(badge).child(frame).child(tag)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Shapes").size(360.0, 140.0), shapes_demo)
        .run()
}
