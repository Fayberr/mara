//! 3D scenes: a box, then one that moves, and a small stage with light, shadow and clicks.

use mara::prelude::*;
use mara::space::{Camera, Light, Material, Mesh, Orbit, Turn, group, node, scene3d};

/// A box. There is a camera and light already, so this is all it takes.
fn first() -> Element {
    scene3d()
        .node(node(Mesh::cube(1.0)).material(Color::hex(0x2563eb)))
        .size(200.0)
        .into_element()
}

/// The same box, turned by a signal. Only this element is painted again.
fn turning(cx: Scope) -> Element {
    let open = cx.signal(false);
    let angle = move || if open.get() { 120.0 } else { 30.0 };
    let angle = animated(angle, (ms(500), Ease::OUT));
    scene3d()
        .node(
            node(Mesh::cube(1.0))
                .material(Color::hex(0x2563eb))
                .turn_rx(move || Turn::y(angle.get()))
                .cursor(CursorIcon::Pointer)
                .on_click(move || open.update(|on| *on = !*on)),
        )
        .size(200.0)
        .into_element()
}

/// Light, shadow, groups, and a camera that people can move.
fn stage(_: Scope) -> Element {
    let orbit = Orbit::new(Camera::new((3.0, 2.5, 5.0), (0.0, 0.5, 0.0)).angle(35.0));
    let gold = Material::new(Color::hex(0xffcf70)).metal(1.0).rough(0.3);
    let glass = Material::new(Color::hex(0x38bdf8).with_alpha(0.35)).rough(0.1);

    let trophy = group()
        .at((-0.7, 0.0, 0.0))
        .child(node(Mesh::cylinder(0.5, 0.2)).at((0.0, 0.1, 0.0)))
        .child(node(Mesh::ball(0.4)).at((0.0, 0.6, 0.0)).material(gold));

    scene3d()
        .orbit(orbit)
        .light(Light::sun((-1.0, -2.0, -1.0)).strength(0.9).shadow())
        .light(Light::around(Color::hex(0xdbe7ff), Color::hex(0x8a7f72)).strength(0.4))
        .node(
            node(Mesh::plane(6.0, 6.0))
                .material(Material::new(Color::hex(0xe7e5e4)).rough(0.9))
                .no_shadow(),
        )
        .node(trophy)
        .node(node(Mesh::cube(0.8)).at((0.8, 0.4, 0.4)).material(glass))
        .stand_in(|_| text("This picture needs a graphics card."))
        .aria_label("A trophy, turn it with the arrow keys")
        .width(360.0)
        .height(240.0)
        .radius(16.0)
        .bg(Color::hex(0xf1f5f9))
        // An ordinary button on top.
        .child(
            row()
                .absolute()
                .right(10.0)
                .top(10.0)
                .child(button("Reset view").on_click(move || orbit.reset())),
        )
        .into_element()
}

pub fn view(cx: Scope) -> Element {
    column()
        .padding(20.0)
        .gap(16.0)
        .child(row().gap(16.0).child(first()).child(turning(cx)))
        .child(stage(cx))
}

#[allow(dead_code)]
fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("3D").size(460.0, 520.0), view)
        .run()
}
