mod metrics;

use mara::prelude::*;
use mara::scene::Path;

pub use metrics::Monitor;

use crate::{shell::Page, style::*};

pub fn view(cx: Scope, page_signal: Signal<Page>, monitor: Monitor, cover: [u32; 2]) -> Element {
    let pages: Vec<_> = Page::ALL
        .iter()
        .copied()
        .filter(|p| *p != Page::Home)
        .collect();
    page("home-scroll")
        .child(hero(page_signal))
        .children(pages.chunks(4).map(|four| {
            row()
                .grow(1.0)
                .min_height(150.0)
                .shrink(0.0)
                .gap(12.0)
                .children(four.iter().map(|&page| tile(cx, page, page_signal, cover)))
        }))
        .child(performance(cx, monitor))
}

fn hero(go: Signal<Page>) -> Element {
    let s = settings();
    let accent = tone(|p| p.accent_text);
    let background = tone(|p| p.raised);
    let arrive = Keyframes::new(ms(260), [(0.0, 0.0), (1.0, 1.0)])
        .ease(Ease::OUT)
        .play();
    let motif = canvas(move |p, size| {
        let w = size.width;
        let h = size.height;
        let ink = accent();
        let focal = Point::new(w * 0.52 + (1.0 - arrive.get()) * 14.0, h * 0.49);
        for ring in 0..15 {
            let r = 17.0 + ring as f32 * 15.0;
            let cast = Point::new(focal.x + r * 0.27, focal.y - r * 0.10);
            p.stroke_path(
                Path::circle(cast, r),
                1.0,
                ink.with_alpha(0.10 + 0.01 * (15 - ring) as f32),
            );
        }
        let mut path = Path::new();
        let step = h * 0.23;
        path.move_to(Point::new(focal.x, focal.y - step))
            .line_to(Point::new(focal.x + step, focal.y))
            .line_to(Point::new(focal.x, focal.y + step))
            .line_to(Point::new(focal.x - step, focal.y))
            .close();
        p.fill_path(path.clone(), ink.with_alpha(0.13));
        p.stroke_path(path, 1.7, ink.with_alpha(0.85));
        for (u, v) in [(0.24, 0.23), (0.78, 0.70), (0.56, 0.86)] {
            p.fill_path(Path::circle(Point::new(w * u, h * v), 2.8), ink);
        }
    })
    .width(pct(48.0))
    .height(pct(100.0))
    .absolute()
    .top(0.0)
    .right(0.0)
    .pointer_events(false);
    surface(stack())
        .height(178.0)
        .shrink(0.0)
        .overflow(Overflow::Hidden)
        .bg_rx(move || {
            linear_gradient(
                110.0,
                [
                    background(),
                    background().mix(accent(), 0.05),
                    background().mix(accent(), 0.20),
                ],
            )
        })
        .child(motif)
        .child(
            column()
                .full()
                .padding((20.0, 22.0))
                .justify(Justify::Center)
                .gap(7.0)
                .child(
                    text("Mara Workshop")
                        .font_size_rx(move || s.text_size.get() + 28.0)
                        .font_weight(690)
                        .letter_spacing(-1.35)
                        .line_height(1.12),
                )
                .child(muted("Explore eight interactive desktop scenes.").font_size(14.0))
                .child(
                    row()
                        .margin_top(6.0)
                        .gap(8.0)
                        .align(Align::Center)
                        .child(
                            button("Open Chat")
                                .primary()
                                .test_id("home-open-chat")
                                .on_click(move || go.set(Page::Chat)),
                        )
                        .child(mara::widgets::kbd("Ctrl+K")),
                ),
        )
}

fn tile(cx: Scope, page: Page, go: Signal<Page>, cover: [u32; 2]) -> Element {
    let hovering = cx.signal(false);
    let t = animated(
        move || if hovering.get() { 1.0_f32 } else { 0.0 },
        (ms(170), Ease::OUT),
    );
    let ink = tone(|p| p.accent_text);
    let hover = tone(|p| p.accent_subtle);
    let surface_color = tone(|p| p.raised);
    let focus_color = untrack(ink);
    let caption = match page {
        Page::Chat => "Conversations and calls",
        Page::Lab => "Color, shapes and glass",
        Page::Dashboard => "Charts and a virtual table",
        Page::Studio => "Source, files and terminal",
        Page::Music => "Queue and silent playback",
        Page::Controls => "Forms and widget states",
        Page::TypeMotion => "Scripts and motion curves",
        Page::Windows => "Native desktop surfaces",
        Page::Home => unreachable!("the overview excludes itself"),
    };
    surface(column())
        .padding(8.0)
        .gap(6.0)
        .grow(1.0)
        .basis(0.0)
        .min_width(0.0)
        .bg_rx(move || {
            if hovering.get() {
                hover()
            } else {
                surface_color()
            }
        })
        .on_pointer_enter(move |_| hovering.set(true))
        .on_pointer_leave(move |_| hovering.set(false))
        .active(|s| s.opacity(0.86))
        .focus_visible(move |s| s.border(2.0, focus_color))
        .focusable(true)
        .role(Role::Button)
        .aria_label(page.label())
        .cursor(CursorIcon::Pointer)
        .on_click(move || go.set(page))
        .test_id(format!("tile-{}", page.slug()))
        .child(
            row()
                .grow(1.0)
                .min_height(62.0)
                .radius_rx(settings().radius)
                .overflow(Overflow::Hidden)
                .child(miniature(page, t, cover)),
        )
        .child(
            row()
                .gap(4.0)
                .align(Align::Center)
                .padding_x(3.0)
                .child(text(page.label()).font_weight(670).grow(1.0).ellipsis(true))
                .child(glyph(CHEVRON, 12.0, ink)),
        )
        .child(
            muted(caption)
                .padding((0.0, 3.0, 2.0, 3.0))
                .font_size(10.0)
                .ellipsis(true),
        )
}

fn miniature(page: Page, pointer: Animated<f32>, cover: [u32; 2]) -> Element {
    let settings = settings();
    let colors = move || {
        let artwork = (page == Page::Music).then_some(cover);
        let theme = settings.theme_for(page.slug(), artwork);
        let p = theme.colors;
        (p.accent, p.raised, p.canvas)
    };
    canvas(move |p, size| {
        let (tint, plate, ground) = colors();
        let base = move || plate;
        let hover = pointer.get();
        p.fill_rect(
            Rect::new(0.0, 0.0, size.width.ceil(), size.height.ceil()),
            ground,
        );
        // The drawings are laid out for a height of 62 and grow with the tile.
        let k = (size.height / 62.0).min(size.width / 150.0);
        let (w, h) = ((size.width / k).round(), 62.0);
        let lift = (size.height - h * k) / 2.0;
        let at = move |x: f32, y: f32| Point::new(x * k, y * k + lift);
        let block = move |p: &mut Painter, x: f32, y: f32, width: f32, height: f32, color| {
            p.fill_rounded(
                Rect::new(
                    (x * w * k).round(),
                    (y * k + lift).round(),
                    (width * w * k).round(),
                    (height * k).round(),
                ),
                3.0 * k,
                color,
            );
        };
        match page {
            Page::Chat => {
                block(p, 0.08, 8.0, 0.16, 46.0, base());
                for i in 0..3 {
                    let y = 11.0 + 15.0 * i as f32;
                    p.fill_path(
                        Path::circle(at(w * 0.32, y + 4.0), 4.0 * k),
                        tint.with_alpha(0.60),
                    );
                    block(
                        p,
                        0.37,
                        y,
                        0.46 - 0.07 * i as f32 + 0.05 * hover,
                        3.0,
                        tint.with_alpha(0.5),
                    );
                    block(p, 0.37, y + 6.0, 0.23, 2.0, tint.with_alpha(0.26));
                }
            }
            Page::Lab => {
                for (i, end) in [0x9494cc, 0xe7ad82, 0x7fbaa9].into_iter().enumerate() {
                    let x = w * (0.24 + i as f32 * 0.25);
                    let y = h / 2.0 + if i == 1 { -4.0 * hover } else { 3.0 * hover };
                    p.fill_path(
                        Path::circle(at(x, y), 19.0 * k),
                        linear_gradient(134.0, [tint.with_alpha(0.65), Color::hex(end)]),
                    );
                }
            }
            Page::Dashboard => {
                let mut trace = Path::new();
                for (i, y) in [43.0, 36.0, 40.0, 25.0, 31.0, 19.0, 22.0, 13.0]
                    .into_iter()
                    .enumerate()
                {
                    let x = w * (0.08 + i as f32 * 0.12);
                    let point = at(x, y - hover * i as f32);
                    if i == 0 {
                        trace.move_to(point);
                    } else {
                        trace.line_to(point);
                    }
                    p.fill_path(Path::circle(point, 2.4 * k), tint);
                }
                p.stroke_path(trace, 1.5 * k, tint);
            }
            Page::Studio => {
                block(p, 0.07, 8.0, 0.15, 46.0, base());
                for i in 0..5 {
                    let indent = (i % 3) as f32 * 0.05;
                    let y = 10.0 + 9.0 * i as f32;
                    block(p, 0.28 + indent, y, 0.14, 2.0, tint);
                    block(
                        p,
                        0.45 + indent,
                        y,
                        0.33 - indent,
                        2.0,
                        tint.with_alpha(0.32),
                    );
                }
                block(
                    p,
                    0.79,
                    41.0,
                    0.012,
                    8.0,
                    tint.with_alpha(0.30 + hover * 0.65),
                );
            }
            Page::Music => {
                for j in 0..28 {
                    let x = w * (0.08 + j as f32 * 0.03);
                    let v = 7.0 + (j as f32 * 0.68 + hover * 2.1).sin().abs() * 29.0;
                    let top = at(x, (h - v) / 2.0);
                    p.fill_rounded(
                        Rect::new(
                            top.x.round(),
                            top.y.round(),
                            (2.0 * k).round(),
                            (v * k).round(),
                        ),
                        k,
                        tint.with_alpha(0.72),
                    );
                }
            }
            Page::Controls => {
                block(p, 0.13, 16.0, 0.73, 4.0, base());
                block(p, 0.13, 16.0, 0.35 + hover * 0.26, 4.0, tint);
                p.fill_path(
                    Path::circle(at(w * (0.48 + hover * 0.26), 18.0), 6.0 * k),
                    tint,
                );
                block(p, 0.14, 32.0, 0.31, 16.0, tint.with_alpha(0.40));
                block(p, 0.54, 32.0, 0.31, 16.0, base());
            }
            Page::TypeMotion => {
                let mut curve = Path::new();
                curve
                    .move_to(at(w * 0.12, 47.0))
                    .cubic_to(at(w * 0.37, 47.0), at(w * 0.39, 13.0), at(w * 0.64, 13.0))
                    .line_to(at(w * 0.86, 13.0));
                p.stroke_path(curve, 2.0 * k, tint);
                p.fill_path(
                    Path::circle(at(w * (0.64 + 0.22 * hover), 13.0), 4.0 * k),
                    tint,
                );
                block(p, 0.13, 51.0, 0.73, 1.0, tint.with_alpha(0.34));
            }
            Page::Windows => {
                block(p, 0.17, 10.0, 0.48, 34.0, tint.with_alpha(0.30));
                block(p, 0.33 + hover * 0.04, 19.0, 0.47, 34.0, base());
                block(
                    p,
                    0.38 + hover * 0.04,
                    24.0,
                    0.32,
                    3.0,
                    tint.with_alpha(0.56),
                );
            }
            Page::Home => {}
        }
    })
    .full()
}

fn performance(cx: Scope, monitor: Monitor) -> Element {
    let sample = cx.signal(monitor.sample());
    let initial = monitor.clone();
    cx.timeout(ms(230), move || sample.set(initial.sample()));
    let accent = tone(|p| p.accent_text);
    surface(row())
        .padding(13.0)
        .gap(16.0)
        .align(Align::Center)
        .child(
            column()
                .gap(4.0)
                .grow(1.0)
                .child(text("Process performance").font_weight(650))
                .child(muted("Measured on this device").font_size(11.0)),
        )
        .child(
            column()
                .gap(4.0)
                .min_width(132.0)
                .child(kicker("LAST FRAME"))
                .child(
                    row().height(26.0).align(Align::Baseline).child(
                        text_rx(move || {
                            sample.with(|reading| {
                                reading
                                    .frame_ms
                                    .map(|ms| format!("{ms:.2} ms"))
                                    .unwrap_or_else(|| "Not yet".into())
                            })
                        })
                        .font_size(20.0)
                        .font_weight(700)
                        .color_rx(accent),
                    ),
                ),
        )
        .child(
            column()
                .gap(4.0)
                .min_width(212.0)
                .child(kicker("APP'S OWN MEMORY"))
                .child(
                    row()
                        .height(26.0)
                        .gap(8.0)
                        .align(Align::Baseline)
                        .child(
                            text_rx(move || megabytes(sample.get().memory.own))
                                .font_size(20.0)
                                .font_weight(700)
                                .color_rx(accent)
                                .test_id("home-memory-own"),
                        )
                        .child(
                            text_rx(move || {
                                format!("{} in total", megabytes(sample.get().memory.total))
                            })
                            .font_size(11.0)
                            .color_rx(tone(|p| p.text_muted))
                            .test_id("home-memory-total"),
                        ),
                ),
        )
        .child(
            button("Sample now")
                .small()
                .test_id("home-sample")
                .on_click(move || sample.set(monitor.sample())),
        )
}

fn megabytes(bytes: Option<u64>) -> String {
    bytes
        .map(|bytes| format!("{:.1} MB", bytes as f64 / 1_048_576.0))
        .unwrap_or_else(|| "Unknown".into())
}
