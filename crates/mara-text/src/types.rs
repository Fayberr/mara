use crate::TextOptions;
use mara_types::{Color, Rect, SharedStr};
use std::hash::{Hash, Hasher};
use std::num::NonZeroU8;
use std::ops::Range;
use std::sync::Arc;

/// Text with optional styled ranges and inline boxes.
///
/// ```
/// use mara_text::{RichText, SpanStyle};
/// let text = RichText::from("Hello world").with_span(6..11, SpanStyle {
///     weight: Some(700),
///     ..Default::default()
/// });
/// assert_eq!(text.spans.len(), 1);
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RichText {
    pub text: SharedStr,
    /// Byte ranges into `text`. Where spans overlap, later ones win per property.
    pub spans: Vec<Span>,
    /// Boxes placed between characters. No placeholder character is needed in `text`, but a
    /// box at a `U+FFFC` in it takes that character's place, so that an editor can give an
    /// inline object a position of its own.
    pub boxes: Vec<InlineBox>,
}

impl RichText {
    pub fn new(text: impl Into<SharedStr>) -> Self {
        Self {
            text: text.into(),
            spans: Vec::new(),
            boxes: Vec::new(),
        }
    }

    /// Adds a styled byte range.
    pub fn with_span(mut self, range: Range<usize>, style: SpanStyle) -> Self {
        self.spans.push(Span { range, style });
        self
    }

    /// Adds an inline box before the character at byte `index`.
    pub fn with_box(mut self, index: usize, id: u64, width: f32, height: f32) -> Self {
        self.boxes.push(InlineBox {
            index,
            id,
            width,
            height,
            align: BoxAlign::Baseline,
        });
        self
    }
}

impl From<&'static str> for RichText {
    fn from(text: &'static str) -> Self {
        Self::new(text)
    }
}

impl From<String> for RichText {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<SharedStr> for RichText {
    fn from(text: SharedStr) -> Self {
        Self::new(text)
    }
}

/// A style applied to a byte range of a [`RichText`].
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: SpanStyle,
}

/// Overrides of the base [`TextStyle`]. `None` keeps the inherited value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpanStyle {
    pub color: Option<Color>,
    /// A tint behind the text, as tall as its font, for code or a spoiler.
    pub background: Option<Color>,
    pub weight: Option<u16>,
    pub italic: Option<bool>,
    /// Logical pixels.
    pub size: Option<f32>,
    /// A CSS font family list.
    pub family: Option<SharedStr>,
    pub underline: Option<bool>,
    pub strikethrough: Option<bool>,
    /// Logical pixels added after each grapheme.
    pub letter_spacing: Option<f32>,
    /// An application id reported by `TextLayout::link_at`.
    pub link: Option<u64>,
    /// Marks the range so that a caller can paint it in its own way, such as with a gradient.
    /// It does not change shaping. [`TextLayout::paint_marked`](crate::TextLayout::paint_marked)
    /// reports the group of each operation and
    /// [`TextLayout::group_rect`](crate::TextLayout::group_rect) its box. 255 is taken by
    /// ranges with a color of their own, see [`SpanPaint`](crate::SpanPaint).
    pub paint_group: Option<NonZeroU8>,
    /// Optional typography overrides.
    pub options: Option<Arc<TextOptions>>,
}

impl SpanStyle {
    pub(crate) fn has_shaping(&self) -> bool {
        self.color.is_some()
            || self.background.is_some()
            || self.weight.is_some()
            || self.italic.is_some()
            || self.size.is_some()
            || self.family.is_some()
            || self.letter_spacing.is_some()
            || self.link.is_some()
            || self.paint_group.is_some()
            || self.options.as_ref().is_some_and(|o| o.has_shaping())
    }

    pub(crate) fn same_shaping(&self, other: &Self) -> bool {
        self.color == other.color
            && self.background == other.background
            && self.weight == other.weight
            && self.italic == other.italic
            && self.size == other.size
            && self.family == other.family
            && self.letter_spacing == other.letter_spacing
            && self.link == other.link
            && self.paint_group == other.paint_group
            && TextOptions::same_shaping(self.options.as_deref(), other.options.as_deref())
    }
}

/// How an inline box stands in its line.
///
/// A box never makes a line taller unless it is taller than the line itself. A box that fits
/// but would reach past the top or bottom is moved just far enough to stay inside; a taller
/// one makes the line exactly as tall as it needs to be. [`Raised`](Self::Raised) and
/// [`Middle`](Self::Middle) say an exact place instead, and the line grows around the box.
///
/// ```
/// use mara_text::{BoxAlign, InlineBox, RichText};
/// let mut text = RichText::new("hi ").with_box(3, 1, 20.0, 20.0);
/// text.boxes[0].align = BoxAlign::CapHeight;
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum BoxAlign {
    /// The bottom edge stands on the baseline.
    #[default]
    Baseline,
    /// The box has a baseline of its own, this far below its top edge in logical pixels,
    /// which lines up with the text's baseline. For boxes that hold text.
    OwnBaseline(f32),
    /// The middle of the box is on the middle of lowercase letters.
    XHeight,
    /// The middle of the box is on the middle of capital letters.
    CapHeight,
    /// The top edge is at the top of the line.
    Top,
    /// The bottom edge is at the bottom of the line.
    Bottom,
    /// The middle of the box is exactly on the middle of lowercase letters.
    Middle,
    /// The baseline of the box stands exactly `by` above the text's baseline.
    Raised {
        /// Below the top edge of the box, in logical pixels.
        baseline: f32,
        /// Logical pixels; negative values lower the box.
        by: f32,
    },
    /// Not in a line but at the side of the paragraph where lines start, with the text flowing
    /// around it. Its top is at the first line that starts at its index or later.
    StartSide,
    /// The same at the side where lines end.
    EndSide,
}

impl BoxAlign {
    pub(crate) fn is_side(self) -> bool {
        matches!(self, Self::StartSide | Self::EndSide)
    }

    pub(crate) fn hash(self, state: &mut impl Hasher) {
        std::mem::discriminant(&self).hash(state);
        match self {
            Self::OwnBaseline(at) => at.to_bits().hash(state),
            Self::Raised { baseline, by } => (baseline.to_bits(), by.to_bits()).hash(state),
            _ => {}
        }
    }
}

/// An atomic box laid out like a single character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InlineBox {
    /// Byte index in the text; the box sits before the character starting there.
    pub index: usize,
    pub id: u64,
    /// Logical pixels.
    pub width: f32,
    /// Logical pixels.
    pub height: f32,
    pub align: BoxAlign,
}

/// Where an inline box ended up, in logical pixels relative to the layout origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedBox {
    pub id: u64,
    pub rect: Rect,
}

/// The base style of a paragraph. Lengths are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// A CSS font family list such as `"Inter, sans-serif"`.
    pub family: SharedStr,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub line_height: LineHeight,
    pub letter_spacing: f32,
    pub color: Color,
    pub align: TextAlign,
    /// Which way the paragraph reads, and so where its lines start.
    pub direction: Direction,
    pub wrap: TextWrap,
    /// Visual line-breaking preference when `wrap` is [`TextWrap::Wrap`].
    pub wrap_style: WrapStyle,
    /// Uses OpenType tabular figures (`tnum`) so digits share one advance width.
    pub tabular_nums: bool,
    /// Lines beyond this count are dropped.
    pub max_lines: Option<u32>,
    /// Ends cut off text with an ellipsis.
    pub ellipsis: bool,
    /// Optional typography settings.
    pub options: Option<Arc<TextOptions>>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: SharedStr::from_static("system-ui, sans-serif"),
            size: 16.0,
            weight: 400,
            italic: false,
            line_height: LineHeight::Normal,
            letter_spacing: 0.0,
            color: Color::BLACK,
            align: TextAlign::Start,
            direction: Direction::ByText,
            wrap: TextWrap::Wrap,
            wrap_style: WrapStyle::Normal,
            tabular_nums: false,
            max_lines: None,
            ellipsis: false,
            options: None,
        }
    }
}

impl TextStyle {
    /// Hashes the fields that change shaping and line breaking.
    pub(crate) fn hash_shaping(&self, state: &mut impl Hasher) {
        self.family.hash(state);
        self.size.to_bits().hash(state);
        (self.weight, self.italic).hash(state);
        self.line_height.bits().hash(state);
        self.letter_spacing.to_bits().hash(state);
        hash_color(self.color, state);
        (self.wrap, self.tabular_nums).hash(state);
        if self.direction != Direction::ByText {
            self.direction.hash(state);
        }
        if let Some(options) = &self.options {
            options.hash_shaping(state);
        }
    }

    /// Whether these styles can use the same measured size. Used by a view to
    /// distinguish visual restyling from a geometry change.
    pub fn same_measurement(&self, other: &Self) -> bool {
        self.same_shape_metrics(other)
            && self.max_lines == other.max_lines
            && self.ellipsis == other.ellipsis
            && self.wrap_style == other.wrap_style
            && TextOptions::same_box(self.options.as_deref(), other.options.as_deref())
    }

    pub(crate) fn same_shaping(&self, other: &Self) -> bool {
        self.color == other.color && self.same_shape_metrics(other)
    }

    fn same_shape_metrics(&self, other: &Self) -> bool {
        self.family == other.family
            && self.size == other.size
            && self.weight == other.weight
            && self.italic == other.italic
            && self.line_height == other.line_height
            && self.letter_spacing == other.letter_spacing
            && self.wrap == other.wrap
            && self.tabular_nums == other.tabular_nums
            && self.direction == other.direction
            && TextOptions::same_shaping(self.options.as_deref(), other.options.as_deref())
    }
}

pub(crate) fn hash_color(color: Color, state: &mut impl Hasher) {
    [color.r, color.g, color.b, color.a]
        .map(f32::to_bits)
        .hash(state);
}

/// The distance between baselines.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LineHeight {
    /// The font's own recommendation.
    #[default]
    Normal,
    /// A multiple of the font size, like a unitless CSS `line-height`.
    Factor(f32),
    /// Logical pixels.
    Px(f32),
}

impl From<f32> for LineHeight {
    /// A multiple of the font size.
    fn from(factor: f32) -> Self {
        Self::Factor(factor)
    }
}

impl LineHeight {
    pub(crate) fn bits(self) -> (u8, u32) {
        match self {
            Self::Normal => (0, 0),
            Self::Factor(f) => (1, f.to_bits()),
            Self::Px(p) => (2, p.to_bits()),
        }
    }
}

/// Which way something reads: where its lines, rows and columns start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// The way of the first letter that has one: right for Hebrew and Arabic, left for Latin.
    /// Digits and punctuation have none.
    #[default]
    ByText,
    LeftToRight,
    RightToLeft,
}

impl Direction {
    /// The way of the first letter in `text` that has one.
    ///
    /// ```
    /// use mara_text::Direction;
    /// assert_eq!(Direction::of("1. \u{5e9}\u{5dc}\u{5d5}\u{5dd} Mara"), Some(Direction::RightToLeft));
    /// assert_eq!(Direction::of("+49 (0)"), None);
    /// ```
    pub fn of(text: &str) -> Option<Self> {
        text.chars().find_map(|c| match c {
            '\u{200e}' => Some(Self::LeftToRight),
            '\u{200f}' | '\u{61c}' => Some(Self::RightToLeft),
            _ if !c.is_alphabetic() => None,
            // Hebrew, Arabic, Syriac, Thaana, NKo and their neighbors, the presentation
            // forms, and the right to left blocks past the basic plane.
            '\u{590}'..='\u{8ff}'
            | '\u{fb1d}'..='\u{fdff}'
            | '\u{fe70}'..='\u{feff}'
            | '\u{10800}'..='\u{10fff}'
            | '\u{1e800}'..='\u{1efff}' => Some(Self::RightToLeft),
            _ => Some(Self::LeftToRight),
        })
    }

    pub fn is_rtl(self) -> bool {
        self == Self::RightToLeft
    }
}

/// Horizontal alignment within `Constraints::max_width`, or within the longest line without one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// Left for left-to-right paragraphs, right for right-to-left ones.
    #[default]
    Start,
    Center,
    End,
    Left,
    Right,
    Justify,
}

/// Whether lines break at `max_width`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextWrap {
    /// Breaks between words, and inside a word only if it cannot fit a line by itself.
    #[default]
    Wrap,
    /// Only explicit newlines break.
    NoWrap,
}

/// How wrapped lines distribute words when `wrap` is [`TextWrap::Wrap`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WrapStyle {
    /// Greedy wrapping: each line takes as many words as fit.
    #[default]
    Normal,
    /// Evens out line lengths without adding lines. Good for headings and short centered text.
    Balance,
    /// Avoids a single word left alone on the last line without adding lines.
    Pretty,
}

/// The space a layout is made for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constraints {
    /// Logical pixels. `None` never wraps on width.
    pub max_width: Option<f32>,
    /// Physical pixels per logical pixel.
    pub scale: f32,
}

impl Default for Constraints {
    fn default() -> Self {
        Self {
            max_width: None,
            scale: 1.0,
        }
    }
}

impl Constraints {
    pub const fn width(max_width: f32) -> Self {
        Self {
            max_width: Some(max_width),
            scale: 1.0,
        }
    }

    pub const fn scaled(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }
}

/// Which neighbor a caret belongs to where one byte index has two visual places.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Affinity {
    /// With the character starting at the index.
    #[default]
    Downstream,
    /// With the character ending at the index.
    Upstream,
}

/// A caret position: a byte index on a grapheme boundary and its affinity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextPosition {
    pub index: usize,
    pub affinity: Affinity,
}

impl TextPosition {
    pub const fn new(index: usize, affinity: Affinity) -> Self {
        Self { index, affinity }
    }

    pub const fn downstream(index: usize) -> Self {
        Self::new(index, Affinity::Downstream)
    }

    pub const fn upstream(index: usize) -> Self {
        Self::new(index, Affinity::Upstream)
    }
}

/// One visual line of a layout, in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct LineInfo {
    /// The bytes of the original text on this line, including its newline.
    pub range: Range<usize>,
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
    /// Left edge of the line's content.
    pub x: f32,
    /// Content width without trailing whitespace.
    pub width: f32,
}
