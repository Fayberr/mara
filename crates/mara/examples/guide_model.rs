//! A model from a file: loading it, changing its parts, playing its movement, and a label on it.

use mara::prelude::*;
use mara::space::{Camera, Light, ModelExt, ModelState, Orbit, Play, Spot, model, pin, scene3d};

/// A chest whose lid opens, with a label that stays over it.
fn chest(cx: Scope) -> Element {
    let file = cx.load_model(include_bytes!("support/chest.glb"));
    let orbit = Orbit::new(Camera::new((2.0, 2.0, 4.0), (0.0, 0.6, 0.0)).angle(35.0));
    // As soon as it is there, all of it is in the picture, with room for the open lid.
    cx.effect(move || {
        if let Some(file) = file.file() {
            let (low, mut high) = file.bounds();
            high.y += 1.4;
            orbit.set(untrack(|| orbit.camera()).frame((low, high)));
        }
    });

    let open = cx.signal(false);
    let lid = cx.playback();
    lid.pause();
    let toggle = move || {
        open.update(|open| *open = !*open);
        lid.set_speed(if open.get() { 1.0 } else { -1.0 });
        lid.resume();
    };

    let top = Spot::new();
    let chest = model(file)
        .play(Play::new("Open").once().on(lid))
        .surface("Wood", Color::hex(0x7c2d12))
        .part("Lid", move |part| {
            part.spot(top).cursor(CursorIcon::Pointer).on_click(toggle)
        });
    let label = row()
        .padding_x(8.0)
        .padding_y(4.0)
        .radius(6.0)
        .bg(Color::hex(0x111827))
        .color(Color::WHITE)
        .child("Old maps");

    column()
        .gap(12.0)
        .child(
            scene3d()
                .orbit(orbit)
                .light(Light::sun((-1.0, -2.0, -1.0)).strength(0.9).shadow())
                .light(Light::around(Color::WHITE, Color::hex(0x8a7f72)).strength(0.5))
                .node(chest)
                // At the front edge of the lid, counted from its hinge.
                .pin(
                    pin(top, label)
                        .at((0.0, 0.3, 1.2))
                        .above(8.0)
                        .click_through(),
                )
                .stand_in(move |_| {
                    text_rx(move || match file.state() {
                        ModelState::Loading => "Loading".to_owned(),
                        ModelState::Ready(_) => "This picture needs a graphics card.".to_owned(),
                        ModelState::Failed(error) => error.to_string(),
                    })
                })
                .aria_label("A chest, turn it with the arrow keys")
                .width(420.0)
                .height(260.0)
                .radius(16.0)
                .bg(Color::hex(0xf1f5f9)),
        )
        .child(row().child(button("Open or close").on_click(toggle)))
}

pub fn view(cx: Scope) -> Element {
    column().padding(20.0).child(chest(cx))
}

#[allow(dead_code)]
fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Model").size(460.0, 360.0), view)
        .run()
}
