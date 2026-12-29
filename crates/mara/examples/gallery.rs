//! Polished visual gallery showcasing every feature `mara-ui` exposes today.

use mara::prelude::*;

const BG: Color = Color::hex(0xf4f5f7);
const SURFACE: Color = Color::WHITE;
const BORDER: Color = Color::hex(0xe2e8f0);
const INK: Color = Color::hex(0x0f172a);
const MUTED: Color = Color::hex(0x475569);
const ACCENT: Color = Color::hex(0x2563eb);
const ACCENT_HOVER: Color = Color::hex(0x1d4ed8);
const ACCENT_ACTIVE: Color = Color::hex(0x1e40af);
const TEAL: Color = Color::hex(0x0f766e);
const CORAL: Color = Color::hex(0xf97316);
const PLUM: Color = Color::hex(0x7c3aed);
const ROSE: Color = Color::hex(0xe11d48);

#[derive(Clone, PartialEq)]
struct TaskItem {
    id: u32,
    title: String,
    tag: String,
}

fn section(title: &'static str, subtitle: &'static str, body: impl IntoElement) -> Element {
    column()
        .gap(12.0)
        .padding(24.0)
        .radius(16.0)
        .smoothing(0.8)
        .bg(SURFACE)
        .border(1.0, BORDER)
        .shadow(Shadow::new(0.0, 2.0, 8.0, Color::rgba8(15, 23, 42, 12)))
        .child(
            column()
                .gap(4.0)
                .child(
                    text(title)
                        .font_size(18.0)
                        .font_weight(weight::SEMIBOLD)
                        .color(INK),
                )
                .child(text(subtitle).font_size(13.0).color(MUTED)),
        )
        .child(divider().bg(BORDER))
        .child(body)
}

fn pill_button(
    label: &'static str,
    bg: Color,
    hover_bg: Color,
    active_bg: Color,
    fg: Color,
) -> Element {
    row()
        .padding((10.0, 18.0))
        .radius(10.0)
        .smoothing(0.6)
        .bg(bg)
        .color(fg)
        .cursor(CursorIcon::Pointer)
        .role(Role::Button)
        .focusable(true)
        .center()
        .hover(move |s| s.bg(hover_bg))
        .active(move |s| s.bg(active_bg))
        .focus_visible(|s| s.border(2.0, Color::hex(0x93c5fd)))
        .child(text(label).font_size(14.0).font_weight(weight::MEDIUM))
}

fn inspector_window(_cx: Scope) -> Element {
    column()
        .full()
        .padding(24.0)
        .gap(12.0)
        .bg(Color::hex(0x0f172a))
        .color(Color::hex(0xf8fafc))
        .child(
            text("Window Inspector")
                .font_size(20.0)
                .font_weight(weight::BOLD),
        )
        .child(
            text("Opened dynamically from an event handler on the main UI thread.")
                .font_size(13.0)
                .color(Color::hex(0x94a3b8)),
        )
        .child(
            row()
                .padding(16.0)
                .radius(12.0)
                .bg(Color::hex(0x1e293b))
                .border(1.0, Color::hex(0x334155))
                .justify(Justify::SpaceBetween)
                .child(text("Renderer"))
                .child(text("CPU (softbuffer)").color(Color::hex(0x38bdf8))),
        )
}

fn typography_section() -> Element {
    section(
        "Typography",
        "Scale, font weights, tracking, and multi-span rich text.",
        column()
            .gap(10.0)
            .child(
                text("Display Headline 32px")
                    .font_size(32.0)
                    .font_weight(weight::BOLD)
                    .letter_spacing(-0.6),
            )
            .child(
                text("Section Title 22px Semibold")
                    .font_size(22.0)
                    .font_weight(weight::SEMIBOLD),
            )
            .child(
                text("Body copy sits comfortably at 14px with generous line height.")
                    .font_size(14.0)
                    .line_height(1.5)
                    .color(MUTED),
            )
            .child(
                row()
                    .gap(16.0)
                    .wrap(true)
                    .child(text("Light 300").font_weight(weight::LIGHT))
                    .child(text("Regular 400").font_weight(weight::NORMAL))
                    .child(text("Medium 500").font_weight(weight::MEDIUM))
                    .child(text("Bold 700").font_weight(weight::BOLD))
                    .child(text("Italic").italic(true)),
            )
            .child(rich_text([
                span("Mixed spans: ").color(INK).bold(),
                span("highlighted").color(ACCENT).underline(),
                span(", ").color(MUTED),
                span("deprecated").color(ROSE).strikethrough(),
                span(", and ").color(MUTED),
                span("emphasized note").color(TEAL).italic(),
            ])),
    )
}

fn buttons_section() -> Element {
    let disabled = row()
        .padding((10.0, 18.0))
        .radius(10.0)
        .bg(Color::hex(0xe2e8f0))
        .color(Color::hex(0x94a3b8))
        .disabled(true)
        .disabled_style(|s| s.opacity(0.65))
        .center()
        .child(text("Disabled").font_size(14.0).font_weight(weight::MEDIUM));

    section(
        "Buttons and States",
        "Composed directly from layout boxes with hover, active, focus, and disabled styles.",
        row()
            .gap(12.0)
            .wrap(true)
            .align(Align::Center)
            .child(pill_button(
                "Primary Action",
                ACCENT,
                ACCENT_HOVER,
                ACCENT_ACTIVE,
                Color::WHITE,
            ))
            .child(
                pill_button(
                    "Secondary",
                    Color::hex(0xf1f5f9),
                    Color::hex(0xe2e8f0),
                    Color::hex(0xcbd5e1),
                    INK,
                )
                .border(1.0, Color::hex(0xcbd5e1)),
            )
            .child(pill_button(
                "Teal Confirm",
                TEAL,
                Color::hex(0x115e59),
                Color::hex(0x134e4a),
                Color::WHITE,
            ))
            .child(pill_button(
                "Delete Item",
                ROSE,
                Color::hex(0xbe123c),
                Color::hex(0x9f1239),
                Color::WHITE,
            ))
            .child(
                pill_button(
                    "Pill",
                    Color::hex(0x0f172a),
                    Color::hex(0x1e293b),
                    Color::hex(0x334155),
                    Color::WHITE,
                )
                .rounded_full(),
            )
            .child(disabled),
    )
}

fn shadows_section() -> Element {
    let card = |label: &'static str, s: Element| {
        s.height(92.0)
            .radius(14.0)
            .smoothing(0.8)
            .bg(SURFACE)
            .center()
            .child(text(label).font_size(13.0).font_weight(weight::MEDIUM))
    };

    section(
        "Cards and Shadows",
        "Flat borders, soft ambient lift, layered depth, inset wells, and accent glows.",
        grid()
            .grid_columns(5)
            .gap(16.0)
            .child(card("Bordered", column().border(1.0, Color::hex(0xcbd5e1))))
            .child(card(
                "Soft Lift",
                column().shadow(Shadow::new(0.0, 6.0, 16.0, Color::rgba8(15, 23, 42, 28))),
            ))
            .child(card(
                "Layered Depth",
                column().shadow([
                    Shadow::new(0.0, 2.0, 4.0, Color::rgba8(15, 23, 42, 18)),
                    Shadow::new(0.0, 14.0, 28.0, Color::rgba8(15, 23, 42, 34)).spread(-4.0),
                ]),
            ))
            .child(card(
                "Inset Well",
                column()
                    .bg(Color::hex(0xeff1f5))
                    .shadow(Shadow::new(0.0, 3.0, 8.0, Color::rgba8(15, 23, 42, 36)).inset()),
            ))
            .child(card(
                "Cobalt Glow",
                column().shadow(Shadow::new(0.0, 8.0, 22.0, Color::rgba8(37, 99, 235, 95))),
            )),
    )
}

fn gradients_section() -> Element {
    let swatch = |label: &'static str, bg: mara::ui::Gradient| {
        column()
            .gap(8.0)
            .child(
                row()
                    .height(104.0)
                    .radius(14.0)
                    .smoothing(0.8)
                    .bg(bg)
                    .border(1.0, Color::rgba8(15, 23, 42, 16)),
            )
            .child(text(label).font_size(12.0).color(MUTED))
    };

    section(
        "Gradients",
        "Linear (sRGB vs OKLCH interpolation), radial, and conic sweeps.",
        grid()
            .grid_columns(4)
            .gap(16.0)
            .child(swatch(
                "Linear sRGB",
                linear_gradient(125.0, [ACCENT, CORAL]),
            ))
            .child(swatch(
                "Linear OKLCH",
                linear_gradient(125.0, [ACCENT, CORAL]).oklch(),
            ))
            .child(swatch(
                "Radial",
                radial_gradient([Color::hex(0x60a5fa), ACCENT, Color::hex(0x1e1b4b)]),
            ))
            .child(swatch(
                "Conic Sweep",
                conic_gradient(0.0, [ACCENT, TEAL, CORAL, ROSE, PLUM, ACCENT]),
            )),
    )
}

fn squircles_section() -> Element {
    let sample = |label: &'static str, smoothing: f32| {
        column()
            .gap(8.0)
            .align(Align::Center)
            .child(
                row()
                    .size(100.0)
                    .radius(28.0)
                    .smoothing(smoothing)
                    .bg(linear_gradient(145.0, [Color::hex(0x3b82f6), PLUM])),
            )
            .child(text(label).font_size(12.0).color(MUTED))
    };

    section(
        "Squircles and Radii",
        "Continuous curvature from circular arcs (0.0) to full squircles (1.0) plus custom corners.",
        row()
            .gap(20.0)
            .wrap(true)
            .justify(Justify::SpaceEvenly)
            .align(Align::Center)
            .child(sample("Arc 0.0", 0.0))
            .child(sample("Smooth 0.6", 0.6))
            .child(sample("Squircle 1.0", 1.0))
            .child(
                column()
                    .gap(8.0)
                    .align(Align::Center)
                    .child(
                        row()
                            .size(100.0)
                            .radius(Corners::new(40.0, 10.0, 40.0, 10.0))
                            .smoothing(0.8)
                            .bg(linear_gradient(135.0, [TEAL, Color::hex(0x0284c7)])),
                    )
                    .child(text("Asymmetric").font_size(12.0).color(MUTED)),
            )
            .child(
                column()
                    .gap(8.0)
                    .align(Align::Center)
                    .child(
                        row()
                            .size(100.0)
                            .rounded_full()
                            .bg(linear_gradient(135.0, [CORAL, ROSE])),
                    )
                    .child(text("Circle").font_size(12.0).color(MUTED)),
            ),
    )
}

fn glass_section() -> Element {
    let backdrop = stack()
        .height(220.0)
        .radius(16.0)
        .overflow(Overflow::Hidden)
        .bg(linear_gradient(
            115.0,
            [Color::hex(0x1e1b4b), ACCENT, TEAL, CORAL],
        ))
        .child(
            row()
                .absolute()
                .left(48.0)
                .top(24.0)
                .size(140.0)
                .rounded_full()
                .bg(Color::hex(0xfacc15)),
        )
        .child(
            row()
                .absolute()
                .left(280.0)
                .top(70.0)
                .size(160.0)
                .rounded_full()
                .bg(ROSE),
        )
        .child(
            row()
                .absolute()
                .right(70.0)
                .top(20.0)
                .width(180.0)
                .height(180.0)
                .radius(32.0)
                .smoothing(1.0)
                .rotate(18.0)
                .bg(Color::hex(0x2dd4bf)),
        )
        .child(
            row()
                .full()
                .padding(24.0)
                .gap(20.0)
                .align(Align::Center)
                .justify(Justify::Center)
                .child(
                    column()
                        .width(260.0)
                        .height(140.0)
                        .padding(20.0)
                        .gap(8.0)
                        .radius(22.0)
                        .smoothing(1.0)
                        .bg(Color::rgba8(255, 255, 255, 65))
                        .border(1.0, Color::rgba8(255, 255, 255, 165))
                        .backdrop_blur(10.0)
                        .glass(Glass {
                            refraction: 14.0,
                            thickness: 22.0,
                            dispersion: 2.5,
                            rim_light: 0.65,
                            noise: 0.02,
                        })
                        .shadow(Shadow::new(0.0, 12.0, 28.0, Color::rgba8(15, 23, 42, 60)))
                        .justify(Justify::End)
                        .child(
                            text("Refracting Glass")
                                .font_size(16.0)
                                .font_weight(weight::BOLD)
                                .color(Color::WHITE),
                        )
                        .child(
                            text("Blur, edge refraction, dispersion, and rim light.")
                                .font_size(12.0)
                                .color(Color::rgba8(255, 255, 255, 220)),
                        ),
                )
                .child(
                    column()
                        .width(240.0)
                        .height(140.0)
                        .padding(20.0)
                        .gap(8.0)
                        .radius(22.0)
                        .smoothing(0.9)
                        .bg(Color::rgba8(15, 23, 42, 95))
                        .border(1.0, Color::rgba8(255, 255, 255, 90))
                        .backdrop_blur(14.0)
                        .justify(Justify::End)
                        .child(
                            text("Frosted Dark")
                                .font_size(16.0)
                                .font_weight(weight::BOLD)
                                .color(Color::WHITE),
                        )
                        .child(
                            text("Backdrop blur over vivid color fields.")
                                .font_size(12.0)
                                .color(Color::rgba8(226, 232, 240, 220)),
                        ),
                ),
        );

    section(
        "Glass and Backdrop Blur",
        "Real-time CPU backdrop filtering with edge refraction and chromatic dispersion.",
        backdrop,
    )
}

fn blend_modes_section() -> Element {
    let modes = [
        ("Multiply", BlendMode::Multiply),
        ("Screen", BlendMode::Screen),
        ("Overlay", BlendMode::Overlay),
        ("Difference", BlendMode::Difference),
        ("Exclusion", BlendMode::Exclusion),
        ("ColorDodge", BlendMode::ColorDodge),
    ];

    section(
        "Blend Modes",
        "CSS compositing modes overlapping a coral circle onto a cobalt gradient.",
        grid()
            .grid_columns(6)
            .gap(12.0)
            .children(modes.into_iter().map(|(name, mode)| {
                column()
                    .gap(6.0)
                    .align(Align::Center)
                    .child(
                        stack()
                            .size(116.0)
                            .radius(14.0)
                            .overflow(Overflow::Hidden)
                            .bg(linear_gradient(
                                135.0,
                                [Color::hex(0x0ea5e9), Color::hex(0x312e81)],
                            ))
                            .child(
                                row()
                                    .absolute()
                                    .left(14.0)
                                    .top(14.0)
                                    .size(58.0)
                                    .rounded_full()
                                    .bg(Color::hex(0xfef08a)),
                            )
                            .child(
                                row()
                                    .absolute()
                                    .right(14.0)
                                    .bottom(14.0)
                                    .size(62.0)
                                    .rounded_full()
                                    .bg(CORAL)
                                    .blend(mode),
                            ),
                    )
                    .child(text(name).font_size(12.0).color(MUTED))
            })),
    )
}

fn tilt_section(cx: Scope) -> Element {
    let tilt = cx.signal((0.0_f32, 0.0_f32));
    let card_w = 340.0;
    let card_h = 180.0;

    let card = column()
        .width(card_w)
        .height(card_h)
        .padding(24.0)
        .justify(Justify::SpaceBetween)
        .radius(20.0)
        .smoothing(1.0)
        .bg(linear_gradient(
            135.0,
            [Color::hex(0x0f172a), Color::hex(0x1e3a8a), TEAL],
        ))
        .border(1.0, Color::rgba8(255, 255, 255, 70))
        .shadow(Shadow::new(0.0, 18.0, 36.0, Color::rgba8(15, 23, 42, 70)))
        .transform_rx(move || {
            let (rx, ry) = tilt.get();
            Transform3d::new()
                .perspective(750.0)
                .rotate_x(rx)
                .rotate_y(ry)
        })
        .on_pointer_move(move |e| {
            let p = e.local_position();
            let nx = ((p.x / card_w) - 0.5).clamp(-0.5, 0.5);
            let ny = ((p.y / card_h) - 0.5).clamp(-0.5, 0.5);
            tilt.set((-ny * 0.42, nx * 0.42));
        })
        .on_pointer_leave(move |_| {
            tilt.set((0.0, 0.0));
        })
        .child(
            row()
                .justify(Justify::SpaceBetween)
                .child(
                    text("Interactive 3D Card")
                        .font_size(14.0)
                        .font_weight(weight::MEDIUM)
                        .color(Color::rgba8(255, 255, 255, 200)),
                )
                .child(
                    row()
                        .size(28.0)
                        .rounded_full()
                        .bg(Color::rgba8(255, 255, 255, 48)),
                ),
        )
        .child(
            column()
                .gap(4.0)
                .child(
                    text("Move pointer here")
                        .font_size(20.0)
                        .font_weight(weight::BOLD)
                        .color(Color::WHITE),
                )
                .child(
                    text_rx(move || {
                        let (rx, ry) = tilt.get();
                        format!(
                            "Pitch {:+.1} deg, Yaw {:+.1} deg",
                            rx.to_degrees(),
                            ry.to_degrees()
                        )
                    })
                    .font_size(12.0)
                    .color(Color::rgba8(226, 232, 240, 210)),
                ),
        );

    section(
        "3D Perspective Tilt",
        "Flat layer projected with a homography following pointer position.",
        row().padding((16.0, 0.0)).center().child(card),
    )
}

fn grid_section() -> Element {
    let tile = |label: &'static str, bg: Color, fg: Color| {
        row()
            .height(64.0)
            .padding(14.0)
            .radius(12.0)
            .bg(bg)
            .color(fg)
            .center()
            .child(text(label).font_size(13.0).font_weight(weight::MEDIUM))
    };

    section(
        "Grid Layout",
        "Taffy CSS grid with fractional columns, explicit spans, and auto-fill tracks.",
        column()
            .gap(16.0)
            .child(
                grid()
                    .grid_columns([fr(1.0), fr(2.0), fr(1.0)])
                    .gap(12.0)
                    .child(tile("1fr", Color::hex(0xdbeafe), Color::hex(0x1e40af)))
                    .child(tile("2fr main", Color::hex(0x2563eb), Color::WHITE))
                    .child(tile("1fr", Color::hex(0xdbeafe), Color::hex(0x1e40af)))
                    .child(
                        tile("Span 2 columns", Color::hex(0xccfbf1), Color::hex(0x115e59))
                            .grid_column(grid_span(2)),
                    )
                    .child(tile("Span 1", Color::hex(0xffedd5), Color::hex(0x9a3412))),
            )
            .child(
                grid()
                    .grid_columns(Tracks::auto_fit(160.0))
                    .gap(12.0)
                    .children([
                        tile("Auto 1", Color::hex(0xf1f5f9), INK),
                        tile("Auto 2", Color::hex(0xf1f5f9), INK),
                        tile("Auto 3", Color::hex(0xf1f5f9), INK),
                        tile("Auto 4", Color::hex(0xf1f5f9), INK),
                    ]),
            ),
    )
}

fn dynamic_list_section(cx: Scope) -> Element {
    let next_id = cx.signal(4_u32);
    let items = cx.signal(vec![
        TaskItem {
            id: 1,
            title: "Wire CPU renderer into softbuffer".into(),
            tag: "Platform".into(),
        },
        TaskItem {
            id: 2,
            title: "Verify zero idle CPU ticks".into(),
            tag: "Runtime".into(),
        },
        TaskItem {
            id: 3,
            title: "Review gallery screenshots".into(),
            tag: "Design".into(),
        },
    ]);

    let samples = [
        ("Check HiDPI scale transitions", "Platform"),
        ("Audit shadow blur continuity", "Renderer"),
        ("Benchmark incremental layout", "UI"),
        ("Test multi-window waker dispatch", "Runtime"),
    ];

    let add_btn = pill_button(
        "Add item",
        ACCENT,
        ACCENT_HOVER,
        ACCENT_ACTIVE,
        Color::WHITE,
    )
    .on_click(move || {
        let id = next_id.get();
        next_id.set(id + 1);
        let (title, tag) = samples[(id as usize) % samples.len()];
        items.update(|list| {
            list.push(TaskItem {
                id,
                title: format!("{title} #{id}"),
                tag: tag.into(),
            });
        });
    });

    section(
        "Reactive List (each)",
        "Keyed items keep their scopes across updates; add or remove rows in place.",
        column()
            .gap(12.0)
            .child(
                row()
                    .justify(Justify::SpaceBetween)
                    .align(Align::Center)
                    .child(
                        text_rx(move || format!("{} items", items.get().len()))
                            .font_size(14.0)
                            .font_weight(weight::MEDIUM)
                            .color(MUTED),
                    )
                    .child(add_btn),
            )
            .child(column().gap(8.0).child(each(
                items,
                |item| item.id,
                move |_cx, item_sig| {
                    let id = item_sig.get_untracked().id;
                    row()
                        .padding((10.0, 14.0))
                        .radius(10.0)
                        .bg(Color::hex(0xf8fafc))
                        .border(1.0, BORDER)
                        .align(Align::Center)
                        .justify(Justify::SpaceBetween)
                        .gap(12.0)
                        .child(
                            row()
                                .gap(10.0)
                                .align(Align::Center)
                                .child(
                                    row()
                                        .padding((3.0, 8.0))
                                        .rounded_full()
                                        .bg(Color::hex(0xe0f2fe))
                                        .child(
                                            text_rx(move || item_sig.get().tag)
                                                .font_size(11.0)
                                                .font_weight(weight::SEMIBOLD)
                                                .color(Color::hex(0x0369a1)),
                                        ),
                                )
                                .child(
                                    text_rx(move || item_sig.get().title)
                                        .font_size(14.0)
                                        .color(INK),
                                ),
                        )
                        .child(
                            row()
                                .padding((6.0, 12.0))
                                .radius(8.0)
                                .bg(Color::hex(0xffe4e6))
                                .color(Color::hex(0xbe123c))
                                .cursor(CursorIcon::Pointer)
                                .role(Role::Button)
                                .hover(|s| s.bg(Color::hex(0xfecdd3)))
                                .active(|s| s.bg(Color::hex(0xfda4af)))
                                .on_click(move || {
                                    items.update(|list| list.retain(|entry| entry.id != id));
                                })
                                .child(text("Remove").font_size(12.0).font_weight(weight::MEDIUM)),
                        )
                },
            ))),
    )
}

fn gallery(cx: Scope) -> Element {
    column()
        .full()
        .overflow_y(Overflow::Scroll)
        .bg(BG)
        .padding((28.0, 32.0))
        .align(Align::Center)
        .child(
            column()
                .width(pct(100.0))
                .max_width(980.0)
                .gap(20.0)
                .child(
                    row()
                        .justify(Justify::SpaceBetween)
                        .align(Align::Center)
                        .gap(16.0)
                        .child(
                            column()
                                .gap(4.0)
                                .child(
                                    text("Mara Gallery")
                                        .font_size(28.0)
                                        .font_weight(weight::BOLD)
                                        .color(INK),
                                )
                                .child(
                                    text("Visual primitives rendered on the CPU tier.")
                                        .font_size(14.0)
                                        .color(MUTED),
                                ),
                        )
                        .child(
                            pill_button(
                                "Open Inspector",
                                Color::hex(0x0f172a),
                                Color::hex(0x1e293b),
                                Color::hex(0x334155),
                                Color::WHITE,
                            )
                            .on_click(|| {
                                let _ = open_window(
                                    Window::new("Inspector")
                                        .size(380.0, 220.0)
                                        .bg(Color::hex(0x0f172a)),
                                    inspector_window,
                                );
                            }),
                        ),
                )
                .child(typography_section())
                .child(buttons_section())
                .child(shadows_section())
                .child(gradients_section())
                .child(squircles_section())
                .child(glass_section())
                .child(blend_modes_section())
                .child(tilt_section(cx))
                .child(grid_section())
                .child(dynamic_list_section(cx)),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(
            Window::new("Mara Component Gallery")
                .size(1080.0, 820.0)
                .min_size(720.0, 520.0)
                .bg(BG)
                .text_color(INK),
            gallery,
        )
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_testing::TestApp;

    #[test]
    fn visual_lint_passes() {
        let mut app = TestApp::builder().size(1080.0, 820.0).build(gallery);
        app.render();
        let report = app.lint();
        assert!(report.is_clean(), "gallery lint failed:\n{report}");
    }
}
