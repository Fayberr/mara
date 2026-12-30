//! Demonstrates combining independent non-normal window building blocks into
//! a docked bar, a click-through HUD overlay, and a desktop widget.

use mara::prelude::*;
use mara::types::ColorScheme;

const BAR_HEIGHT: f32 = 40.0;

#[derive(Clone, Copy)]
struct DeskPalette {
    surface: Color,
    surface_alt: Color,
    border: Color,
    ink: Color,
    muted: Color,
    accent: Color,
    accent_ink: Color,
    accent_soft: Color,
    ok: Color,
    shadow: Color,
    canvas_a: Color,
    canvas_b: Color,
}

impl DeskPalette {
    fn for_scheme(scheme: ColorScheme) -> Self {
        match scheme {
            ColorScheme::Light => Self {
                surface: Color::rgba8(248, 250, 252, 240),
                surface_alt: Color::hex(0xe2e8f0),
                border: Color::rgba8(15, 23, 42, 30),
                ink: Color::hex(0x0f172a),
                muted: Color::hex(0x475569),
                accent: Color::hex(0x0369a1),
                accent_ink: Color::WHITE,
                accent_soft: Color::rgba8(3, 105, 161, 28),
                ok: Color::hex(0x059669),
                shadow: Color::rgba8(15, 23, 42, 38),
                canvas_a: Color::hex(0xe2e8f0),
                canvas_b: Color::hex(0xcbd5e1),
            },
            ColorScheme::Dark => Self {
                surface: Color::rgba8(15, 23, 42, 235),
                surface_alt: Color::rgba8(30, 41, 59, 240),
                border: Color::rgba8(248, 250, 252, 36),
                ink: Color::hex(0xf8fafc),
                muted: Color::hex(0x94a3b8),
                accent: Color::hex(0x38bdf8),
                accent_ink: Color::hex(0x0f172a),
                accent_soft: Color::rgba8(56, 189, 248, 36),
                ok: Color::hex(0x34d399),
                shadow: Color::rgba8(0, 0, 0, 120),
                canvas_a: Color::hex(0x0b1220),
                canvas_b: Color::hex(0x162238),
            },
        }
    }
}

fn bar_body(p: DeskPalette, active_ws: Signal<usize>) -> Element {
    let ws = (1..=4usize).map(|i| {
        let active = move || active_ws.get() == i;
        row()
            .height(26.0)
            .padding((0.0, 10.0))
            .radius(8.0)
            .center()
            .cursor(CursorIcon::Pointer)
            .bg_rx(move || {
                if active() {
                    p.accent_soft
                } else {
                    Color::TRANSPARENT
                }
            })
            .border_rx(move || {
                (
                    1.0,
                    if active() {
                        p.accent
                    } else {
                        Color::TRANSPARENT
                    },
                )
            })
            .on_click(move || active_ws.set(i))
            .child(
                text(format!("{i}"))
                    .font_size(12.5)
                    .font_weight(weight::SEMIBOLD)
                    .color_rx(move || if active() { p.accent } else { p.muted }),
            )
    });

    row()
        .width(pct(100.0))
        .height(BAR_HEIGHT)
        .padding((0.0, 16.0))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .bg(p.surface)
        .border_bottom(1.0, p.border)
        .child(
            row()
                .gap(6.0)
                .align(Align::Center)
                .child(row().size(8.0).rounded_full().bg(p.accent))
                .child(
                    text("Desk")
                        .font_size(13.0)
                        .font_weight(weight::SEMIBOLD)
                        .color(p.ink),
                )
                .child(row().width(10.0))
                .children(ws),
        )
        .child(
            text("Docked Bar  ·  EdgeReserve::top(40)")
                .font_size(12.0)
                .color(p.muted),
        )
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(
                    row()
                        .gap(6.0)
                        .align(Align::Center)
                        .child(row().size(7.0).rounded_full().bg(p.ok))
                        .child(text("Idle 0%").font_size(12.0).color(p.muted)),
                )
                .child(
                    text("17:42")
                        .font_size(13.0)
                        .font_weight(weight::SEMIBOLD)
                        .color(p.ink),
                ),
        )
}

fn overlay_body(p: DeskPalette, pinned: Signal<bool>) -> Element {
    let pill = row()
        .padding((8.0, 12.0))
        .gap(14.0)
        .align(Align::Center)
        .radius(14.0)
        .bg(p.surface)
        .border(1.0, p.border)
        .shadow(Shadow::new(0.0, 10.0, 24.0, p.shadow))
        .child(
            row()
                .size(22.0)
                .radius(7.0)
                .center()
                .bg(p.accent_soft)
                .child(row().size(8.0).rounded_full().bg(p.accent)),
        )
        .child(
            column()
                .gap(1.0)
                .child(
                    text("Focus Overlay")
                        .font_size(12.5)
                        .font_weight(weight::SEMIBOLD)
                        .color(p.ink),
                )
                .child(
                    text("Outside pixels pass clicks through")
                        .font_size(11.0)
                        .color(p.muted),
                ),
        )
        .child(
            row()
                .height(24.0)
                .padding((0.0, 10.0))
                .radius(8.0)
                .center()
                .cursor(CursorIcon::Pointer)
                .bg_rx(move || {
                    if pinned.get() {
                        p.accent
                    } else {
                        p.surface_alt
                    }
                })
                .on_click(move || pinned.update(|v| *v = !*v))
                .child(
                    text_rx(move || if pinned.get() { "Pinned" } else { "Pin" })
                        .font_size(11.5)
                        .font_weight(weight::SEMIBOLD)
                        .color_rx(move || if pinned.get() { p.accent_ink } else { p.ink }),
                ),
        );

    column()
        .padding(12.0)
        .align(Align::End)
        .bg(Color::TRANSPARENT)
        .child(click_region(pill))
}

fn meter(label_text: &'static str, value: &'static str, pct_fill: f32, p: DeskPalette) -> Element {
    column()
        .gap(5.0)
        .child(
            row()
                .justify(Justify::SpaceBetween)
                .align(Align::Center)
                .child(text(label_text).font_size(12.0).color(p.muted))
                .child(
                    text(value)
                        .font_size(12.0)
                        .font_weight(weight::SEMIBOLD)
                        .color(p.ink),
                ),
        )
        .child(
            row()
                .width(pct(100.0))
                .height(6.0)
                .radius(3.0)
                .bg(p.surface_alt)
                .child(
                    row()
                        .width(pct(pct_fill * 100.0))
                        .height(6.0)
                        .radius(3.0)
                        .bg(p.accent),
                ),
        )
}

fn widget_body(p: DeskPalette) -> Element {
    column()
        .width(248.0)
        .padding(18.0)
        .gap(14.0)
        .radius(18.0)
        .bg(p.surface)
        .border(1.0, p.border)
        .shadow(Shadow::new(0.0, 14.0, 32.0, p.shadow))
        .child(
            row()
                .justify(Justify::SpaceBetween)
                .align(Align::Start)
                .child(
                    column()
                        .gap(2.0)
                        .child(
                            text("17:42")
                                .font_size(28.0)
                                .font_weight(weight::BOLD)
                                .color(p.ink),
                        )
                        .child(
                            text("Wednesday · Desktop layer")
                                .font_size(12.0)
                                .color(p.muted),
                        ),
                )
                .child(
                    row()
                        .padding((4.0, 8.0))
                        .radius(999.0)
                        .bg(p.accent_soft)
                        .child(
                            text("Below")
                                .font_size(11.0)
                                .font_weight(weight::SEMIBOLD)
                                .color(p.accent),
                        ),
                ),
        )
        .child(row().width(pct(100.0)).height(1.0).bg(p.border))
        .child(meter("Memory", "8.7 MB", 0.24, p))
        .child(meter("CPU idle", "0.0 %", 0.04, p))
}

fn dock_view(cx: Scope) -> Element {
    let scheme = use_window().color_scheme().get_untracked();
    let active_ws = cx.signal(1usize);
    bar_body(DeskPalette::for_scheme(scheme), active_ws)
}

fn overlay_view(cx: Scope) -> Element {
    let scheme = use_window().color_scheme().get_untracked();
    let pinned = cx.signal(false);
    overlay_body(DeskPalette::for_scheme(scheme), pinned)
}

fn widget_view(_cx: Scope) -> Element {
    let scheme = use_window().color_scheme().get_untracked();
    widget_body(DeskPalette::for_scheme(scheme))
}

#[allow(dead_code)]
fn preview_scene(cx: Scope, scheme: ColorScheme) -> Element {
    let p = DeskPalette::for_scheme(scheme);
    let active_ws = cx.signal(2usize);
    let pinned = cx.signal(true);

    stack()
        .full()
        .bg(linear_gradient(135.0, [p.canvas_a, p.canvas_b]))
        .child(
            column().full().child(bar_body(p, active_ws)).child(
                stack()
                    .grow(1.0)
                    .width(pct(100.0))
                    .child(
                        row()
                            .absolute()
                            .top(16.0)
                            .right(16.0)
                            .child(overlay_body(p, pinned)),
                    )
                    .child(
                        row()
                            .absolute()
                            .bottom(24.0)
                            .right(24.0)
                            .child(widget_body(p)),
                    )
                    .child(
                        column()
                            .absolute()
                            .top(88.0)
                            .left(32.0)
                            .gap(6.0)
                            .child(
                                text("Non-normal window blocks")
                                    .font_size(20.0)
                                    .font_weight(weight::BOLD)
                                    .color(p.ink),
                            )
                            .child(
                                text("Docked top bar, click-through overlay, and desktop widget.")
                                    .font_size(13.0)
                                    .color(p.muted),
                            ),
                    ),
            ),
        )
}

fn main() -> mara::Result<()> {
    let dock = Window::new("Mara Desk Bar")
        .size(1280.0, BAR_HEIGHT)
        .frameless(true)
        .resizable(false)
        .focus_policy(FocusPolicy::Never)
        .show_in_taskbar(false)
        .layer(WindowLayer::AlwaysOnTop)
        .edge_reserve(EdgeReserve::top(BAR_HEIGHT))
        .on_monitor(MonitorPlacement::new(Anchor::Top));

    let overlay = Window::new("Mara Desk Overlay")
        .size(340.0, 96.0)
        .frameless(true)
        .resizable(false)
        .transparent(true)
        .focus_policy(FocusPolicy::Never)
        .show_in_taskbar(false)
        .layer(WindowLayer::AlwaysOnTop)
        .click_through(ClickThrough::All)
        .on_monitor(MonitorPlacement::new(Anchor::TopRight).offset(16.0, BAR_HEIGHT + 16.0))
        .bg(Color::TRANSPARENT);

    let widget = Window::new("Mara Desk Widget")
        .size(248.0, 196.0)
        .frameless(true)
        .resizable(false)
        .transparent(true)
        .show_in_taskbar(false)
        .layer(WindowLayer::Desktop)
        .on_monitor(
            MonitorPlacement::new(Anchor::BottomRight)
                .offset(24.0, 24.0)
                .in_work_area(true),
        )
        .bg(Color::TRANSPARENT);

    App::new()
        .window(dock, dock_view)
        .window(overlay, overlay_view)
        .window(widget, widget_view)
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_cpu::{CpuRenderer, Target};
    use mara_scene::Damage;
    use mara_scene::host::WindowContent;
    use mara_testing::TestApp;

    fn write_png(path: &std::path::Path, rgba: &[u8], w: u32, h: u32) {
        let file = std::fs::File::create(path).expect("create png");
        let mut enc = png::Encoder::new(file, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header");
        writer.write_image_data(rgba).expect("png data");
    }

    fn crop_scale_3x(src: &[u8], src_w: u32, x0: u32, y0: u32, cw: u32, ch: u32) -> Vec<u8> {
        let out_w = (cw * 3) as usize;
        let out_h = (ch * 3) as usize;
        let mut out = vec![0u8; out_w * out_h * 4];
        for dy in 0..out_h {
            let sy = (y0 + (dy / 3) as u32) as usize;
            for dx in 0..out_w {
                let sx = (x0 + (dx / 3) as u32) as usize;
                let si = (sy * src_w as usize + sx) * 4;
                let di = (dy * out_w + dx) * 4;
                out[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
        out
    }

    fn render_to_sheet(name: &str, scheme: ColorScheme, scale: f32, crops: bool) {
        let mut app = TestApp::builder()
            .size(960.0, 540.0)
            .scale(scale)
            .build(move |cx| preview_scene(cx, scheme));
        app.settle();
        let frame = app.ui_mut().frame(std::time::Instant::now());
        let (w, h) = frame.scene.size;
        let mut buf = vec![0u32; (w * h) as usize];
        let mut renderer = CpuRenderer::new();
        let mut target = Target::new(&mut buf, w, h);
        renderer.render(frame.scene, &Damage::Full, frame.glyphs, &mut target);

        let mut rgba = Vec::with_capacity(buf.len() * 4);
        for px in buf {
            let [b, g, r, a] = px.to_le_bytes();
            rgba.extend_from_slice(&[r, g, b, a]);
        }
        let dir = std::path::Path::new("/tmp/mara-d2-sheet");
        let _ = std::fs::create_dir_all(dir);
        write_png(&dir.join(name), &rgba, w, h);
        if crops {
            let ox = (590.0 * scale) as u32;
            let oy = (40.0 * scale) as u32;
            let ow = ((370.0 * scale) as u32).min(w.saturating_sub(ox));
            let oh = ((100.0 * scale) as u32).min(h.saturating_sub(oy));
            let pill = crop_scale_3x(&rgba, w, ox, oy, ow, oh);
            write_png(
                &dir.join(format!("crop3x_overlay_{name}")),
                &pill,
                ow * 3,
                oh * 3,
            );
            let wx = (660.0 * scale) as u32;
            let wy = (290.0 * scale) as u32;
            let ww = ((295.0 * scale) as u32).min(w.saturating_sub(wx));
            let wh = ((245.0 * scale) as u32).min(h.saturating_sub(wy));
            let widget = crop_scale_3x(&rgba, w, wx, wy, ww, wh);
            write_png(
                &dir.join(format!("crop3x_widget_{name}")),
                &widget,
                ww * 3,
                wh * 3,
            );
        }
    }

    #[test]
    #[ignore = "writes review renders to /tmp/mara-d2-sheet/"]
    fn desk_renders_light_and_dark() {
        render_to_sheet("desk_light_1x.png", ColorScheme::Light, 1.0, true);
        render_to_sheet("desk_light_125.png", ColorScheme::Light, 1.25, false);
        render_to_sheet("desk_dark_1x.png", ColorScheme::Dark, 1.0, true);
        render_to_sheet("desk_dark_125.png", ColorScheme::Dark, 1.25, false);
    }
}
