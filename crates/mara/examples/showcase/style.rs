use mara::prelude::*;

#[derive(Clone, Copy)]
pub struct Settings {
    pub light: Signal<bool>,
    pub accent: Signal<usize>,
    pub radius: Signal<f32>,
    pub text_size: Signal<f32>,
    pub density: Signal<f32>,
    pub reduced: Signal<bool>,
}

pub const ACCENTS: [(&str, u32, u32); 4] = [
    ("Page color", 0x7ce4bc, 0x086647),
    ("Iris", 0xc3b3ff, 0x6149a7),
    ("Sky", 0x8bcfff, 0x145f91),
    ("Amber", 0xf6cb86, 0x835012),
];

impl Settings {
    pub fn new(cx: Scope, light: bool) -> Self {
        Self {
            light: cx.signal(light),
            accent: cx.signal(0),
            radius: cx.signal(8.0),
            text_size: cx.signal(13.0),
            density: cx.signal(1.0),
            reduced: cx.signal(false),
        }
    }

    pub fn follow(self, cx: Scope) -> Self {
        fn mirror<T: Clone + 'static>(source: Signal<T>, target: Signal<T>) {
            if let Some(value) = source.try_get() {
                target.set(value);
            }
        }

        let local = Self::new(cx, false);
        cx.effect(move || {
            mirror(self.light, local.light);
            mirror(self.accent, local.accent);
            mirror(self.radius, local.radius);
            mirror(self.text_size, local.text_size);
            mirror(self.density, local.density);
            mirror(self.reduced, local.reduced);
        });
        local
    }

    pub fn install(self, cx: Scope) -> Signal<Theme> {
        cx.provide_context(self);
        let theme = provide_theme(self.theme_for("home", None));
        cx.effect(move || {
            mara::ui::set_reduced_motion(if self.reduced.get() { Some(true) } else { None });
        });
        theme
    }

    pub fn theme_for(self, page: &str, artwork: Option<[u32; 2]>) -> Theme {
        let light = self.light.get();
        let mut theme = if light { Theme::light() } else { Theme::dark() };
        let p = &mut theme.colors;
        let (dark, bright) = if self.accent.get() == 0 {
            artwork.map(|[a, b]| (a, b)).unwrap_or(match page {
                "chat" => (0xffc653, 0x80550b),
                "visual-lab" => (0xd8b4fc, 0x704195),
                "dashboard" => (0x8dd6ef, 0x086486),
                "studio" => (0xa5bcfb, 0x384fa3),
                "controls" => (0xf9b1a3, 0x9e4034),
                "type-and-motion" => (0xf0cd91, 0x80511c),
                "windows" => (0x9edacc, 0x12675b),
                _ => (0x7ce4bc, 0x086647),
            })
        } else {
            let (_, a, b) = ACCENTS[self.accent.get()];
            (a, b)
        };
        let accent = Color::hex(if light { bright } else { dark });
        let Mood {
            canvas,
            surface,
            raised,
            sunken,
            ink,
            muted,
            line,
            hover,
        } = mood(page, light, artwork.map(|[_, base]| base));
        p.canvas = canvas;
        p.surface = surface;
        p.raised = raised;
        p.sunken = sunken;
        p.text = ink;
        p.text_secondary = muted;
        p.text_muted = p.text_secondary;
        p.border = line;
        p.hover = hover;
        p.active = p.hover.mix(p.text, 0.10);
        p.control = p.raised;
        p.control_hover = p.hover;
        p.control_active = p.active;
        p.accent = accent;
        p.accent_text = accent;
        p.accent_hover = accent.mix(p.text, 0.12);
        p.accent_active = accent.mix(p.canvas, 0.2);
        p.on_accent = if light {
            Color::WHITE
        } else {
            Color::hex(0x141318)
        };
        p.accent_subtle = p.raised.mix(accent, if light { 0.10 } else { 0.14 });
        p.focus_ring = accent;
        let radius = self.radius.get();
        theme.radius.sm = radius * 0.65;
        theme.radius.md = radius;
        theme.radius.lg = radius + 4.0;
        theme.radius.xl = radius + 8.0;
        let body = self.text_size.get();
        theme.text.caption = body - 2.0;
        theme.text.small = body - 1.0;
        theme.text.body = body;
        theme.text.title = body + 3.0;
        theme.text.heading = body + 9.0;
        theme.text.display = body + 20.0;
        let density = self.density.get();
        theme.control.sm = (28.0 * density).round().max(24.0);
        theme.control.md = (34.0 * density).round();
        theme.control.lg = (42.0 * density).round();
        theme.font = "Inter Variable".into();
        theme
    }
}

/// The neutral colors of one page in one theme. Every page keeps the same scale of grounds and
/// inks and gives it a hue of its own.
struct Mood {
    canvas: Color,
    surface: Color,
    raised: Color,
    sunken: Color,
    ink: Color,
    muted: Color,
    line: Color,
    hover: Color,
}

/// Canvas, surface, raised, sunken, ink, muted ink, line and hover.
fn mood(page: &str, light: bool, cover: Option<u32>) -> Mood {
    #[rustfmt::skip]
    let tones: [u32; 8] = match (page, light) {
        ("chat", false) => [0x202126, 0x191a1e, 0x2a2b31, 0x131417, 0xf0eff2, 0xa9a8b1, 0x34353a, 0x303137],
        ("chat", true) => [0xfaf9f8, 0xefeeee, 0xffffff, 0xe7e6e5, 0x2a292c, 0x56545a, 0xd7d5d8, 0xe1dfe2],
        ("visual-lab", false) => [0x1d1925, 0x17141e, 0x2a2334, 0x150f1a, 0xf4eff9, 0xc3b7cd, 0x40364a, 0x392d45],
        ("visual-lab", true) => [0xfaf7fd, 0xf2edf8, 0xffffff, 0xece4f5, 0x2b2036, 0x5d4f6e, 0xe0d5ec, 0xeae1f4],
        ("dashboard", false) => [0x111c25, 0x0d161e, 0x182733, 0x0a1219, 0xe4f0f7, 0x9db4c4, 0x25394a, 0x1f3140],
        ("dashboard", true) => [0xf4f9fc, 0xeaf3f8, 0xffffff, 0xe0edf4, 0x14293a, 0x466075, 0xcfdfea, 0xdcebf3],
        ("studio", false) => [0x181b24, 0x12151d, 0x222836, 0x0f1117, 0xe8ecf9, 0xaeb8d2, 0x353c50, 0x2a3244],
        ("studio", true) => [0xf8f9fd, 0xeff1fa, 0xffffff, 0xe6e9f6, 0x1f2442, 0x525a7d, 0xd6daee, 0xe4e7f6],
        ("controls", false) => [0x201a1c, 0x191416, 0x2c2326, 0x141012, 0xf6ecee, 0xc6b3b7, 0x44363a, 0x3a2d31],
        ("controls", true) => [0xfdf7f6, 0xf7edeb, 0xffffff, 0xf1e4e1, 0x3a2522, 0x6d524e, 0xe8d6d2, 0xf2e3df],
        ("type-and-motion", false) => [0x211c19, 0x191513, 0x2e2520, 0x151210, 0xf6ece2, 0xcab6a5, 0x483a30, 0x403128],
        ("type-and-motion", true) => [0xf8f2e7, 0xefe7da, 0xfffcf6, 0xe9decd, 0x3c2b21, 0x6a5343, 0xddd0bd, 0xeee0ca],
        ("windows", false) => [0x121a18, 0x0e1513, 0x1a2522, 0x0b110f, 0xe6f1ed, 0xa2bab3, 0x283934, 0x21302b],
        ("windows", true) => [0xf5faf8, 0xebf4f1, 0xffffff, 0xe1eee9, 0x16302a, 0x466158, 0xd1e3dd, 0xdfede8],
        ("music", false) => [0x161618, 0x101012, 0x222226, 0x0c0c0e, 0xf0eef0, 0xb6b3bb, 0x35353b, 0x2b2b31],
        ("music", true) => [0xf8f8f8, 0xefefef, 0xffffff, 0xe6e6e7, 0x222226, 0x505056, 0xd8d8da, 0xe4e4e6],
        (_, false) => [0x141a24, 0x10151e, 0x1c2432, 0x0c1018, 0xe8eef6, 0xa3b2c6, 0x2a3446, 0x243044],
        (_, true) => [0xf6f8fc, 0xedf1f8, 0xffffff, 0xe4e9f3, 0x1c2638, 0x4d5a72, 0xd5dceb, 0xe2e8f4],
    };
    let mut tones = tones.map(Color::hex);
    // The music page takes its grounds from the cover as well as its accent.
    if let Some(cover) = cover {
        let share = if light { 0.08 } else { 0.34 };
        for i in [0, 1, 2, 3, 6, 7] {
            tones[i] = tones[i].mix(Color::hex(cover), share);
        }
    }
    let [canvas, surface, raised, sunken, ink, muted, line, hover] = tones;
    Mood {
        canvas,
        surface,
        raised,
        sunken,
        ink,
        muted,
        line,
        hover,
    }
}

pub fn settings() -> Settings {
    use_context().expect("showcase settings")
}

pub fn tone(pick: fn(&mara::widgets::Palette) -> Color) -> impl Fn() -> Color + Copy {
    let theme = use_theme();
    move || theme.with(|t| pick(&t.colors))
}

pub fn muted(label: impl Into<SharedStr>) -> Element {
    text(label).color_rx(tone(|p| p.text_secondary))
}

pub fn kicker(label: impl Into<SharedStr>) -> Element {
    muted(label)
        .font_size_rx({
            let settings = settings();
            move || settings.text_size.get() - 2.0
        })
        .font_weight(650)
        .letter_spacing(1.0)
}

pub fn glyph(d: &'static str, size: f32, ink: impl Reactive<Color> + Clone) -> Element {
    row()
        .size(size)
        .shrink(0.0)
        .pointer_events(false)
        .child(dynamic(move |_| {
            svg_path(d)
                .view_box(0.0, 0.0, 24.0, 24.0)
                .size(size)
                .stroke(1.55, ink.get())
        }))
}

pub const CHAT: &str = "M4 5H20V17H10L5 21V17H4Z M8 10H16 M8 13H13";
pub const SEARCH: &str = "M15.5 15.5L21 21 M10.5 17A6.5 6.5 0 1 1 10.5 4 A6.5 6.5 0 1 1 10.5 17";
pub const SETTINGS: &str = "M4 7H20 M4 17H20 M8 4V10 M16 14V20";
pub const CLOSE: &str = "M6 6L18 18 M18 6L6 18";
pub const PLUS: &str = "M12 5V19 M5 12H19";
pub const PEOPLE: &str = "M4 20V18C4 13 16 13 16 18V20 M10 12A4 4 0 1 1 10 4A4 4 0 1 1 10 12 M17 5C22 5 22 12 17 12 M18 15C21 15 22 17 22 20";
pub const SEND: &str = "M3 4L21 12L3 20L7 12Z M7 12H20";
pub const SMILE: &str = "M12 21A9 9 0 1 1 12 3A9 9 0 1 1 12 21 M8 14Q12 19 16 14 M8 9V11 M16 9V11";
pub const HASH: &str = "M10 4L7 20 M17 4L14 20 M5 9H20 M4 15H19";
pub const PHONE: &str = "M3 15V11C6 6 18 6 21 11V15H16V12Q12 10 8 12V15Z";
pub const CHEVRON: &str = "M8 5L15 12L8 19";
pub const REPLY: &str = "M10 5L4 11L10 17 M4 11H15Q20 11 20 17";
pub const EDIT: &str = "M4 20L5 15L16 4L20 8L9 19Z M13 7L17 11";

pub fn action<R>(
    name: &'static str,
    icon: &'static str,
    run: impl FnMut() -> R + 'static,
) -> Element {
    let p = use_theme();
    let hover = Color::rgba8(111, 157, 145, 32);
    let active = Color::rgba8(111, 157, 145, 56);
    let focus = p.with_untracked(|t| t.colors.focus_ring);
    row()
        .size(32.0)
        .shrink(0.0)
        .center()
        .radius_rx(move || p.with(|t| t.radius.md))
        .cursor(CursorIcon::Pointer)
        .role(Role::Button)
        .aria_label(name)
        .focusable(true)
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(active))
        .focus_visible(move |s| s.shadow(p.with(|t| t.focus_ring(focus))))
        .on_click(run)
        .tooltip(mara::widgets::tooltip(name))
        .child(glyph(icon, 17.0, tone(|p| p.text_secondary)))
}

pub fn surface(element: Element) -> Element {
    let theme = use_theme();
    element
        .radius_rx(move || theme.with(|t| t.radius.lg))
        .bg_rx(tone(|p| p.raised))
        .border_rx({
            let color = tone(|p| p.border);
            move || (1.0, color())
        })
}

pub fn page_title(title: &'static str, description: &'static str) -> Element {
    column()
        .gap(6.0)
        .child(
            text(title)
                .font_size_rx({
                    let theme = use_theme();
                    move || theme.with(|t| t.text.display)
                })
                .font_weight(660)
                .letter_spacing(-1.0),
        )
        .child(muted(description))
}

pub fn page(id: &'static str) -> Element {
    column()
        .grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .padding((22.0, 24.0))
        .gap_rx({
            let settings = settings();
            move || (14.0 * settings.density.get()).round()
        })
        .overflow_y(Overflow::Scroll)
        // An opaque ground of its own lets a scroll copy the pixels instead of painting them.
        .bg_rx(tone(|p| p.canvas))
        .test_id(id)
}
