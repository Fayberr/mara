//! The look: warm paper and ink, one accent the user picks, squircle corners.
//!
//! Views take their colors from [`Pal`] through [`Look`], so a change of theme,
//! accent or density restyles everything in place.

use mara::prelude::*;
use mara::widgets::use_theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Accent {
    #[default]
    Clay,
    Harbour,
    Moss,
    Plum,
    Lagoon,
}

impl Accent {
    pub const ALL: [Accent; 5] = [
        Accent::Clay,
        Accent::Harbour,
        Accent::Moss,
        Accent::Plum,
        Accent::Lagoon,
    ];

    pub fn name(self) -> &'static str {
        ["Clay", "Harbour", "Moss", "Plum", "Lagoon"][self as usize]
    }

    /// The accent on light and on dark surfaces.
    pub fn colors(self) -> (Color, Color) {
        let (light, dark) = [
            (0x9c4526, 0xe8956f),
            (0x2b568f, 0x93b8ee),
            (0x46672a, 0xa9cd80),
            (0x763873, 0xd99cd5),
            (0x17635f, 0x72cbc4),
        ][self as usize];
        (Color::hex(light), Color::hex(dark))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Density {
    #[default]
    Cozy,
    Compact,
}

/// Every color of the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pal {
    pub dark: bool,
    pub density: Density,
    pub rail: Color,
    pub side: Color,
    pub paper: Color,
    pub raised: Color,
    pub ink: Color,
    pub soft: Color,
    pub muted: Color,
    pub line: Color,
    pub edge: Color,
    pub hover: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub wash: Color,
    pub mention: Color,
    pub code: Color,
    pub danger: Color,
    pub ok: Color,
    pub warn: Color,
}

impl Pal {
    /// With `contrast`, for the system's high contrast mode, text and lines
    /// are as strong as the surface allows.
    pub fn new(dark: bool, contrast: bool, accent: Accent, density: Density) -> Pal {
        let (light_accent, dark_accent) = accent.colors();
        let accent = if dark { dark_accent } else { light_accent };
        let hex = |light: u32, night: u32| Color::hex(if dark { night } else { light });
        let ink = hex(0x22201d, 0xece8e1);
        let pal = Pal {
            dark,
            density,
            rail: hex(0xe7e2d8, 0x131211),
            side: hex(0xf2efe8, 0x1a1917),
            paper: hex(0xfcfbf8, 0x211f1d),
            raised: hex(0xffffff, 0x2b2926),
            ink,
            soft: hex(0x46423c, 0xc9c3b9),
            muted: hex(0x656058, 0xa8a298),
            line: hex(0xe3ded4, 0x34312d),
            edge: hex(0x87817a, 0x78736b),
            hover: ink.with_alpha(if dark { 0.06 } else { 0.05 }),
            accent,
            on_accent: hex(0xffffff, 0x1f1109),
            wash: accent.with_alpha(if dark { 0.17 } else { 0.11 }),
            mention: accent.with_alpha(if dark { 0.13 } else { 0.08 }),
            code: hex(0xf1ede5, 0x191816),
            danger: hex(0xb0261e, 0xff9d92),
            ok: hex(0x2c7a45, 0x6fcf8c),
            warn: hex(0x94650b, 0xe6b457),
        };
        if contrast { pal.strengthened() } else { pal }
    }

    fn strengthened(self) -> Pal {
        let dark = self.dark;
        let hex = |light: u32, night: u32| Color::hex(if dark { night } else { light });
        let ink = hex(0x000000, 0xffffff);
        let accent = self.accent.mix(ink, 0.3);
        Pal {
            rail: hex(0xf2efe8, 0x000000),
            side: hex(0xffffff, 0x000000),
            paper: hex(0xffffff, 0x000000),
            raised: hex(0xffffff, 0x111111),
            ink,
            soft: ink,
            muted: hex(0x24211d, 0xe6e2da),
            line: hex(0x55504a, 0x9a948a),
            edge: ink,
            hover: ink.with_alpha(0.14),
            accent,
            on_accent: hex(0xffffff, 0x000000),
            wash: accent.with_alpha(0.2),
            mention: accent.with_alpha(0.14),
            code: hex(0xf4f1ea, 0x161616),
            danger: hex(0x8a0f08, 0xffbdb5),
            ok: hex(0x14542a, 0x9be8b4),
            warn: hex(0x634200, 0xffd27a),
            ..self
        }
    }

    /// Message text size and the room around a message.
    pub fn body_size(&self) -> f32 {
        match self.density {
            Density::Cozy => 14.0,
            Density::Compact => 13.0,
        }
    }

    pub fn avatar(&self) -> f32 {
        match self.density {
            Density::Cozy => 36.0,
            Density::Compact => 28.0,
        }
    }

    /// The widget theme that matches.
    pub fn theme(&self) -> Theme {
        let mut t = if self.dark {
            Theme::dark()
        } else {
            Theme::light()
        };
        let c = &mut t.colors;
        c.canvas = self.paper;
        c.surface = self.raised;
        c.raised = self.raised;
        c.sunken = self.side;
        c.control = self.raised;
        c.control_hover = self.side;
        c.control_active = self.rail;
        c.hover = self.hover;
        c.active = self.ink.with_alpha(0.1);
        c.border = self.line;
        c.border_strong = self.line;
        c.border_control = self.edge;
        c.text = self.ink;
        c.text_secondary = self.soft;
        c.text_muted = self.muted;
        c.accent = self.accent;
        c.accent_hover = self.accent.mix(self.ink, 0.12);
        c.accent_active = self.accent.mix(self.ink, 0.22);
        c.on_accent = self.on_accent;
        c.accent_text = self.accent;
        c.accent_subtle = self.wash;
        c.focus_ring = self.accent.with_alpha(0.55);
        c.danger_text = self.danger;
        t.radius.sm = 6.0;
        t.radius.md = 9.0;
        t.radius.lg = 12.0;
        t.radius.xl = 16.0;
        t.font = SharedStr::from_static("Inter Variable, Noto Color Emoji, sans-serif");
        t.text.body = self.body_size();
        t
    }
}

/// The palette as a signal, with short ways to use it.
#[derive(Clone, Copy)]
pub struct Look(pub Signal<Pal>);

impl Look {
    pub fn get(self) -> Pal {
        self.0.get()
    }

    /// A reactive color taken from the palette.
    pub fn c(self, pick: fn(&Pal) -> Color) -> impl Fn() -> Color + Clone + 'static {
        move || self.0.with(pick)
    }
}

/// Shorthands for the palette on any element or widget.
pub trait Tint: Styled {
    fn fg(self, look: Look, pick: fn(&Pal) -> Color) -> Self {
        self.color_rx(look.c(pick))
    }

    fn fill_with(self, look: Look, pick: fn(&Pal) -> Color) -> Self {
        let color = look.c(pick);
        self.bg_rx(color)
    }

    fn outline(self, look: Look, pick: fn(&Pal) -> Color) -> Self {
        let color = look.c(pick);
        self.border_width(1.0).border_color_rx(color)
    }

    /// The framework's two-tone keyboard ring, around the element. For what a
    /// single band of the accent cannot mark: pictures, filled and outlined
    /// controls.
    fn ring(self) -> Self
    where
        Self: Interactive,
    {
        let theme = use_theme();
        self.focus_visible(move |s| {
            s.shadow_rx(move || theme.with(|t| t.focus_ring(t.colors.focus_ring)))
        })
    }

    /// Washes the element while the pointer is over it or it has keyboard focus.
    fn highlights(self, look: Look) -> Self
    where
        Self: Interactive,
    {
        self.hover(move |s| s.bg_rx(look.c(|p| p.hover)))
            .focus_visible(move |s| {
                s.bg_rx(look.c(|p| p.hover))
                    .border(2.0, look.0.with_untracked(|p| p.accent))
            })
    }
}

impl<T: Styled> Tint for T {}
