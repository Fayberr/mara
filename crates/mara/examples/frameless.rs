//! Frameless window with a custom title bar using `use_window()` and automatic
//! laid-out title bar region reporting (for Windows Snap Layouts and Linux CSD drag/resize).

use mara::prelude::*;

const TITLEBAR_HEIGHT: f32 = 36.0;
const CAPTION_BTN_W: f32 = 46.0;

fn caption_button(
    glyph: &'static str,
    hover_bg: Color,
    active_bg: Color,
    on_click: impl FnMut() + 'static,
) -> Element {
    row()
        .width(CAPTION_BTN_W)
        .height(TITLEBAR_HEIGHT)
        .center()
        .color(Color::hex(0xe2e8f0))
        .hover(move |s| s.bg(hover_bg).color(Color::WHITE))
        .active(move |s| s.bg(active_bg).color(Color::WHITE))
        .cursor(CursorIcon::Pointer)
        .on_click(on_click)
        .child(
            svg_path(glyph)
                .view_box(0.0, 0.0, 12.0, 12.0)
                .size(12.0)
                .stroke(1.2, Color::hex(0xe2e8f0)),
        )
}

fn view(_cx: Scope) -> Element {
    let win = use_window();
    let min_win = win.clone();
    let max_win = win.clone();
    let close_win = win.clone();
    let subtle_hover = Color::rgba8(255, 255, 255, 28);
    let subtle_active = Color::rgba8(255, 255, 255, 48);

    let min_btn = titlebar_interactive(caption_button(
        "M2 6h8",
        subtle_hover,
        subtle_active,
        move || min_win.minimize(),
    ));
    let max_btn = titlebar_maximize(caption_button(
        "M2.5 2.5h7v7h-7z",
        subtle_hover,
        subtle_active,
        move || max_win.toggle_maximize(),
    ));
    let close_btn = titlebar_interactive(caption_button(
        "M2.5 2.5l7 7M9.5 2.5l-7 7",
        Color::hex(0xdc2626),
        Color::hex(0xb91c1c),
        move || close_win.close(),
    ));

    let bar = titlebar_drag(
        row()
            .height(TITLEBAR_HEIGHT)
            .bg(Color::hex(0x111827))
            .align(Align::Center)
            .justify(Justify::SpaceBetween)
            .child(
                row()
                    .padding((0.0, 14.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(row().size(10.0).rounded_full().bg(Color::hex(0x38bdf8)))
                    .child(
                        text("Mara Frameless")
                            .font_size(12.5)
                            .font_weight(weight::MEDIUM)
                            .color(Color::hex(0xe2e8f0)),
                    ),
            )
            .child(row().child(min_btn).child(max_btn).child(close_btn)),
    );

    column().full().bg(Color::hex(0x0f172a)).child(bar).child(
        row().grow(1.0).padding(28.0).center().child(
            column()
                .width(pct(100.0))
                .max_width(540.0)
                .padding(32.0)
                .gap(14.0)
                .radius(24.0)
                .smoothing(1.0)
                .bg(Color::hex(0xf8fafc))
                .border(1.0, Color::rgba8(255, 255, 255, 90))
                .shadow(Shadow::new(0.0, 20.0, 48.0, Color::rgba8(0, 0, 0, 120)))
                .child(
                    text("Custom Frame with Native Behavior")
                        .font_size(22.0)
                        .font_weight(weight::BOLD)
                        .color(Color::hex(0x0f172a)),
                )
                .child(
                    text(
                        "Drag the title bar to move, hover the maximize button for Snap \
                             Layouts on Windows, and drag any edge or corner to resize.",
                    )
                    .font_size(14.0)
                    .line_height(1.5)
                    .color(Color::hex(0x475569)),
                )
                .child(
                    row()
                        .padding((10.0, 14.0))
                        .radius(12.0)
                        .smoothing(0.8)
                        .bg(linear_gradient(
                            120.0,
                            [Color::hex(0x2563eb), Color::hex(0x0d9488)],
                        ))
                        .color(Color::WHITE)
                        .justify(Justify::SpaceBetween)
                        .child(text("Squircle surface").font_weight(weight::SEMIBOLD))
                        .child(text("smoothing = 1.0").font_size(12.5)),
                ),
        ),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(
            Window::new("Mara Frameless")
                .size(800.0, 520.0)
                .min_size(420.0, 300.0)
                .frameless(true)
                .bg(Color::hex(0x0f172a))
                .text_color(Color::hex(0xe2e8f0)),
            view,
        )
        .run()
}
