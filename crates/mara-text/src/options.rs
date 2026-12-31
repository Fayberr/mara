use mara_types::Color;
use std::hash::{Hash, Hasher};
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

/// How a run stands relative to its line's baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TextBaseline {
    /// Keep the normal baseline.
    #[default]
    Normal,
    /// Raise by this many logical pixels. A negative value lowers the run.
    Shift(f32),
    /// Use a smaller font raised above the normal baseline.
    Superscript,
    /// Use a smaller font lowered below the normal baseline.
    Subscript,
}

impl TextBaseline {
    pub(crate) fn hash(self, h: &mut impl Hasher) {
        std::mem::discriminant(&self).hash(h);
        if let Self::Shift(px) = self {
            px.to_bits().hash(h);
        }
    }
}

/// Less frequently used settings, shared by element and span styles. An unset
/// property inherits the value underneath it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextOptions {
    pub underline: Option<TextDecoration>,
    pub strikethrough: Option<TextDecoration>,
    pub overline: Option<TextDecoration>,
    pub baseline: Option<TextBaseline>,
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
                baseline: l.baseline.or(p.baseline),
            })),
        }
    }

    pub(crate) fn has_shaping(&self) -> bool {
        self.baseline.is_some()
    }

    pub(crate) fn hash_shaping(&self, h: &mut impl Hasher) {
        if let Some(baseline) = self.baseline {
            baseline.hash(h);
        }
    }

    pub(crate) fn same_shaping(a: Option<&Self>, b: Option<&Self>) -> bool {
        a.and_then(|o| o.baseline) == b.and_then(|o| o.baseline)
    }

    pub(crate) fn decorations(&self) -> [Option<TextDecoration>; 3] {
        [self.underline, self.overline, self.strikethrough]
    }
}
