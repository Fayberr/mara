use mara::prelude::*;
use mara::scene::Path;

use crate::style::*;

#[derive(Clone, Copy)]
pub struct TypeMotion {
    spread: Signal<f32>,
    aligned: Signal<bool>,
    replay: Signal<u32>,
}

impl TypeMotion {
    pub fn new(cx: Scope) -> Self {
        Self {
            spread: cx.signal(0.0),
            aligned: cx.signal(false),
            replay: cx.signal(0),
        }
    }
}

pub fn view(state: TypeMotion, toasts: Toasts) -> Element {
    page("type-motion-scroll")
        .child(page_title(
            "Type & Motion",
            "A specimen book for rhythm, language and movement.",
        ))
        .child(
            grid()
                .grid_columns([fr(1.0), fr(1.0)])
                .gap(12.0)
                .child(specimen(state, toasts))
                .child(languages()),
        )
        .child(
            grid()
                .grid_columns([fr(1.0), fr(1.0)])
                .gap(12.0)
                .child(timing(state))
                .child(choreography(state)),
        )
        .child(ladder())
}

/// One sentence down the scale of sizes and weights the app uses.
fn ladder() -> Element {
    const STEPS: [(&str, f32, u16); 3] = [
        ("Display", 32.0, 700),
        ("Heading", 22.0, 650),
        ("Body", 15.0, 450),
    ];
    surface(column())
        .grow(1.0)
        .shrink(0.0)
        .padding((12.0, 16.0))
        .gap(4.0)
        .justify(Justify::SpaceBetween)
        .selectable()
        .child(kicker("TYPE SCALE"))
        .children(STEPS.map(|(name, size, weight)| {
            row()
                .gap(12.0)
                .align(Align::Baseline)
                .child(muted(name).width(62.0).shrink(0.0).font_size(11.0))
                .child(
                    text("The tide turns at a quarter past eight.")
                        .font_size(size)
                        .font_weight(weight)
                        .min_width(0.0)
                        .ellipsis(true)
                        .grow(1.0),
                )
                .child(
                    muted(format!("{size:.0} px · {weight}"))
                        .shrink(0.0)
                        .font_family("JetBrains Mono")
                        .font_size(10.0),
                )
        }))
}

fn specimen(state: TypeMotion, toasts: Toasts) -> Element {
    let c = tone(|p| p.accent_text);
    let s = settings();
    surface(column())
        .padding(16.0)
        .gap(12.0)
        .min_width(0.0)
        .child(kicker("TYPE SPECIMEN"))
        .child(
            column()
                .selectable()
                .gap(9.0)
                .child(
                    text("Water & light")
                        .font_size_rx(move || s.text_size.get() + 28.0)
                        .font_weight(690)
                        .letter_spacing_rx(state.spread)
                        .line_height(1.15),
                )
                .child(
                    text("Notes on coastal observation")
                        .font_size(18.0)
                        .font_weight(580),
                )
                .child(dynamic(move |_| {
                    rich_text([
                        span("The field guide records "),
                        span("small changes").bold(),
                        span(" in "),
                        span("water, light and weather").italic(),
                        span(". Look through the "),
                        span("specimen notes").link(1).underline().color(c()),
                        span(" for details about the instruments."),
                    ])
                    .line_height(1.45)
                    .on_link(move |_| {
                        toasts.show(toast("Specimen notes").description(
                            "Inter Variable, JetBrains Mono and Noto Sans carry this spread.",
                        ))
                    })
                }))
                .child(
                    muted("OBS-000042  /  08:15:26 UTC  /  +1.24 m")
                        .font_family("JetBrains Mono")
                        .font_size(11.0)
                        .letter_spacing(0.5),
                ),
        )
        .child(
            row()
                .align(Align::Center)
                .gap(10.0)
                .child(muted("Letter spacing").font_size(11.0))
                .child(
                    slider(state.spread)
                        .range(-1.0, 3.0)
                        .step(0.1)
                        .grow(1.0)
                        .aria_label("Letter spacing")
                        .test_id("letter-spacing"),
                ),
        )
}

fn languages() -> Element {
    surface(column())
        .padding(16.0)
        .gap(11.0)
        .min_width(0.0)
        .selectable()
        .child(kicker("READING DIRECTIONS"))
        .child(language(
            "ENGLISH",
            "The harbor turns silver before the rain.",
            "Inter Variable",
            TextAlign::Left,
        ))
        .child(language(
            "العربية",
            "تلتقي المياه بالضوء عند المرفأ",
            "Noto Sans Arabic",
            TextAlign::Right,
        ))
        .child(language(
            "עברית",
            "האור נשאר על פני המים",
            "Noto Sans Hebrew",
            TextAlign::Right,
        ))
        .child(language(
            "ESPAÑOL",
            "La brújula volvió a marcar el norte.",
            "Inter Variable",
            TextAlign::Left,
        ))
}

fn language(
    label: &'static str,
    phrase: &'static str,
    font: &'static str,
    align: TextAlign,
) -> Element {
    column()
        .gap(2.0)
        .child(kicker(label).font_family(font).text_align(align))
        .child(
            text(phrase)
                .font_family(font)
                .font_size(15.0)
                .text_align(align)
                .line_height(1.4),
        )
}

fn timing(state: TypeMotion) -> Element {
    let target = move || if state.aligned.get() { 1.0 } else { 0.0 };
    let spring = animated(target, Spring::new(220.0, 17.0));
    let ease = animated(target, (ms(480), Ease::OUT));
    let linear = animated(target, (ms(480), Ease::LINEAR));
    surface(column())
        .padding(16.0)
        .gap(13.0)
        .min_width(0.0)
        .child(
            row()
                .align(Align::Center)
                .gap(8.0)
                .child(text("Motion curves").font_weight(650).grow(1.0))
                .child(
                    button("Compare")
                        .primary()
                        .small()
                        .test_id("motion-compare")
                        .on_click(move || state.aligned.update(|v| *v = !*v)),
                ),
        )
        .child(rail("Spring", spring, tone(|p| p.accent_text)))
        .child(rail("Ease out", ease, || Color::hex(0x9a8bdf)))
        .child(rail("Linear", linear, || Color::hex(0xcc9d5b)))
        .child(
            text_rx(move || {
                if state.aligned.get() {
                    "Target · right"
                } else {
                    "Target · left"
                }
            })
            .font_size(11.0)
            .color_rx(tone(|p| p.text_muted)),
        )
}

fn rail(label: &'static str, progress: Animated<f32>, tint: impl Reactive<Color>) -> Element {
    row()
        .height(26.0)
        .gap(10.0)
        .align(Align::Center)
        .child(muted(label).width(62.0))
        .child(
            stack()
                .height(26.0)
                .grow(1.0)
                .child(
                    row()
                        .absolute()
                        .left(0.0)
                        .right(0.0)
                        .top(12.0)
                        .height(2.0)
                        .bg_rx(tone(|p| p.border)),
                )
                .child(
                    row()
                        .absolute()
                        .left_rx(move || pct(progress.get().clamp(0.0, 1.07) * 90.0))
                        .top(4.0)
                        .size(18.0)
                        .radius_rx(settings().radius)
                        .bg_rx(tint),
                ),
        )
}

fn choreography(state: TypeMotion) -> Element {
    surface(column())
        .padding(16.0)
        .gap(10.0)
        .min_width(0.0)
        .child(
            row()
                .align(Align::Center)
                .gap(8.0)
                .child(text("Harbor lights").font_weight(650).grow(1.0))
                .child(
                    button("Replay")
                        .secondary()
                        .small()
                        .test_id("motion-replay")
                        .on_click(move || state.replay.update(|n| *n += 1)),
                ),
        )
        .child(dynamic(move |_| {
            let _replay = state.replay.get();
            let phase = Keyframes::new(ms(620), [(0.0, 0.0), (1.0, 1.0)])
                .ease(Ease::OUT)
                .play();
            let ink = tone(|p| p.accent_text);
            let bg = tone(|p| p.sunken);
            let water = canvas(move |p, size| {
                let t = phase.get();
                let (w, h) = (size.width, size.height);
                let salt = Color::hex(0xf8d49c);
                p.fill_rounded(
                    Rect::new(0.0, 0.0, w.round(), h),
                    8.0,
                    linear_gradient(155.0, [bg(), Color::hex(0x2a455b)]),
                );
                let mut bank = Path::new();
                bank.move_to(Point::new(0.0, h * 0.65))
                    .quad_to(
                        Point::new(w * 0.27, h * 0.54),
                        Point::new(w * 0.44, h * 0.70),
                    )
                    .quad_to(Point::new(w * 0.68, h * 0.96), Point::new(w, h * 0.62))
                    .line_to(Point::new(w, h))
                    .line_to(Point::new(0.0, h))
                    .close();
                p.fill_path(bank, Color::hex(0x152832).with_alpha(0.78));
                for (i, center) in [0.20, 0.36, 0.50, 0.64, 0.80].into_iter().enumerate() {
                    let rise = (t * 1.6 - i as f32 * 0.14).clamp(0.0, 1.0);
                    let x = w * center;
                    let y = h * 0.61 - (20.0 + ((i * 13) % 17) as f32) * rise;
                    let radius = 4.0 + rise * 3.0;
                    p.fill_path(
                        Path::circle(Point::new(x, y), radius * 2.5),
                        ink().with_alpha(rise * 0.12),
                    );
                    p.fill_path(
                        Path::circle(Point::new(x, y), radius),
                        salt.with_alpha(rise),
                    );
                    let a = (x - 3.0).round();
                    let b = (y + radius + 5.0).round();
                    p.fill_rounded(
                        Rect::new(a, b, 6.0, (13.0 * rise).round()),
                        3.0,
                        salt.with_alpha(rise * 0.4),
                    );
                }
            })
            .height(128.0)
            .width(pct(100.0));
            row()
                .radius(8.0)
                .overflow(Overflow::Hidden)
                .child(water)
                .test_id("motion-scene")
        }))
}

pub const ARABIC: &[u8] =
    include_bytes!("../../../../assets/test-fonts/NotoSansArabic-Regular.ttf");
pub const HEBREW: &[u8] =
    include_bytes!("../../../../assets/test-fonts/NotoSansHebrew-Regular.ttf");
