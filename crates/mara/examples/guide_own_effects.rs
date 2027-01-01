//! Own effects: a background, a wave over a card, and a pane that changes what is behind it.

use mara::prelude::*;
use mara::ui::{Effect, EffectPixel};

/// One function in WGSL paints every pixel. This one only needs to know where it is.
fn fade() -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            return vec4<f32>(at.uv.x, 0.4, at.uv.y, 1.0);
        }",
    )
}

/// The same with a parameter, moving the picture of the element, and with a version for
/// windows that the processor paints.
fn wave() -> Effect {
    fn paint(at: &EffectPixel<'_>) -> Color {
        let shift = (at.pos.y * 0.3).sin() * at.number("strength");
        at.picture(Point::new(at.pos.x + shift, at.pos.y))
    }
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            let shift = sin(at.pos.y * 0.3) * params.strength;
            return picture(at.pos + vec2<f32>(shift, 0.0));
        }",
    )
    .param("strength", 0.0)
    .reach(8.0)
    .cpu(paint)
}

/// Turns everything behind a pane to one tint. Where it cannot run, a plain color shows.
fn tint() -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            let light = dot(picture(at.pos).xyz, vec3<f32>(0.3, 0.6, 0.1));
            return blend(vec4<f32>(0.0, 0.0, 0.0, 1.0), params.color, light);
        }",
    )
    .param("color", Color::hex(0xfbbf24))
    .stand_in(Color::rgba8(0xfb, 0xbf, 0x24, 0x80))
}

pub fn view(cx: Scope) -> Element {
    let strong = cx.signal(false);
    let wave = wave();

    let card = column()
        .padding(16.0)
        .radius(12.0)
        .bg(Color::hex(0x2563eb))
        .color(Color::WHITE)
        .test_id("card")
        .effect_rx(move || wave.with("strength", if strong.get() { 8.0 } else { 0.0 }))
        .transition(Transition::new([Prop::Effect], ms(300), Ease::OUT))
        .on_click(move || strong.update(|on| *on = !*on))
        .child("Click to make waves");

    let pane = row()
        .absolute()
        .left(70.0)
        .top(20.0)
        .size(60.0)
        .radius(30.0)
        .backdrop_effect(tint());

    column().padding(24.0).gap(16.0).child(card).child(
        stack()
            .width(200.0)
            .height(100.0)
            .radius(12.0)
            .bg_effect(fade().stand_in(linear_gradient(
                90.0,
                [Color::hex(0x006680), Color::hex(0xff6680)],
            )))
            .child(pane),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Own effects").size(260.0, 240.0), view)
        .run()
}
