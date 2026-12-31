//! Effects: a lit ball, a recolored picture, a mask of parts, an eraser and mixed backgrounds.

use mara::prelude::*;

/// The light comes from the upper left.
fn ball() -> Element {
    let blues = [Color::WHITE, Color::hex(0x3b82f6), Color::hex(0x172554)];
    row().size(64.0).radius(32.0).bg(radial_gradient(blues)
        .circle_radius(34.0)
        .focus(pct(35.0), pct(30.0)))
}

fn sunset() -> Background {
    linear_gradient(180.0, [Color::hex(0xf97316), Color::hex(0x7c3aed)]).into()
}

/// Red and blue trade places while `on`.
fn recolored(on: Signal<bool>) -> Element {
    let swapped = RgbaMatrix::new([
        // Shares of red, green, blue and alpha, then an offset.
        [0.0, 0.0, 1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0, 0.0],
    ]);
    row()
        .size(64.0)
        .bg(sunset())
        .filter_rx(move || {
            if on.get() {
                Filters::from(Filter::Matrix(swapped))
            } else {
                Filters::default()
            }
        })
        .transition(Transition::new([Prop::Filter], ms(300), Ease::OUT))
}

/// Dots that fade out: only what both masks have in common is kept.
fn dotted() -> Element {
    let clear = Color::TRANSPARENT;
    let dot = radial_gradient([(px(3.0), Color::BLACK), (px(4.0), clear)]);
    row().size(64.0).bg(sunset()).mask([
        BgLayer::new(dot)
            .size(8.0, 8.0)
            .repeat(Repeat::Tile)
            .blend(BlendMode::In),
        BgLayer::new(linear_gradient(180.0, [Color::BLACK, clear])),
    ])
}

/// `isolate` keeps the eraser from reaching what is behind.
fn bitten() -> Element {
    stack().size(64.0).isolate(true).child(ball()).child(
        row()
            .absolute()
            .right(-8.0)
            .top(-8.0)
            .size(32.0)
            .radius(16.0)
            .bg(Color::BLACK)
            .blend(BlendMode::Erase),
    )
}

/// Each background mixes with those below it in the list.
fn mixed() -> Element {
    let stripes = linear_gradient(
        90.0,
        [
            (px(0.0), Color::hex(0x64748b)),
            (px(8.0), Color::hex(0x64748b)),
            (px(8.0), Color::WHITE),
            (px(16.0), Color::WHITE),
        ],
    );
    row().size(64.0).bg([
        BgLayer::new(stripes.repeat()).blend(BlendMode::Multiply),
        BgLayer::new(sunset()),
    ])
}

pub fn view(cx: Scope) -> Element {
    let on = cx.signal(false);
    column()
        .padding(24.0)
        .gap(16.0)
        .child(
            row()
                .gap(16.0)
                .child(ball())
                .child(recolored(on))
                .child(dotted())
                .child(bitten())
                .child(mixed()),
        )
        .child(button("Swap red and blue").on_click(move || on.update(|v| *v = !*v)))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Effects").size(440.0, 170.0), view)
        .run()
}
