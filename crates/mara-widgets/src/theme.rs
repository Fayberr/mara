//! Design tokens, and how widgets get them: a [`Theme`] behind a signal in the
//! context, so that switching it restyles everything in place.

use mara_reactive::{Scope, Signal, provide_context};
use mara_types::{Color, SharedStr};
use mara_ui::{Element, IntoElement, Shadow, Styled, column, show};
use std::cell::OnceCell;
use std::time::Duration;

/// The colors of a theme. Text colors keep a contrast of at least 4.5 to 1 on
/// every surface they are used on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The window background.
    pub canvas: Color,
    /// Cards, inputs and other content surfaces.
    pub surface: Color,
    /// Surfaces that float above others.
    pub raised: Color,
    /// Recessed areas: tracks and segmented controls.
    pub sunken: Color,
    /// Fill of neutral controls such as secondary buttons, and their states.
    pub control: Color,
    pub control_hover: Color,
    pub control_active: Color,
    /// Translucent washes over whatever is behind, for ghost controls.
    pub hover: Color,
    pub active: Color,

    pub text: Color,
    pub text_secondary: Color,
    /// Hints and placeholders. Still readable.
    pub text_muted: Color,

    /// Filled accent controls, and their states.
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_active: Color,
    pub on_accent: Color,
    /// Accent colored text on a surface, such as links.
    pub accent_text: Color,
    pub accent_subtle: Color,

    pub danger: Color,
    pub danger_hover: Color,
    pub danger_active: Color,
    pub on_danger: Color,
    pub danger_text: Color,
    pub danger_subtle: Color,

    pub success: Color,
    pub on_success: Color,
    pub success_text: Color,
    pub success_subtle: Color,

    /// Hairlines between areas.
    pub border: Color,
    /// Outlines of controls.
    pub border_strong: Color,
    /// Outlines of controls whose boundary is the main signifier (checkboxes, radios, off switches).
    pub border_control: Color,
    /// The keyboard focus ring. Drawn opaque beside a white or black band, see
    /// [`Theme::focus_ring`]. Give it 9:1 against that band.
    pub focus_ring: Color,
    pub selection: Color,
    /// Text color used inside a selection when the text's own color falls below 4.5:1 on it.
    pub selection_text: Color,
    /// The knob of switches and sliders.
    pub knob: Color,
    /// Drop shadow under raised parts.
    pub shadow: Color,
}

/// Corner radii in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

/// Spacing on a 4 px grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
}

/// Font sizes in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeScale {
    pub caption: f32,
    pub small: f32,
    pub body: f32,
    pub title: f32,
    pub heading: f32,
    pub display: f32,
}

/// Heights of buttons, inputs and other single line controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlHeights {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
}

/// How long state changes take, for transitions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub fast: Duration,
    pub normal: Duration,
    pub slow: Duration,
}

/// All the design decisions widgets share.
///
/// ```
/// use mara_widgets::Theme;
/// use mara_types::Color;
/// let mut theme = Theme::light();
/// theme.colors.accent = Color::hex(0x7c3aed);
/// theme.radius.md = 4.0;
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub colors: Palette,
    pub radius: Radii,
    pub space: Spacing,
    pub text: TypeScale,
    pub control: ControlHeights,
    /// How many times their usual size checkboxes, radio buttons, switches, sliders and icons
    /// have. [`with_text_scale`](Self::with_text_scale) sets it along with the text.
    pub symbols: f32,
    pub motion: Motion,
    /// A CSS font family list.
    pub font: SharedStr,
}

const fn alpha(rgb: u32, a: u8) -> Color {
    Color::rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, a)
}

/// How much higher a line of text gets at `scale`.
pub(crate) fn line_growth(size: f32, scale: f32) -> f32 {
    ((scale - 1.0) * size * 1.35).max(0.0).round()
}

impl Theme {
    /// The keyboard focus ring around a control, as two shadows: a 2 px band of
    /// `color` outside a 1 px band of white or black, whichever stands out more
    /// against it. When the two contrast 9:1, one of them has 3:1 against any
    /// background, so the ring stays visible over pictures and glass.
    ///
    /// ```
    /// use mara_widgets::Theme;
    /// let theme = Theme::light();
    /// let ring = theme.focus_ring(theme.colors.focus_ring);
    /// assert!(ring[1].spread > ring[0].spread);
    /// ```
    pub fn focus_ring(&self, color: Color) -> [Shadow; 2] {
        let outer = color.with_alpha(1.0);
        let inner = companion(outer);
        [
            Shadow::new(0.0, 0.0, 0.0, inner).spread(1.0),
            Shadow::new(0.0, 0.0, 0.0, outer).spread(3.0),
        ]
    }

    /// What a length of a checkbox, an icon or the like comes to with [`symbols`](Self::symbols),
    /// in whole pixels, for the parts an app draws itself.
    ///
    /// ```
    /// use mara_widgets::Theme;
    /// assert_eq!(Theme::light().symbol(16.0), 16.0);
    /// assert_eq!(Theme::light().with_text_scale(1.5).symbol(16.0), 24.0);
    /// ```
    pub fn symbol(&self, length: f32) -> f32 {
        if self.symbols == 1.0 {
            return length;
        }
        (length * self.symbols).round().max(1.0)
    }

    /// The height of a row with one line of text, which grows by as much as the line does.
    pub(crate) fn row(&self, height: f32) -> f32 {
        height + line_growth(self.text.body / self.symbols, self.symbols)
    }

    fn metrics(dark: bool, colors: Palette) -> Self {
        Self {
            dark,
            colors,
            radius: Radii {
                sm: 4.0,
                md: 7.0,
                lg: 10.0,
                xl: 14.0,
            },
            space: Spacing {
                xs: 4.0,
                sm: 8.0,
                md: 12.0,
                lg: 16.0,
                xl: 24.0,
                xxl: 32.0,
            },
            text: TypeScale {
                caption: 11.5,
                small: 12.5,
                body: 13.5,
                title: 16.0,
                heading: 20.0,
                display: 28.0,
            },
            control: ControlHeights {
                sm: 26.0,
                md: 32.0,
                lg: 38.0,
            },
            symbols: 1.0,
            motion: Motion {
                fast: Duration::from_millis(90),
                normal: Duration::from_millis(160),
                slow: Duration::from_millis(260),
            },
            font: SharedStr::from_static("system-ui, sans-serif"),
        }
    }

    /// The default light theme.
    pub fn light() -> Self {
        Self::metrics(
            false,
            Palette {
                canvas: Color::hex(0xf6f6f7),
                surface: Color::hex(0xffffff),
                raised: Color::hex(0xffffff),
                sunken: Color::hex(0xebebee),
                control: Color::hex(0xffffff),
                control_hover: Color::hex(0xf5f5f6),
                control_active: Color::hex(0xebebee),
                hover: alpha(0x111218, 13),
                active: alpha(0x111218, 23),
                text: Color::hex(0x1b1c20),
                text_secondary: Color::hex(0x50525b),
                text_muted: Color::hex(0x5f616b),
                accent: Color::hex(0x3465d9),
                accent_hover: Color::hex(0x2c59c4),
                accent_active: Color::hex(0x254daa),
                on_accent: Color::hex(0xffffff),
                accent_text: Color::hex(0x2857c5),
                accent_subtle: alpha(0x3465d9, 26),
                danger: Color::hex(0xc93737),
                danger_hover: Color::hex(0xb52f2f),
                danger_active: Color::hex(0x9e2828),
                on_danger: Color::hex(0xffffff),
                danger_text: Color::hex(0xb42c2c),
                danger_subtle: alpha(0xc93737, 24),
                success: Color::hex(0x1a7c44),
                on_success: Color::hex(0xffffff),
                success_text: Color::hex(0x136636),
                success_subtle: alpha(0x1a7c44, 28),
                border: alpha(0x111218, 23),
                border_strong: alpha(0x111218, 44),
                border_control: Color::hex(0x7c8089),
                focus_ring: Color::hex(0x1e3a8a),
                selection: alpha(0x2563eb, 76),
                selection_text: Color::hex(0x111827),
                knob: Color::hex(0xffffff),
                shadow: alpha(0x111218, 20),
            },
        )
    }

    /// The default dark theme.
    pub fn dark() -> Self {
        Self::metrics(
            true,
            Palette {
                canvas: Color::hex(0x161719),
                surface: Color::hex(0x1e1f22),
                raised: Color::hex(0x26272b),
                sunken: Color::hex(0x121315),
                control: Color::hex(0x2a2b30),
                control_hover: Color::hex(0x313238),
                control_active: Color::hex(0x383940),
                hover: alpha(0xffffff, 16),
                active: alpha(0xffffff, 28),
                text: Color::hex(0xececee),
                text_secondary: Color::hex(0xb6b7be),
                text_muted: Color::hex(0xa3a5ae),
                accent: Color::hex(0x3b6bd8),
                accent_hover: Color::hex(0x3f6fdc),
                accent_active: Color::hex(0x325cbd),
                on_accent: Color::hex(0xffffff),
                accent_text: Color::hex(0x8cb0ff),
                accent_subtle: alpha(0x5b8cff, 38),
                danger: Color::hex(0xc43c3c),
                danger_hover: Color::hex(0xcb4343),
                danger_active: Color::hex(0xab3232),
                on_danger: Color::hex(0xffffff),
                danger_text: Color::hex(0xff938c),
                danger_subtle: alpha(0xff6b63, 34),
                success: Color::hex(0x1d7a46),
                on_success: Color::hex(0xffffff),
                success_text: Color::hex(0x66d99a),
                success_subtle: alpha(0x3ccf7e, 32),
                border: alpha(0xffffff, 22),
                border_strong: alpha(0xffffff, 40),
                border_control: Color::hex(0x70747d),
                focus_ring: Color::hex(0xadc6ff),
                selection: alpha(0x3b82f6, 118),
                selection_text: Color::hex(0xf8fafc),
                knob: Color::hex(0xf4f4f5),
                shadow: alpha(0x000000, 90),
            },
        )
    }
}

pub(crate) const WHITE: Color = Color::hex(0xffffff);
pub(crate) const BLACK: Color = Color::hex(0x0a0b0e);

/// WCAG contrast of two opaque colors.
pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// White or black, whichever stands out more against `color`.
pub(crate) fn companion(color: Color) -> Color {
    if contrast(WHITE, color) >= contrast(BLACK, color) {
        WHITE
    } else {
        BLACK
    }
}

thread_local! {
    static FALLBACK: OnceCell<Signal<Theme>> = const { OnceCell::new() };
}

/// The theme signal of the closest [`provide_theme`] above, or a shared light
/// theme when an app never provides one.
pub fn use_theme() -> Signal<Theme> {
    let provided = Scope::current().and_then(Scope::use_context::<Signal<Theme>>);
    provided.unwrap_or_else(|| {
        // It outlives every window, so it gets a root scope of its own.
        FALLBACK.with(|cell| *cell.get_or_init(|| Scope::new_root().signal(Theme::light())))
    })
}

/// Makes `theme` the theme of everything built below the current scope. Set the
/// returned signal to switch.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_widgets::{Theme, button, provide_theme};
///
/// fn app(cx: Scope) -> Element {
///     let theme = provide_theme(Theme::light());
///     column().child(button("Dark").on_click(move || theme.set(Theme::dark())))
/// }
/// ```
pub fn provide_theme(theme: Theme) -> Signal<Theme> {
    let signal = mara_reactive::signal(theme);
    provide_context(signal);
    signal
}

/// A box painted in the theme's window colors and font, whose content uses that
/// theme. Put it at the root of a window.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_widgets::{Theme, themed};
///
/// fn app(cx: Scope) -> Element {
///     let theme = cx.signal(Theme::dark());
///     themed(theme, |_| text("Hello"))
/// }
/// ```
pub fn themed<E: IntoElement + 'static>(
    theme: Signal<Theme>,
    view: impl Fn(Scope) -> E + 'static,
) -> Element {
    // `show` gives the content a scope of its own to carry the context.
    show(
        || true,
        move |cx: Scope| {
            cx.provide_context(theme);
            column()
                .grow(1.0)
                .bg_rx(move || theme.with(|t| t.colors.canvas))
                .color_rx(move || theme.with(|t| t.colors.text))
                .font_family_rx(move || theme.with(|t| t.font.clone()))
                .font_size_rx(move || theme.with(|t| t.text.body))
                .selection_color_rx(move || theme.with(|t| t.colors.selection))
                .selection_text_rx(move || theme.with(|t| t.colors.selection_text))
                .child(view(cx))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over(top: Color, below: Color) -> Color {
        let mix = |a: f32, b: f32| a * top.a + b * (1.0 - top.a);
        Color::new(
            mix(top.r, below.r),
            mix(top.g, below.g),
            mix(top.b, below.b),
            1.0,
        )
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn contrast_formula_matches_known_values() {
        assert!((contrast(Color::BLACK, Color::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(Color::hex(0x767676), Color::WHITE) - 4.54).abs() < 0.02);
    }

    #[test]
    fn every_text_color_reads_on_every_surface_it_meets() {
        everything_reads([Theme::light(), Theme::dark()]);
    }

    /// Any color can come from the system, the unusable ones included.
    #[test]
    fn every_accent_color_gives_a_theme_that_reads() {
        let levels = [0, 51, 102, 128, 153, 204, 255];
        for r in levels {
            for g in levels {
                for b in levels {
                    let color = Color::rgb8(r, g, b);
                    let themes = [Theme::light(), Theme::dark()].map(|t| t.with_accent(color));
                    for theme in &themes {
                        let c = theme.colors;
                        for surface in [c.canvas, c.surface, c.raised] {
                            let ratio = contrast(c.accent, surface);
                            assert!(ratio >= 3.0, "{color:?} is lost on {surface:?}: {ratio:.2}");
                        }
                        let [inner, outer] = theme.focus_ring(c.focus_ring);
                        assert!(contrast(inner.color, outer.color) >= 9.0, "{color:?}");
                        assert!(c.accent != c.accent_hover && c.accent_hover != c.accent_active);
                    }
                    everything_reads(themes);
                }
            }
        }
    }

    #[test]
    fn an_accent_color_that_works_is_taken_as_it_is() {
        let blue = Color::hex(0x0067c0);
        assert_eq!(Theme::light().with_accent(blue).colors.accent, blue);
        assert_eq!(Theme::light().with_accent(blue).colors.on_accent, WHITE);
        let yellow = Color::hex(0xf5c211);
        assert_eq!(Theme::dark().with_accent(yellow).colors.accent, yellow);
        assert_eq!(Theme::dark().with_accent(yellow).colors.on_accent, BLACK);
    }

    fn everything_reads(themes: [Theme; 2]) {
        for theme in themes {
            let c = theme.colors;
            let surfaces = [
                ("canvas", c.canvas),
                ("surface", c.surface),
                ("raised", c.raised),
                ("sunken", c.sunken),
                ("control", c.control),
                ("control hover", c.control_hover),
                ("control active", c.control_active),
                ("hovered canvas", over(c.hover, c.canvas)),
                ("hovered surface", over(c.hover, c.surface)),
                ("pressed surface", over(c.active, c.surface)),
            ];
            let mut pairs = Vec::new();
            for (name, surface) in surfaces {
                pairs.push(("text", c.text, name, surface));
                pairs.push(("secondary", c.text_secondary, name, surface));
                pairs.push(("muted", c.text_muted, name, surface));
                pairs.push(("accent text", c.accent_text, name, surface));
                pairs.push(("danger text", c.danger_text, name, surface));
                pairs.push(("success text", c.success_text, name, surface));
            }
            for (fill, on) in [
                (c.accent, c.on_accent),
                (c.accent_hover, c.on_accent),
                (c.accent_active, c.on_accent),
                (c.danger, c.on_danger),
                (c.danger_hover, c.on_danger),
                (c.danger_active, c.on_danger),
                (c.success, c.on_success),
            ] {
                pairs.push(("on fill", on, "fill", fill));
            }
            for surface in [c.canvas, c.surface] {
                let tint = |subtle| over(subtle, surface);
                pairs.push(("accent badge", c.accent_text, "tint", tint(c.accent_subtle)));
                pairs.push(("danger badge", c.danger_text, "tint", tint(c.danger_subtle)));
                pairs.push((
                    "success badge",
                    c.success_text,
                    "tint",
                    tint(c.success_subtle),
                ));
            }
            for (name, surface) in [
                ("canvas", c.canvas),
                ("surface", c.surface),
                ("raised", c.raised),
                ("hover", over(c.hover, c.surface)),
            ] {
                let sel = over(c.selection, surface);
                let vis = contrast(sel, surface);
                assert!(
                    vis >= 1.25,
                    "{} selection visibility on {name}: {vis:.2} (< 1.25)",
                    if theme.dark { "dark" } else { "light" }
                );
                for (what, fg) in [
                    ("selected text", c.text),
                    ("selected secondary", c.text_secondary),
                    ("selected muted", c.text_muted),
                ] {
                    let eff = if contrast(fg, sel) >= 4.5 {
                        fg
                    } else {
                        c.selection_text
                    };
                    let ratio = contrast(eff, sel);
                    assert!(
                        ratio >= 4.5,
                        "{} {what} on {name} selection: {ratio:.2}",
                        if theme.dark { "dark" } else { "light" }
                    );
                }
            }
            for (name, surface) in [
                ("canvas", c.canvas),
                ("surface", c.surface),
                ("raised", c.raised),
            ] {
                let bc = contrast(c.border_control, surface);
                assert!(
                    bc >= 3.0,
                    "{} border_control on {name}: {bc:.2} (< 3.0)",
                    if theme.dark { "dark" } else { "light" }
                );
            }
            for (what, text, on, surface) in pairs {
                let ratio = contrast(text, surface);
                assert!(
                    ratio >= 4.5,
                    "{} {what} on {on}: {ratio:.2}",
                    if theme.dark { "dark" } else { "light" }
                );
            }
        }
    }

    #[test]
    fn the_default_focus_rings_show_on_any_background() {
        for theme in [Theme::light(), Theme::dark()] {
            let [inner, outer] = theme.focus_ring(theme.colors.focus_ring);
            assert!(contrast(inner.color, outer.color) >= 9.0);
            // Every gray stands for every background: contrast only sees luminance.
            for level in 0..=255_u8 {
                let background = Color::rgb8(level, level, level);
                let best = contrast(inner.color, background).max(contrast(outer.color, background));
                assert!(best >= 3.0, "{level}: {best}");
            }
        }
    }
}
