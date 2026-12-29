use crate::{Case, Limits, case};
use mara_testing::TestApp;
use mara_types::{
    Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, WindowEvent,
};
use mara_ui::prelude::*;
use mara_ui::set_zoom;

pub const CASES: &[Case] = &[
    case(
    "pointer-hover",
    view,
    r#"
    <div style="margin: 16px; width: 96px; height: 48px; background: #0e7490"></div>
"#,
)
.size(144, 84)
.scale(1.25)
.prepare(hover),
    case("pointer-states", states, r#"
    <style> .b { width: 88px; height: 36px; border-radius: 10px; background: #94a3b8 } </style>
    <div style="padding: 16px; display: flex; flex-wrap: wrap; gap: 16px">
      <div class="b" style="background: #7c3aed; box-shadow: 0 0 0 3px #111827"></div>
      <div class="b" style="background: #0e7490"></div>
      <div class="b"></div>
      <div class="b" style="opacity: .4"></div>
    </div>
"#)
    .size(228, 120)
    .loosen(
        Limits {
            off_pixels: 0.004,
            mean: 0.25,
        },
        "same outlines at 12x, the two rasterizers give the pixels of round corners different coverage",
    )
    .prepare(focus_and_hover),
    case("pointer-pressed", states, r#"
    <style> .b { width: 88px; height: 36px; border-radius: 10px; background: #94a3b8 } </style>
    <div style="padding: 16px; display: flex; flex-wrap: wrap; gap: 16px">
      <div class="b"></div>
      <div class="b" style="background: #b91c1c; transform: scale(.9)"></div>
      <div class="b"></div>
      <div class="b" style="opacity: .4"></div>
    </div>
"#)
    .size(228, 120)
    .scale(1.25)
    .prepare(press_second),
    case("pointer-zoom", zoomable, r#"
    <div style="zoom: 1.25; padding: 12px">
      <div style="width: 120px; height: 40px; border: 4px solid #1e293b; border-radius: 12px; background: #fde68a"></div>
      <div style="margin-top: 8px; line-height: 20px">Zoomed text 123</div>
      <div style="margin-top: 8px; width: 60px; height: 1px; background: black"></div>
    </div>
"#)
    .size(220, 140)
    .text()
    .prepare(zoom_in),
];

fn view(_: Scope) -> Element {
    column().padding(16.0).child(
        row()
            .width(96.0)
            .height(48.0)
            .bg(Color::hex(0x64748b))
            .hover(|style| style.bg(Color::hex(0x0e7490))),
    )
}

fn hover(app: &mut TestApp) {
    app.move_to(40.0, 35.0);
}

fn states(_: Scope) -> Element {
    let block = || {
        row()
            .width(88.0)
            .height(36.0)
            .radius(10.0)
            .bg(Color::hex(0x94a3b8))
            .focusable(true)
            .hover(|s| s.bg(Color::hex(0x0e7490)))
            .active(|s| s.bg(Color::hex(0xb91c1c)).scale(0.9))
            .focus(|s| s.bg(Color::hex(0x7c3aed)))
            .focus_visible(|s| {
                s.shadow(Shadow::new(0.0, 0.0, 0.0, Color::hex(0x111827)).spread(3.0))
            })
            .disabled_style(|s| s.opacity(0.4))
    };
    row()
        .width(228.0)
        .height(120.0)
        .wrap(true)
        .align_content(Justify::Start)
        .gap(16.0)
        .padding(16.0)
        .child(block())
        .child(block())
        .child(block())
        .child(block().disabled(true))
}

fn focus_and_hover(app: &mut TestApp) {
    app.key("Tab");
    app.move_to(160.0, 34.0);
}

fn press_second(app: &mut TestApp) {
    for kind in [
        PointerEventKind::Move,
        PointerEventKind::Down(PointerButton::Primary),
    ] {
        app.window_event(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            Point::new(160.0, 34.0),
            Modifiers::default(),
        )));
    }
}

fn zoomable(_: Scope) -> Element {
    column()
        .width(220.0)
        .height(140.0)
        .padding(12.0)
        .align(Align::Start)
        .on_click(|| set_zoom(1.25))
        .child(
            row()
                .width(120.0)
                .height(40.0)
                .border(4.0, Color::hex(0x1e293b))
                .radius(12.0)
                .bg(Color::hex(0xfde68a)),
        )
        .child(
            text("Zoomed text 123")
                .margin_top(8.0)
                .line_height(LineHeight::Px(20.0)),
        )
        .child(
            row()
                .margin_top(8.0)
                .width(60.0)
                .height(1.0)
                .bg(Color::BLACK),
        )
}

fn zoom_in(app: &mut TestApp) {
    app.click_at(5.0, 5.0);
    app.render();
}
