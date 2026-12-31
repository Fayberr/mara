//! How scrollbars look, as the app says.

use mara_types::Color;

/// How the scrollbars of a container look and when they show, for
/// [`scrollbar_style`](crate::Styled::scrollbar_style). Lengths are logical
/// pixels.
///
/// ```
/// use mara_ui::prelude::*;
/// let square = ScrollbarStyle::new()
///     .thickness(10.0)
///     .inset(0.0)
///     .radius(0.0)
///     .color(Color::hex(0x94a3b8))
///     .hover_color(Color::hex(0x64748b))
///     .track(Color::hex(0xf1f5f9))
///     .always(true);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollbarStyle {
    pub(crate) thickness: f32,
    pub(crate) hover_thickness: f32,
    pub(crate) inset: f32,
    pub(crate) radius: Option<f32>,
    pub(crate) min_length: f32,
    pub(crate) color: Option<Color>,
    pub(crate) hover_color: Option<Color>,
    pub(crate) track: Option<Color>,
    pub(crate) always: bool,
}

impl Default for ScrollbarStyle {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl ScrollbarStyle {
    pub(crate) const DEFAULT: Self = Self {
        thickness: 6.0,
        hover_thickness: 8.0,
        inset: 2.0,
        radius: None,
        min_length: 24.0,
        color: None,
        hover_color: None,
        track: None,
        always: false,
    };

    /// The look scrollbars have without a style: a thin, rounded thumb in the
    /// text color that shows while scrolling and gets wider under the pointer.
    pub fn new() -> Self {
        Self::DEFAULT
    }

    /// How thick the thumb is, at rest and under the pointer.
    pub fn thickness(mut self, px: f32) -> Self {
        (self.thickness, self.hover_thickness) = (length(px), length(px));
        self
    }

    /// How thick the thumb is under the pointer and while it is dragged. Goes
    /// after [`thickness`](Self::thickness), which sets both.
    pub fn hover_thickness(mut self, px: f32) -> Self {
        self.hover_thickness = length(px);
        self
    }

    /// The distance of the thumb from the edge and from both ends.
    pub fn inset(mut self, px: f32) -> Self {
        self.inset = length(px);
        self
    }

    /// The radius of the thumb's corners. Without one the ends are round.
    pub fn radius(mut self, px: f32) -> Self {
        self.radius = Some(length(px));
        self
    }

    /// How short the thumb can get when there is much to scroll.
    pub fn min_length(mut self, px: f32) -> Self {
        self.min_length = length(px);
        self
    }

    /// The color of the thumb. Without one it is the text color, mostly clear.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// The color of the thumb under the pointer and while it is dragged.
    /// Without one it is that of [`color`](Self::color).
    pub fn hover_color(mut self, color: Color) -> Self {
        self.hover_color = Some(color);
        self
    }

    /// Fills the strip the thumb moves in. Without a color there is none to see.
    pub fn track(mut self, color: Color) -> Self {
        self.track = Some(color);
        self
    }

    /// Shows the scrollbars all the time where there is something to scroll,
    /// and not only while scrolling and under the pointer.
    pub fn always(mut self, always: bool) -> Self {
        self.always = always;
        self
    }

    /// The width of the strip the thumb moves in.
    pub(crate) fn room(&self) -> f32 {
        self.thickness.max(self.hover_thickness) + 2.0 * self.inset
    }
}

fn length(px: f32) -> f32 {
    if px.is_finite() { px.max(0.0) } else { 0.0 }
}
