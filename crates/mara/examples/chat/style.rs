use mara::prelude::*;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Colors {
    pub paper: Color,
    pub sidebar: Color,
    pub card: Color,
    pub ink: Color,
    pub muted: Color,
    pub line: Color,
    pub accent: Color,
    pub wash: Color,
    pub hover: Color,
    pub selection: Color,
    pub selection_text: Color,
}

pub fn colors(dark: bool) -> Colors {
    let values = if dark {
        [
            0x182221, 0x1e2b29, 0x222f2d, 0xe9f0e9, 0xa2b4ad, 0x364642, 0x9de0c2, 0x2b4940,
            0x253532,
        ]
    } else {
        [
            0xfcfbf7, 0xf1f2eb, 0xffffff, 0x203330, 0x4c625a, 0xdde3da, 0x235c49, 0xdcece0,
            0xecf1e8,
        ]
    };
    let [paper, sidebar, card, ink, muted, line, accent, wash, hover] = values.map(Color::hex);
    let (selection, selection_text) = if dark {
        (Color::rgba8(0x2f, 0x6f, 0xd6, 128), Color::hex(0xf8fafc))
    } else {
        (Color::rgba8(0x25, 0x63, 0xeb, 76), Color::hex(0x111827))
    };
    Colors {
        paper,
        sidebar,
        card,
        ink,
        muted,
        line,
        accent,
        wash,
        hover,
        selection,
        selection_text,
    }
}

pub fn tokens(dark: bool) -> Theme {
    let p = colors(dark);
    let mut t = if dark { Theme::dark() } else { Theme::light() };
    t.colors.canvas = p.paper;
    t.colors.surface = p.card;
    t.colors.raised = p.card;
    t.colors.sunken = p.sidebar;
    t.colors.control = p.card;
    t.colors.control_hover = p.hover;
    t.colors.control_active = p.wash;
    t.colors.hover = p.hover;
    t.colors.active = p.wash;
    t.colors.border = p.line;
    t.colors.border_strong = p.line;
    t.colors.text = p.ink;
    t.colors.text_secondary = p.muted;
    t.colors.text_muted = p.muted;
    t.colors.accent = p.accent;
    t.colors.accent_text = p.accent;
    t.colors.accent_subtle = p.wash;
    // Opaque emerald hue with >= 9:1 against its white/black companion band
    // so the two-tone focus ring keeps >= 3:1 contrast on any background.
    t.colors.focus_ring = if dark { p.accent } else { Color::hex(0x1a4839) };
    t.colors.selection = p.selection;
    t.colors.selection_text = p.selection_text;
    t.colors.border_control = if dark {
        Color::hex(0x6e857e)
    } else {
        Color::hex(0x697d76)
    };
    t.colors.danger = if dark {
        Color::hex(0xf08c84)
    } else {
        Color::hex(0xc43c3c)
    };
    t.colors.danger_text = if dark {
        Color::hex(0xf5a6a0)
    } else {
        Color::hex(0xa82e2e)
    };
    t.colors.on_accent = if dark {
        Color::hex(0x19322a)
    } else {
        Color::WHITE
    };
    t
}

pub const COMPASS: &str = "M 10 2 L 17 10 L 10 18 L 3 10 Z M 10 2 L 12 10 L 10 18 M 3 10 L 17 10";
pub const HORIZON: &str = "M 2 14 L 7 6 L 10 10 L 13 4 L 18 14 Z M 2 17 L 18 17";
pub const BOOK: &str =
    "M 3 4 L 8 4 L 10 6 L 12 4 L 17 4 L 17 15 L 12 15 L 10 17 L 8 15 L 3 15 Z M 10 6 L 10 17";
pub const HASH: &str = "M 8 3 L 6 17 M 14 3 L 12 17 M 4 8 L 17 8 M 3 13 L 16 13";
pub const PANEL: &str = "M 2 4 L 18 4 L 18 16 L 2 16 Z M 7 4 L 7 16";
pub const PEOPLE_ICON: &str = "M 4 16 C 4 12 15 12 15 16 M 13 7 A 3 3 0 1 1 7 7 A 3 3 0 1 1 13 7 M 16 5 C 19 6 19 9 16 10 M 16 13 C 18 13 19 15 19 16";
pub const MOON: &str = "M 11 2 C 4 2 1 9 5 15 C 9 20 17 18 18 12 C 12 15 7 9 11 2 Z";
pub const SUN: &str = "M 13.5 10 A 3.5 3.5 0 1 1 6.5 10 A 3.5 3.5 0 1 1 13.5 10 M 10 2 L 10 4 M 10 16 L 10 18 M 2 10 L 4 10 M 16 10 L 18 10 M 4.3 4.3 L 5.7 5.7 M 14.3 14.3 L 15.7 15.7 M 15.7 4.3 L 14.3 5.7 M 5.7 14.3 L 4.3 15.7";
pub const SEND: &str = "M 3 9 L 17 3 L 13 17 L 9 11 Z M 9 11 L 17 3";
pub const REPLY: &str = "M 9 4 L 3 9 L 9 14 M 3 9 L 12 9 Q 17 9 17 15";
pub const REACT: &str = "M 10 2.8 L 12 8 L 17.2 10 L 12 12 L 10 17.2 L 8 12 L 2.8 10 L 8 8 Z";
pub const DOWN: &str = "M 10 3 L 10 16 M 5 11 L 10 16 L 15 11";
pub const CROSS: &str = "M 5 5 L 15 15 M 15 5 L 5 15";

pub fn icon(data: &str, tint: impl Fn() -> Color + 'static) -> Element {
    let path = Arc::new(Path::from_svg(data).expect("built-in icon path"));
    canvas(move |p, _| p.stroke_path(path.clone(), 1.65, tint()))
        .size(20.0)
        .shrink(0.0)
        .pointer_events(false)
}

pub fn theme_button(dark: Signal<bool>) -> Element {
    let moon = Arc::new(Path::from_svg(MOON).expect("built-in icon path"));
    let sun = Arc::new(Path::from_svg(SUN).expect("built-in icon path"));
    row()
        .size(34.0)
        .shrink(0.0)
        .radius(8.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .hover(move |s| s.bg_rx(move || colors(dark.get()).wash))
        .focus_visible(move |s| s.bg_rx(move || colors(dark.get()).wash))
        .cursor(CursorIcon::Pointer)
        .role(Role::Button)
        .aria_label_rx(move || {
            if dark.get() {
                "Switch to light theme"
            } else {
                "Switch to dark theme"
            }
        })
        .test_id("Switch theme")
        .on_click(move || dark.update(|on| *on = !*on))
        .child(
            canvas(move |p, _| {
                let path = if dark.get() {
                    sun.clone()
                } else {
                    moon.clone()
                };
                p.stroke_path(path, 1.65, colors(dark.get()).accent);
            })
            .size(20.0)
            .shrink(0.0)
            .pointer_events(false),
        )
}

pub fn action(
    dark: Signal<bool>,
    label: &'static str,
    glyph: &'static str,
    run: impl FnMut() + 'static,
) -> Element {
    row()
        .size(34.0)
        .shrink(0.0)
        .radius(8.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .hover(move |s| s.bg_rx(move || colors(dark.get()).wash))
        .focus_visible(move |s| s.bg_rx(move || colors(dark.get()).wash))
        .cursor(CursorIcon::Pointer)
        .role(Role::Button)
        .aria_label(label)
        .test_id(label)
        .on_click(run)
        .child(icon(glyph, move || colors(dark.get()).accent))
}

pub fn label_small(text_value: &'static str, dark: Signal<bool>) -> Element {
    text(text_value)
        .font_size(11.0)
        .font_weight(650)
        .letter_spacing(1.0)
        .color_rx(move || colors(dark.get()).muted)
}
