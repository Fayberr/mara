//! A desk lamp one can turn with the mouse, a finger or the keyboard, with ordinary controls
//! beside it and on top of it.

use mara::prelude::*;
use mara::space::{
    Camera, Light, Material, Mesh, Node, Orbit, Turn, Vec3, Vertex, group, node, scene3d,
};

const PAINTS: [(&str, u32); 4] = [
    ("Red", 0xdc2626),
    ("Green", 0x0f766e),
    ("Blue", 0x1d4ed8),
    ("White", 0xe7e5e4),
];
const LOWER: f32 = 1.3;
const UPPER: f32 = 1.1;

/// What the controls change.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub lean: Signal<f32>,
    pub reach: Signal<f32>,
    pub light: Signal<f32>,
    pub on: Signal<bool>,
    pub paint: Signal<usize>,
}

impl Lamp {
    pub fn new(cx: Scope) -> Self {
        Self {
            lean: cx.signal(25.0),
            reach: cx.signal(70.0),
            light: cx.signal(1.0),
            on: cx.signal(true),
            paint: cx.signal(0),
        }
    }
}

/// Where one looks at the lamp from at first, and how near one can go.
pub fn orbit() -> Orbit {
    let orbit = Orbit::new(Camera::new((2.6, 2.3, 5.2), (0.15, 0.95, 0.0)).angle(36.0));
    orbit.zoom(2.0, 14.0)
}

/// An open cone: a shape of its own, made of vertices.
fn shade() -> Mesh {
    const PARTS: u32 = 64;
    let (top, bottom, height) = (0.14_f32, 0.42_f32, 0.45_f32);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for part in 0..=PARTS {
        let share = part as f32 / PARTS as f32;
        let (sin, cos) = (share * std::f32::consts::TAU).sin_cos();
        let normal = Vec3::new(cos * height, bottom - top, sin * height);
        for (radius, y) in [(top, height), (bottom, 0.0)] {
            vertices.push(Vertex {
                at: Vec3::new(cos * radius, y, sin * radius),
                normal: normal.unit_or(Vec3::Y),
                uv: (share, y),
            });
        }
        if part > 0 {
            let first = part * 2 - 2;
            indices.extend([first, first + 2, first + 1, first + 1, first + 2, first + 3]);
        }
    }
    Mesh::new(vertices, indices).expect("every index names a vertex")
}

/// How the two arms and the head are turned.
fn turns(lamp: Lamp) -> (Turn, Turn, Turn) {
    let (lean, reach) = (lamp.lean.get(), lamp.reach.get());
    (Turn::z(lean), Turn::z(-lean - reach), Turn::z(reach - 20.0))
}

/// Where the bulb is, for the light that it gives.
fn bulb(lamp: Lamp) -> Vec3 {
    let (lower, upper, head) = turns(lamp);
    let elbow = lower.apply(Vec3::new(0.0, LOWER, 0.0));
    let neck = (lower * upper).apply(Vec3::new(0.0, UPPER, 0.0));
    let inside = (lower * upper * head).apply(Vec3::new(0.0, -0.3, 0.0));
    Vec3::new(0.0, 0.1, 0.0) + elbow + neck + inside
}

fn model(lamp: Lamp) -> Node {
    let paint = move || Material::new(Color::hex(PAINTS[lamp.paint.get()].1)).rough(0.35);
    let steel = Material::new(Color::hex(0xc8ccd2)).metal(1.0).rough(0.3);
    let arm = |length: f32| {
        node(Mesh::cylinder(0.035, length))
            .at((0.0, length / 2.0, 0.0))
            .material(steel.clone())
    };
    let joint = || node(Mesh::ball(0.07)).material(steel.clone());
    let glow = move || {
        let strength = if lamp.on.get() { lamp.light.get() } else { 0.0 };
        Material::new(Color::hex(0xfff7e0)).glow(Color::hex(0xffe2a8), strength)
    };
    let head = group()
        .at((0.0, UPPER, 0.0))
        .turn_rx(move || turns(lamp).2)
        .child(
            node(shade())
                .at((0.0, -0.45, 0.0))
                .material_rx(move || paint().two_sided()),
        )
        .child(
            node(Mesh::ball(0.13))
                .at((0.0, -0.3, 0.0))
                .material_rx(glow)
                .no_shadow(),
        )
        .child(joint())
        .cursor(CursorIcon::Pointer)
        .on_click(move || lamp.on.update(|on| *on = !*on));
    let upper = group()
        .at((0.0, LOWER, 0.0))
        .turn_rx(move || turns(lamp).1)
        .child(arm(UPPER))
        .child(joint())
        .child(head);
    group()
        .child(
            node(Mesh::cylinder(0.5, 0.1))
                .at((0.0, 0.05, 0.0))
                .material_rx(paint),
        )
        .child(
            group()
                .at((0.0, 0.1, 0.0))
                .turn_rx(move || turns(lamp).0)
                .child(arm(LOWER))
                .child(upper),
        )
}

fn labelled(label: &'static str, control: impl IntoElement) -> Element {
    column()
        .gap(6.0)
        .child(text(label).font_size(13.0))
        .child(control)
}

pub fn controls(lamp: Lamp) -> Element {
    let theme = use_theme();
    let swatch = move |(index, (name, color)): (usize, (&'static str, u32))| {
        let ring = move || match lamp.paint.get() == index {
            true => (3.0, theme.with(|t| t.colors.text)),
            false => (1.0, theme.with(|t| t.colors.border_control)),
        };
        row()
            .size(32.0)
            .rounded_full()
            .bg(Color::hex(color))
            .border_rx(ring)
            .role(Role::Button)
            .aria_label(name)
            .focus_visible(|s| s.outline_with(Outline::new(2.0, Color::hex(0x2563eb)).offset(2.0)))
            .on_click(move || lamp.paint.set(index))
    };
    column()
        .width(220.0)
        .gap(20.0)
        .child(text("Desk lamp").font_size(20.0).bold())
        .child(
            row()
                .justify(Justify::SpaceBetween)
                .align(Align::Center)
                .child(text("Light").font_size(13.0))
                .child(switch(lamp.on)),
        )
        .child(labelled("Brightness", slider(lamp.light).range(0.2, 2.0)))
        .child(labelled("Lean", slider(lamp.lean).range(-10.0, 50.0)))
        .child(labelled("Reach", slider(lamp.reach).range(20.0, 110.0)))
        .child(labelled(
            "Paint",
            row()
                .gap(10.0)
                .children(PAINTS.into_iter().enumerate().map(swatch)),
        ))
}

/// The lamp on its table, to turn, move and click.
pub fn scene(lamp: Lamp, orbit: Orbit) -> Element {
    let shine = move || {
        let strength = if lamp.on.get() { lamp.light.get() } else { 0.0 };
        Light::point(bulb(lamp))
            .color(Color::hex(0xffdf9e))
            .strength(strength * 0.8)
            .reach(5.0)
    };
    scene3d()
        .orbit(orbit)
        .light(Light::sun((-1.0, -1.8, -1.2)).strength(0.55).shadow())
        .light(Light::around(Color::hex(0xdfe7f5), Color::hex(0x8d8478)).strength(0.4))
        .light_rx(shine)
        .node(
            node(Mesh::cylinder(2.4, 0.04))
                .at((0.0, -0.02, 0.0))
                .material(Material::new(Color::hex(0xd6c4a8)).rough(0.8))
                .no_shadow(),
        )
        .node(model(lamp))
        .stand_in(|_| {
            column()
                .full()
                .align(Align::Center)
                .justify(Justify::Center)
                .color(Color::hex(0x0f172a))
                .child("The lamp needs a graphics card.")
        })
        .aria_label("Desk lamp, turn it with the arrow keys")
        .grow(1.0)
        .radius(16.0)
        .bg(linear_gradient(
            180.0,
            [Color::hex(0xf8fafc), Color::hex(0xcbd5e1)],
        ))
        .child(
            row()
                .absolute()
                .right(12.0)
                .top(12.0)
                .child(button("Reset view").on_click(move || orbit.reset())),
        )
        .into_element()
}

pub fn view(cx: Scope) -> Element {
    let lamp = Lamp::new(cx);
    row()
        .full()
        .padding(20.0)
        .gap(24.0)
        .bg(Color::WHITE)
        .child(scene(lamp, orbit()))
        .child(controls(lamp))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Model").size(860.0, 520.0), view)
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara::scene::{Damage, host::WindowContent};
    use mara_testing::{Pixels, TestApp, role_name};

    fn draw(app: &mut TestApp, gpu: &mut mara_gpu::Gpu) -> Pixels {
        app.settle();
        let now = app.now();
        let frame = app.ui_mut().frame(now);
        let mut canvas = mara_gpu::Canvas::default();
        gpu.render(&mut canvas, frame.scene, Damage::Full, frame.glyphs)
            .expect("renders");
        assert_eq!(gpu.space_error(), None);
        let (width, height) = frame.scene.size;
        let pixels = Pixels::from_raw(width, height, gpu.read(&canvas).expect("reads"));
        gpu.release(canvas);
        // `MARA_LOOK=folder` keeps the pictures to look at.
        if let Some(folder) = std::env::var_os("MARA_LOOK") {
            static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::path::Path::new(&folder).join(format!("model-{count}.png"));
            pixels.save(&path).expect("writes");
        }
        pixels
    }

    #[test]
    fn controls_and_hands_change_the_lamp() {
        [1.0, 1.25].into_iter().for_each(change_the_lamp);
    }

    fn change_the_lamp(scale: f32) {
        let mut gpu = mara_gpu::Gpu::headless(mara_gpu::Adapter::Software).expect("a driver");
        let mut app = TestApp::builder()
            .size(860.0, 520.0)
            .scale(scale)
            .build(view);
        app.window_event(mara::types::WindowEvent::GraphicsCard(true));
        let start = draw(&mut app, &mut gpu);
        app.click(role_name(Role::Button, "Blue"));
        let blue = draw(&mut app, &mut gpu);
        assert_ne!(start.raw(), blue.raw());
        app.drag((250.0, 450.0), (330.0, 430.0));
        let turned = draw(&mut app, &mut gpu);
        assert_ne!(blue.raw(), turned.raw());
        app.click(role_name(Role::Button, "Reset view"));
        // The pointer now rests on the button, so only the picture below it is compared.
        let back = draw(&mut app, &mut gpu);
        let lamp = |p: &Pixels| {
            let [x, y, w, h] = [20.0, 80.0, 560.0, 400.0].map(|v| (v * scale) as i32);
            p.crop(mara::types::IntRect::new(x, y, w, h)).raw().to_vec()
        };
        assert!(lamp(&back) == lamp(&blue));
    }
}
