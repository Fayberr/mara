use mara_types::Color;
use std::sync::Arc;

/// The stroke pattern of one text decoration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DecorationStyle {
    /// Suppress an inherited decoration.
    None,
    /// One continuous line.
    #[default]
    Solid,
    /// Two parallel lines.
    Double,
    /// Round dots.
    Dotted,
    /// Repeating dashes.
    Dashed,
    /// A repeating wave.
    Wavy,
}

/// A line drawn below, through or above the glyphs. Lengths are logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextDecoration {
    pub style: DecorationStyle,
    /// Defaults to the text fill.
    pub color: Option<Color>,
    /// Defaults to the font's recommended thickness.
    pub thickness: Option<f32>,
    /// Overrides the font's position, measured down from the baseline to the top of the line.
    pub offset: Option<f32>,
    /// Breaks an underline where it passes through glyph ink.
    pub skip_ink: bool,
}

impl Default for TextDecoration {
    fn default() -> Self {
        Self::new(DecorationStyle::Solid)
    }
}

impl TextDecoration {
    /// A decoration with the given pattern and the font's metrics.
    pub const fn new(style: DecorationStyle) -> Self {
        Self {
            style,
            color: None,
            thickness: None,
            offset: None,
            skip_ink: true,
        }
    }

    /// Overrides the text fill.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Overrides the font's recommended thickness.
    pub fn thickness(mut self, px: f32) -> Self {
        self.thickness = Some(px);
        self
    }

    /// Places the top of the line this far below the baseline.
    pub fn offset(mut self, px: f32) -> Self {
        self.offset = Some(px);
        self
    }

    /// Controls whether an underline avoids glyph ink.
    pub fn skip_ink(mut self, enabled: bool) -> Self {
        self.skip_ink = enabled;
        self
    }
}

/// Less frequently used settings, shared by element and span styles. An unset
/// property inherits the value underneath it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextOptions {
    pub underline: Option<TextDecoration>,
    pub strikethrough: Option<TextDecoration>,
    pub overline: Option<TextDecoration>,
}

impl TextOptions {
    /// Resolves an optional set of overrides over an existing set.
    pub fn inherit(parent: &Option<Arc<Self>>, local: &Option<Arc<Self>>) -> Option<Arc<Self>> {
        match (parent, local) {
            (None, _) => local.clone(),
            (_, None) => parent.clone(),
            (Some(p), Some(l)) => Some(Arc::new(Self {
                underline: l.underline.or(p.underline),
                strikethrough: l.strikethrough.or(p.strikethrough),
                overline: l.overline.or(p.overline),
            })),
        }
    }

    pub(crate) fn decorations(&self) -> [Option<TextDecoration>; 3] {
        [self.underline, self.overline, self.strikethrough]
    }
}
