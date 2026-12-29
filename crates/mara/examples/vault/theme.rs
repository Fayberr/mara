//! Keywell theme: calm slate-and-cobalt identity built on top of `mara_widgets::Theme`.

use mara::prelude::*;

/// Builds the light Keywell theme.
pub fn light() -> Theme {
    let mut t = Theme::light();
    t.colors.canvas = Color::hex(0xf4f5f7);
    t.colors.surface = Color::hex(0xffffff);
    t.colors.raised = Color::hex(0xffffff);
    t.colors.sunken = Color::hex(0xe9ecf1);
    t.colors.control = Color::hex(0xffffff);
    t.colors.control_hover = Color::hex(0xf2f4f8);
    t.colors.control_active = Color::hex(0xe6e9ef);
    t.colors.text = Color::hex(0x141923);
    t.colors.text_secondary = Color::hex(0x475061);
    t.colors.text_muted = Color::hex(0x525a6a);
    t.colors.accent = Color::hex(0x1d5b96);
    t.colors.accent_hover = Color::hex(0x174d80);
    t.colors.accent_active = Color::hex(0x123e68);
    t.colors.accent_text = Color::hex(0x195085);
    t.colors.accent_subtle = Color::rgba8(29, 91, 150, 26);
    // Opaque cobalt hue with >= 9:1 against its white companion band.
    t.colors.focus_ring = Color::hex(0x154471);
    t.colors.selection = Color::rgba8(29, 91, 150, 68);
    t.colors.selection_text = Color::hex(0x0f172a);
    t.colors.border = Color::rgba8(20, 25, 35, 22);
    t.colors.border_strong = Color::rgba8(20, 25, 35, 42);
    t.colors.border_control = Color::hex(0x757d8a);
    t.colors.shadow = Color::rgba8(15, 23, 42, 18);
    t.radius.md = 8.0;
    t.radius.lg = 11.0;
    t.radius.xl = 16.0;
    t
}

/// Builds the dark Keywell theme.
pub fn dark() -> Theme {
    let mut t = Theme::dark();
    t.colors.canvas = Color::hex(0x12151b);
    t.colors.surface = Color::hex(0x191d25);
    t.colors.raised = Color::hex(0x212630);
    t.colors.sunken = Color::hex(0x0e1116);
    t.colors.control = Color::hex(0x232833);
    t.colors.control_hover = Color::hex(0x2b313e);
    t.colors.control_active = Color::hex(0x323948);
    t.colors.text = Color::hex(0xe8ecf3);
    t.colors.text_secondary = Color::hex(0xb0b7c4);
    t.colors.text_muted = Color::hex(0x9aa2b2);
    t.colors.accent = Color::hex(0x2f6fae);
    t.colors.accent_hover = Color::hex(0x3878b8);
    t.colors.accent_active = Color::hex(0x265c92);
    t.colors.accent_text = Color::hex(0x80baf5);
    t.colors.accent_subtle = Color::rgba8(71, 138, 208, 40);
    // Opaque cobalt hue with >= 9:1 against its black companion band.
    t.colors.focus_ring = Color::hex(0x85bdf7);
    t.colors.selection = Color::rgba8(58, 126, 196, 120);
    t.colors.selection_text = Color::hex(0xf8fafc);
    t.colors.border = Color::rgba8(255, 255, 255, 20);
    t.colors.border_strong = Color::rgba8(255, 255, 255, 38);
    t.colors.border_control = Color::hex(0x6d7584);
    t.colors.shadow = Color::rgba8(0, 0, 0, 100);
    t.radius.md = 8.0;
    t.radius.lg = 11.0;
    t.radius.xl = 16.0;
    t
}

/// Colors for password character classes (digits vs symbols).
pub fn digit_color(theme: &Theme) -> Color {
    if theme.dark {
        Color::hex(0x6ec5ff)
    } else {
        Color::hex(0x0d5d9c)
    }
}

pub fn symbol_color(theme: &Theme) -> Color {
    if theme.dark {
        Color::hex(0xf4a261)
    } else {
        Color::hex(0xb44b0e)
    }
}

pub fn warning_color(theme: &Theme) -> Color {
    if theme.dark {
        Color::hex(0xeab308)
    } else {
        Color::hex(0xa16207)
    }
}

pub fn badge_colors(theme: &Theme, hue: f32) -> (Color, Color) {
    if theme.dark {
        (
            Color::oklch(0.36, 0.085, hue),
            Color::oklch(0.93, 0.035, hue),
        )
    } else {
        (
            Color::oklch(0.91, 0.048, hue),
            Color::oklch(0.35, 0.095, hue),
        )
    }
}

pub fn mono_font() -> &'static str {
    "JetBrains Mono, ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color, b: Color) -> f32 {
        let lum = |c: Color| {
            let ch = |v: f32| {
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
        };
        let (hi, lo) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn focus_ring_bands_meet_nine_to_one_contrast() {
        for (name, t) in [("light", light()), ("dark", dark())] {
            let [inner, outer] = t.focus_ring(t.colors.focus_ring);
            let ratio = contrast(inner.color, outer.color);
            assert!(
                ratio >= 9.0,
                "vault {name} focus ring band contrast {ratio:.2} < 9.0"
            );
        }
    }
}
