use crate::types::SpanStyle;
use mara_types::{Color, SharedStr};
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
    /// Dots, square up to three physical pixels and round above.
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
    /// Defaults to a tenth of the text size, and at least one physical pixel.
    pub thickness: Option<f32>,
    /// Overrides the usual position, measured down from the baseline to the top of the line.
    pub offset: Option<f32>,
    /// Breaks an underline or overline where it passes through glyph ink.
    pub skip_ink: bool,
}

impl Default for TextDecoration {
    fn default() -> Self {
        Self::new(DecorationStyle::Solid)
    }
}

impl TextDecoration {
    /// A decoration with the given pattern in the usual place.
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

    /// Overrides the usual thickness.
    pub fn thickness(mut self, px: f32) -> Self {
        self.thickness = Some(px);
        self
    }

    /// Places the top of the line this far below the baseline.
    pub fn offset(mut self, px: f32) -> Self {
        self.offset = Some(px);
        self
    }

    /// Controls whether an underline or overline avoids glyph ink.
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

/// OpenType feature tags paired with a value, usually 0 (off) or 1 (on).
pub type FeatureSettings = Arc<[([u8; 4], u16)]>;

/// Variable font axes paired with values in the font's design units.
pub type VariationSettings = Arc<[([u8; 4], f32)]>;

/// Paragraph indentation, measured inward from the reading-side edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextIndent {
    /// Indent the first line.
    FirstLine(f32),
    /// Indent the lines after the first.
    Hanging(f32),
}

impl TextIndent {
    pub(crate) fn parts(self) -> (f32, bool) {
        match self {
            Self::FirstLine(px) => (px, false),
            Self::Hanging(px) => (px, true),
        }
    }
}

/// Display-only casing. Original UTF-8 byte positions remain the positions used by editing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextCase {
    /// Display the source as written.
    #[default]
    Original,
    /// Display uppercase letters.
    Uppercase,
    /// Display lowercase letters.
    Lowercase,
    /// Capitalize the first cased letter of each word.
    Capitalize,
}

/// Where lines may break when they wrap. A soft hyphen (`U+00AD`) always allows a break and
/// shows a hyphen there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineBreaks {
    /// Between words, and inside a word only if it cannot fit a line by itself.
    #[default]
    Words,
    /// Between any two letters, so that every line is filled, as for codes and long numbers.
    Anywhere,
    /// Never inside a word, however long, and in Chinese, Japanese and Korean text only at
    /// spaces and punctuation. A word wider than its box sticks out.
    KeepWords,
    /// Nowhere.
    Never,
}

/// How text ends where it was cut off, instead of with an ellipsis.
///
/// ```
/// use mara_text::{SpanStyle, TextEnding};
/// let more = SpanStyle { link: Some(1), ..Default::default() };
/// let ending = TextEnding::Text(" more".into(), more.into());
/// assert_ne!(ending, TextEnding::from(" more"));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub enum TextEnding {
    /// This text, with a style laid over that of the letter before it.
    Text(SharedStr, Arc<SpanStyle>),
    /// The letters fade out over this many logical pixels at the end of the line. The fade
    /// itself is up to whoever draws the layout, see
    /// [`TextLayout::cut_lines`](crate::TextLayout::cut_lines).
    Fade(f32),
}

impl From<&'static str> for TextEnding {
    fn from(text: &'static str) -> Self {
        Self::Text(text.into(), Arc::default())
    }
}

impl From<String> for TextEnding {
    fn from(text: String) -> Self {
        Self::Text(text.into(), Arc::default())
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
    /// Font stretch as a ratio, where 1 is normal.
    pub font_width: Option<f32>,
    pub font_features: Option<FeatureSettings>,
    pub font_variations: Option<VariationSettings>,
    /// Sets the optical size axis from the logical font size when enabled.
    pub optical_sizing: Option<bool>,
    pub small_caps: Option<bool>,
    /// Additional space between words, in logical pixels.
    pub word_spacing: Option<f32>,
    /// Distance between tab stops in logical pixels. Zero uses the default tab behavior.
    pub tab_width: Option<f32>,
    /// Indentation for the paragraph. This property applies to the element.
    pub indent: Option<TextIndent>,
    pub case: Option<TextCase>,
    /// Where lines may break. Without it they do so at [`LineBreaks::Words`].
    pub breaks: Option<LineBreaks>,
    /// What stands in for the ellipsis of [`TextStyle::ellipsis`](crate::TextStyle::ellipsis).
    /// This property applies to the element.
    pub ending: Option<TextEnding>,
    /// Asks whoever places the text to cut it to the height there is. A layout knows no
    /// height and ignores this.
    pub cut_to_height: Option<bool>,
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
                font_width: l.font_width.or(p.font_width),
                font_features: l.font_features.clone().or_else(|| p.font_features.clone()),
                font_variations: l
                    .font_variations
                    .clone()
                    .or_else(|| p.font_variations.clone()),
                optical_sizing: l.optical_sizing.or(p.optical_sizing),
                small_caps: l.small_caps.or(p.small_caps),
                word_spacing: l.word_spacing.or(p.word_spacing),
                tab_width: l.tab_width.or(p.tab_width),
                indent: l.indent.or(p.indent),
                case: l.case.or(p.case),
                breaks: l.breaks.or(p.breaks),
                ending: l.ending.clone().or_else(|| p.ending.clone()),
                cut_to_height: l.cut_to_height.or(p.cut_to_height),
            })),
        }
    }

    pub(crate) fn has_shaping(&self) -> bool {
        self.baseline.is_some()
            || self.font_width.is_some()
            || self.font_features.is_some()
            || self.font_variations.is_some()
            || self.optical_sizing.is_some()
            || self.small_caps.is_some()
            || self.word_spacing.is_some()
            || self.tab_width.is_some()
            || self.indent.is_some()
            || self.case.is_some()
            || self.breaks.is_some()
            || self.ending.is_some()
    }

    pub(crate) fn hash_shaping(&self, h: &mut impl Hasher) {
        if !self.has_shaping() {
            return;
        }
        self.font_width.map(f32::to_bits).hash(h);
        self.word_spacing.map(f32::to_bits).hash(h);
        self.tab_width.map(f32::to_bits).hash(h);
        self.indent
            .map(|indent| {
                let (px, hanging) = indent.parts();
                (px.to_bits(), hanging)
            })
            .hash(h);
        self.font_features.hash(h);
        if let Some(axes) = &self.font_variations {
            for &(tag, value) in axes.iter() {
                (tag, value.to_bits()).hash(h);
            }
        }
        (self.optical_sizing, self.small_caps, self.case, self.breaks).hash(h);
        if let Some(TextEnding::Text(text, style)) = &self.ending {
            // Comparing sees the rest of the style.
            (text, style.link).hash(h);
        }
        if let Some(baseline) = self.baseline {
            baseline.hash(h);
        }
    }

    pub(crate) fn same_shaping(a: Option<&Self>, b: Option<&Self>) -> bool {
        let a = a.filter(|o| o.has_shaping());
        let b = b.filter(|o| o.has_shaping());
        match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.baseline == b.baseline
                    && a.font_width == b.font_width
                    && a.font_features == b.font_features
                    && a.font_variations == b.font_variations
                    && a.optical_sizing == b.optical_sizing
                    && a.small_caps == b.small_caps
                    && a.word_spacing == b.word_spacing
                    && a.tab_width == b.tab_width
                    && a.indent == b.indent
                    && a.case == b.case
                    && a.breaks == b.breaks
                    && a.ending == b.ending
            }
            _ => false,
        }
    }

    pub(crate) fn decorations(&self) -> [Option<TextDecoration>; 3] {
        [self.underline, self.overline, self.strikethrough]
    }
}
