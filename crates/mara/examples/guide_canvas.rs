//! Custom 2D vector drawing with `canvas`, `Painter`, and `Path`.

use mara::prelude::*;
use mara::scene::Path;

pub fn view(cx: Scope) -> Element {
    let progress = cx.signal(0.65_f32);

    column()
        .padding(24.0)
        .gap(12.0)
        .child(
            canvas(move |p, size| {
                let p_val = progress.get().clamp(0.0, 1.0);
                let bg_rect = Rect::new(0.0, 0.0, size.width, size.height);
                p.fill_rounded(bg_rect, 12.0, Color::hex(0xf1f5f9));

                // Draw a reactive bar.
                let bar = Rect::new(16.0, 24.0, (size.width - 32.0) * p_val, 16.0);
                p.shadow(
                    bar,
                    8.0,
                    Shadow::new(0.0, 2.0, 6.0, Color::rgba8(37, 99, 235, 70)),
                );
                p.fill_rounded(
                    bar,
                    8.0,
                    linear_gradient(90.0, [Color::hex(0x2563eb), Color::hex(0x38bdf8)]),
                );

                // Draw a sparkline path.
                let mut line = Path::new();
                line.move_to(Point::new(16.0, 100.0))
                    .line_to(Point::new(76.0, 72.0))
                    .line_to(Point::new(136.0, 86.0))
                    .line_to(Point::new(size.width - 16.0, 56.0));
                p.stroke_path(line, 2.5, Color::hex(0x0f766e));
                p.circle(
                    Point::new(size.width - 16.0, 56.0),
                    5.0,
                    Color::hex(0x0f766e),
                );
            })
            .width(320.0)
            .height(120.0),
        )
        .child(slider(progress).range(0.0, 1.0).width(320.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Canvas").size(400.0, 220.0), view)
        .run()
}
