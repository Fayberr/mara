//! A theme around a color or a text size that the user picked, not a designer: whatever comes
//! in, what comes out can be read.

use crate::theme::{BLACK, Palette, Theme, WHITE, companion, contrast, line_growth};
use mara_types::Color;

/// `top` painted over the opaque `below`.
fn over(top: Color, below: Color) -> Color {
    below.mix(top.with_alpha(1.0), top.a)
}

/// The closest color to `color`, on the way to `end`, for which `fits` holds.
fn toward(color: Color, end: Color, fits: impl Fn(Color) -> bool) -> Color {
    (0..=50)
        .map(|step| color.mix(end, step as f32 / 50.0))
        .find(|&c| fits(c))
        .unwrap_or(end)
}

impl Palette {
    fn take_accent(&mut self, color: Color, dark: bool) {
        // Away from the surfaces: lighter on dark ones, darker on light ones.
        let end = if dark { WHITE } else { BLACK };
        let surfaces = [self.canvas, self.surface, self.raised];

        let fill = toward(color.with_alpha(1.0), end, |c| {
            surfaces.iter().all(|&s| contrast(c, s) >= 3.0)
        });
        let on = if contrast(WHITE, fill) >= 4.5 {
            WHITE
        } else {
            BLACK
        };
        // White and black meet just below 4.5 in the middle grays.
        let away = if on == WHITE {
            Color::BLACK
        } else {
            Color::WHITE
        };
        let fill = toward(fill, away, |c| contrast(on, c) >= 4.5);
        // States move away from the text, which keeps it readable. At the end of the range there
        // is nowhere to go, but contrast to spare.
        let step = if contrast(on, fill) > 13.0 { on } else { away };
        self.accent = fill;
        self.accent_hover = fill.mix(step, 0.1);
        self.accent_active = fill.mix(step, 0.2);
        self.on_accent = on;

        self.accent_subtle = fill.with_alpha(if dark { 0.15 } else { 0.1 });
        let mut behind = vec![self.sunken, self.control, self.control_hover];
        behind.push(self.control_active);
        for surface in surfaces {
            behind.extend([
                surface,
                over(self.hover, surface),
                over(self.active, surface),
                over(self.accent_subtle, surface),
            ]);
        }
        self.accent_text = toward(fill, end, |c| behind.iter().all(|&b| contrast(c, b) >= 4.5));

        self.focus_ring = toward(fill, end, |c| contrast(c, companion(c)) >= 9.0);

        self.take_selection(fill, if dark { Color::BLACK } else { Color::WHITE });
    }

    /// As strong as it has to be to show, and never so strong that no single color reads on it.
    fn take_selection(&mut self, fill: Color, quiet: Color) {
        let surfaces = [
            self.canvas,
            self.surface,
            self.raised,
            over(self.hover, self.surface),
        ];
        let texts = [self.text, WHITE, BLACK];
        for shift in 0..10 {
            let fill = fill.mix(quiet, shift as f32 / 10.0);
            for strength in 6..=16 {
                let selection = fill.with_alpha(strength as f32 / 20.0);
                let selected = surfaces.map(|s| over(selection, s));
                if !(0..surfaces.len()).all(|i| contrast(selected[i], surfaces[i]) >= 1.25) {
                    continue;
                }
                let reads = |text: &Color| selected.iter().all(|&s| contrast(*text, s) >= 4.5);
                if let Some(text) = texts.into_iter().find(reads) {
                    self.selection = selection;
                    self.selection_text = text;
                    return;
                }
            }
        }
        // Surfaces too unlike each other for one selection: the theme keeps its own.
    }
}

impl Theme {
    /// This theme with another accent color, such as the one of the system. Buttons, links,
    /// badges, the focus ring and the selection get shades of it that can be read on the
    /// surfaces of this theme, so a color that is too pale or too dark for them is shifted.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{accent_color, prelude::*};
    /// use mara_widgets::{Theme, button, themed};
    ///
    /// fn app(cx: Scope) -> Element {
    ///     let theme = cx.signal(Theme::light());
    ///     cx.effect(move || {
    ///         let base = Theme::light();
    ///         theme.set(match accent_color() {
    ///             Some(color) => base.with_accent(color),
    ///             None => base,
    ///         });
    ///     });
    ///     themed(theme, |_| button("Save").primary())
    /// }
    /// ```
    pub fn with_accent(mut self, color: Color) -> Self {
        self.colors.take_accent(color, self.dark);
        self
    }

    /// This theme with all text sizes multiplied, such as by the text size of the system.
    /// Controls become as much higher as their text, so that it still fits. Checkboxes, radio
    /// buttons, switches, sliders and icons grow with it, and stay as they are beside smaller text.
    ///
    /// ```
    /// use mara_widgets::Theme;
    /// let (normal, large) = (Theme::light(), Theme::light().with_text_scale(1.5));
    /// assert_eq!(large.text.title, normal.text.title * 1.5);
    /// assert!(large.control.md > normal.control.md);
    /// ```
    pub fn with_text_scale(mut self, scale: f32) -> Self {
        if !scale.is_finite() || scale <= 0.0 {
            return self;
        }
        let text = &mut self.text;
        let more = line_growth(text.body, scale);
        for size in [
            &mut text.caption,
            &mut text.small,
            &mut text.body,
            &mut text.title,
            &mut text.heading,
            &mut text.display,
        ] {
            *size *= scale;
        }
        let control = &mut self.control;
        for height in [&mut control.sm, &mut control.md, &mut control.lg] {
            *height += more;
        }
        // Small text still needs marks that can be hit.
        self.symbols *= scale.max(1.0);
        self
    }
}
