//! A drawing that is zoomed, labeled and clicked shape by shape.

use mara::prelude::*;
use mara::scene::Path;

struct Room {
    name: &'static str,
    outline: Path,
    label: Point,
    color: Color,
}

fn rooms() -> Vec<Room> {
    let room = |name, outline, x, color| Room {
        name,
        outline: Path::from_svg(outline).expect("a valid path"),
        label: Point::new(x, 14.0),
        color: Color::hex(color),
    };
    vec![
        room("Hall", "M0 0H60V40H30V80H0Z", 24.0, 0x93c5fd),
        room("Studio", "M64 0H140V80H34V44H64Z", 102.0, 0xfcd34d),
    ]
}

/// From the coordinates of the plan to those of the canvas.
fn placed(zoom: f32) -> Affine {
    Affine::translate(20.0, 20.0) * Affine::scale(zoom, zoom)
}

pub fn view(cx: Scope) -> Element {
    let zoom = cx.signal(1.5_f32);
    let picked = cx.signal("Nothing");
    let pipe = Path::from_svg("M10 70 L50 30 L130 70").expect("a valid path");
    let (drawn_pipe, mut water) = (pipe.clone(), Stroke::new(4.0));
    water.cap = LineCap::Round;
    let drawn_water = water.clone();

    let plan = canvas(move |p, _| {
        p.transform(placed(zoom.get()), |p| {
            for room in rooms() {
                let chosen = picked.get() == room.name;
                p.group(if chosen { 1.0 } else { 0.6 }, |p| {
                    p.fill_path(room.outline.clone(), room.color);
                });
                // As wide at every zoom.
                p.stroke_fixed(room.outline.clone(), Stroke::new(1.5), Color::hex(0x334155));
                let label = DrawText::new().center().middle().size(9.0).weight(600);
                p.text_with(room.name, room.label, label);
            }
            let flow = linear_gradient(90.0, [Color::hex(0x0ea5e9), Color::hex(0x7c3aed)]);
            p.stroke(drawn_pipe.clone(), drawn_water.clone(), flow);
        });
    })
    .width(260.0)
    .height(170.0)
    .aria_label("Floor plan")
    .on_pointer_down(move |e| {
        // Back through the transform the plan was drawn with.
        let Some(back) = placed(zoom.get_untracked()).inverse() else {
            return;
        };
        let at = back.transform_point(e.local_position());
        // What was drawn last lies on top, so it is asked first. The line may be missed by 3.
        let hit = if pipe.stroke_contains(at, &water, 3.0) {
            Some("Pipe")
        } else {
            let mut found = rooms().into_iter().rev();
            found
                .find(|room| room.outline.contains(at, FillRule::NonZero))
                .map(|room| room.name)
        };
        picked.set(hit.unwrap_or("Nothing"));
    });

    column()
        .padding(16.0)
        .gap(12.0)
        .align(Align::Start)
        .child(plan)
        .child(text_rx(move || format!("Picked: {}", picked.get())))
        .child(slider(zoom).range(0.5, 1.6).width(260.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Floor plan").size(300.0, 270.0), view)
        .run()
}
