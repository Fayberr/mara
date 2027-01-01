use mara::prelude::*;

const PLACES: [(&str, u32); 6] = [
    ("Lake", 0x0f766e),
    ("Dunes", 0xb45309),
    ("Harbor", 0x1d4ed8),
    ("Forest", 0x15803d),
    ("Dusk", 0xbe185d),
    ("Ridge", 0x475569),
];

fn picture(i: usize) -> Element {
    row()
        .bg(Color::hex(PLACES[i].1))
        .shared(format!("picture-{i}"), Spring::new(260.0, 28.0))
}

fn name(i: usize) -> Element {
    text(PLACES[i].0).shared(format!("name-{i}"), Spring::new(260.0, 28.0))
}

fn list(open: Signal<Option<usize>>) -> Element {
    grid()
        .grid_columns(3)
        .gap(16.0)
        .children((0..PLACES.len()).map(|i| {
            column()
                .gap(6.0)
                .align(Align::Start)
                .on_click(move || open.set(Some(i)))
                .child(picture(i).width(pct(100.0)).height(90.0).radius(8.0))
                .child(name(i))
        }))
}

fn detail(open: Signal<Option<usize>>, i: usize) -> Element {
    column()
        .gap(12.0)
        .align(Align::Start)
        .on_click(move || open.set(None))
        .child(picture(i).width(pct(100.0)).height(220.0).radius(20.0))
        .child(name(i).font_size(30.0))
        .child("Click to go back. You can do so while it still moves.")
}

pub fn view(cx: Scope) -> Element {
    let open = cx.signal(None);
    column()
        .padding(24.0)
        .child(dynamic(move |_| match open.get() {
            Some(i) => detail(open, i),
            None => list(open),
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Places").size(520.0, 400.0), view)
        .run()
}
