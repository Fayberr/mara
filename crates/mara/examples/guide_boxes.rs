//! Boxes: layered backgrounds, a gradient border, moving dashes, an ellipse and a frame.

use mara::prelude::*;

/// Dotted paper with a border that runs from blue to violet.
fn paper() -> Element {
    let dot = Color::hex(0x94a3b8);
    let dots = radial_gradient([(px(1.0), dot), (px(1.8), dot.with_alpha(0.0))]);
    let blend = [Color::hex(0x38bdf8), Color::hex(0xa855f7)];
    row()
        .width(130.0)
        .height(90.0)
        .center()
        .radius(16.0)
        .border_width(3.0)
        .border_fill(linear_gradient(135.0, blend))
        // The first one is on top.
        .bg([
            BgLayer::new(dots)
                .size(14.0, 14.0)
                .repeat(Repeat::Round)
                .area(BoxArea::Padding),
            BgLayer::new(Color::hex(0xf8fafc)),
        ])
        .child("Paper")
}

/// The dashes move while the pointer is over it.
fn drop_zone(cx: Scope) -> Element {
    let clock = cx.playback();
    clock.pause();
    let way = Keyframes::new(ms(700), [(0.0, 0.0), (1.0, 1.0)])
        .forever()
        .play_on(clock);
    row()
        .width(130.0)
        .height(90.0)
        .center()
        .radius(16.0)
        .border(4.0, Color::hex(0x2563eb))
        .border_style(BorderStyle::Dashed)
        .border_dash_offset_rx(way)
        .on_pointer_enter(move |_| clock.resume())
        .on_pointer_leave(move |_| clock.pause())
        .child("Drop here")
}

/// Only the ellipse can be clicked, and the line around it takes no room.
fn ellipse(cx: Scope) -> Element {
    let clicks = cx.signal(0);
    let ring = |distance| Outline::new(2.0, Color::hex(0xf59e0b)).offset(distance);
    row()
        .width(130.0)
        .height(70.0)
        .center()
        .ellipse()
        .bg(Color::hex(0xfde68a))
        .transition(Transition::new([Prop::Outline], ms(120), Ease::OUT))
        .hover(move |s| s.outline_with(ring(3.0)))
        .on_click(move || clicks.update(|n| *n += 1))
        .child(text_rx(move || format!("{} clicks", clicks.get())))
}

/// The corners of the picture keep their size, however long the text is.
fn bubble(words: &'static str) -> Element {
    // Nine by nine pixels, drawn here instead of loaded: two tones and cut corners.
    let pixels: Vec<u32> = (0..81)
        .map(|i| {
            let (x, y) = (i % 9, i / 9);
            let edge = |v: u32| v.min(8 - v);
            match edge(x) + edge(y) {
                0..=2 => 0,
                _ if edge(x) == 0 || edge(y) == 0 || edge(x) + edge(y) == 3 => 0xff16_6534,
                _ => 0xffbb_f7d0,
            }
        })
        .collect();
    let picture = Image::new(ImageId::unique(), (9, 9), 0, pixels);
    row()
        .padding((8.0, 14.0))
        .frame(Frame::new(picture, 4.0).width(8.0).sharp())
        .child(words)
}

pub fn view(cx: Scope) -> Element {
    row()
        .full()
        .wrap(true)
        .center()
        .align_content(Justify::Center)
        .gap(24.0)
        .bg(Color::WHITE)
        .child(paper())
        .child(drop_zone(cx))
        .child(ellipse(cx))
        .child(bubble("Hi!"))
        .child(bubble("Corners stay as they are."))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Boxes").size(520.0, 260.0), view)
        .run()
}
