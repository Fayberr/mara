//! Paragraphs of differently styled runs and elements, fixed or reactive.

use crate::element::{Element, IntoElement, Kind};
use crate::style::Background;
use crate::text::{
    BoxAlign, InlineBox, LineBreaks, RichText, Ruby, Span, SpanStyle, TextBaseline, TextCase,
    TextDecoration, TextEmphasis, TextEnding,
};
use crate::tree::{MountCx, NodeUpdate, Sink};
use mara_reactive::{Reactive, Scope, untrack};
use mara_types::{Color, SharedStr};
use std::num::NonZeroU8;

/// One piece of [`rich_text`]: a stretch of styled text, or an element in line
/// with it.
///
/// ```
/// use mara_ui::prelude::*;
/// let line = rich_text([
///     span("Ada").bold(),
///     span(" shipped ").color(Color::hex(0x64748b)),
///     inline(column().size(12.0).radius(3.0).bg(Color::hex(0x22c55e))),
///     span(" the release notes").link(7),
/// ])
/// .on_link(|id| println!("open {id}"));
/// ```
#[derive(Debug)]
pub struct TextRun(Run);

type ColorSource = Box<dyn Fn() -> Color>;

enum Run {
    Text {
        text: SharedStr,
        style: SpanStyle,
        color: Option<ColorSource>,
        background: Option<ColorSource>,
        // Filled spans are uncommon. Keep their paint off the ordinary run.
        fill: Option<Box<Background>>,
    },
    Element(Box<Element>, InlineAlign),
}

/// Where an [`inline`] element stands in its line, see [`TextRun::inline_align`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum InlineAlign {
    /// An element that holds text shares the line's baseline, any other is centered on the
    /// capital letters. Either is moved just far enough to stay inside the line.
    #[default]
    Auto,
    /// The first line of text inside stands on the line's baseline. An element without text
    /// stands on it with its bottom edge.
    Baseline,
    /// Like [`Baseline`](Self::Baseline), raised by this many logical pixels. A negative
    /// value lowers the element.
    Shift(f32),
    /// The top edge is at the top of the line.
    Top,
    /// The middle is halfway up the lowercase letters, as CSS `vertical-align: middle`.
    Middle,
    /// The bottom edge is at the bottom of the line.
    Bottom,
    /// Not in the line but at the side of the paragraph where lines start, and the text
    /// flows around it: a picture, or a big first letter. The top is at the first line
    /// that starts after its place in the text. Its margins keep the text away.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let letter = text("O").font_size(62.0).text_trim(TextTrim::Both).margin_right(8.0);
    /// let story = rich_text([
    ///     inline(letter).inline_align(InlineAlign::StartSide),
    ///     span("nce the tide was out, the whole village walked over the sand."),
    /// ])
    /// .text_trim(TextTrim::Top);
    /// ```
    StartSide,
    /// Like [`StartSide`](Self::StartSide) at the side where lines end.
    EndSide,
}

impl std::fmt::Debug for Run {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Run::Text { text, .. } => write!(f, "Text({text:?})"),
            Run::Element(element, _) => write!(f, "Element({element:?})"),
        }
    }
}

impl InlineAlign {
    /// What the box of the element keeps of this until its size is known. Layout replaces
    /// the numbers but not the kind, so the wish can be read again when the size changes.
    fn slot(self) -> BoxAlign {
        match self {
            Self::Auto => BoxAlign::CapHeight,
            Self::Baseline => BoxAlign::Raised {
                baseline: 0.0,
                by: 0.0,
            },
            Self::Shift(by) => BoxAlign::Raised { baseline: 0.0, by },
            Self::Top => BoxAlign::Top,
            Self::Middle => BoxAlign::Middle,
            Self::Bottom => BoxAlign::Bottom,
            Self::StartSide => BoxAlign::StartSide,
            Self::EndSide => BoxAlign::EndSide,
        }
    }
}

/// Plain text to be styled inside [`rich_text`].
pub fn span(text: impl Into<SharedStr>) -> TextRun {
    TextRun(Run::Text {
        text: text.into(),
        style: SpanStyle::default(),
        color: None,
        background: None,
        fill: None,
    })
}

/// An element that flows with the text like one large character at its own size. If it
/// holds text, that text shares the line's baseline; otherwise the element is centered
/// on the capital letters. It makes the line taller only if it is taller than the line.
/// [`inline_align`](TextRun::inline_align) puts it elsewhere. The text style methods do not
/// apply to it.
pub fn inline(element: impl IntoElement) -> TextRun {
    TextRun(Run::Element(
        Box::new(element.into_element()),
        InlineAlign::Auto,
    ))
}

impl TextRun {
    fn styled(mut self, change: impl FnOnce(&mut SpanStyle)) -> Self {
        if let Run::Text { style, .. } = &mut self.0 {
            change(style);
        }
        self
    }

    /// Places a small reading above or below the whole run of base text.
    pub fn ruby(self, reading: impl Into<Ruby>) -> Self {
        self.styled(|style| {
            let options = style.options.get_or_insert_with(Default::default);
            std::sync::Arc::make_mut(options).ruby = Some(reading.into());
        })
    }

    /// Repeats a small emphasis mark above or below this run.
    pub fn emphasis(self, emphasis: TextEmphasis) -> Self {
        self.styled(|style| {
            let options = style.options.get_or_insert_with(Default::default);
            std::sync::Arc::make_mut(options).emphasis = Some(emphasis);
        })
    }

    /// Where an [`inline`] element stands in its line. Every choice but
    /// [`InlineAlign::Auto`] is exact, so an element that reaches out of the line makes it
    /// taller. It means nothing for text; see [`text_baseline`](Self::text_baseline).
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let swatch = column().size(24.0).bg(Color::hex(0xb91c1c));
    /// let line = rich_text([span("Red "), inline(swatch).inline_align(InlineAlign::Baseline)]);
    /// ```
    pub fn inline_align(mut self, align: InlineAlign) -> Self {
        if let Run::Element(_, slot) = &mut self.0 {
            *slot = align;
        }
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.unfill();
        self.styled(|s| s.color = Some(color))
    }

    /// Fills this part with a color, gradient or picture, fitted to the box around the
    /// part: one gradient word in a headline. A [`color`](Self::color) set later wins
    /// again. A paragraph can have up to 254 filled parts.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let fill = linear_gradient(90.0, [Color::hex(0xf97316), Color::hex(0xdb2777)]);
    /// let line = rich_text([span("Paint the "), span("night").fill(fill)]).font_size(32.0);
    /// ```
    pub fn fill(mut self, fill: impl Into<Background>) -> Self {
        if let Run::Text { fill: slot, .. } = &mut self.0 {
            *slot = Some(Box::new(fill.into()));
        }
        self
    }

    fn unfill(&mut self) {
        if let Run::Text { fill, .. } = &mut self.0 {
            *fill = None;
        }
    }

    /// A color that follows a signal, memo or closure, such as a theme's accent.
    /// Only the color changes: the paragraph is neither rebuilt nor shaped to a
    /// new size, and a selection or scroll position stays.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    /// let cx = Scope::new_root();
    /// let accent = cx.signal(Color::hex(0x2563eb));
    /// let line = rich_text([span("Read the "), span("notes").color_rx(accent)]);
    /// ```
    pub fn color_rx(mut self, source: impl Reactive<Color>) -> Self {
        self.unfill();
        if let Run::Text { color, .. } = &mut self.0 {
            *color = Some(Box::new(move || source.get()));
        }
        self
    }

    /// A tint behind the run, such as for a mention or `code`. It wraps with the
    /// text and does not change its size.
    pub fn background(self, color: Color) -> Self {
        self.styled(|s| s.background = Some(color))
    }

    /// A [`background`](Self::background) that follows a signal, memo or closure.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    /// let cx = Scope::new_root();
    /// let wash = cx.signal(Color::hex(0xdbeafe));
    /// let line = rich_text([span("Hi "), span("@sam").background_rx(wash)]);
    /// ```
    pub fn background_rx(mut self, source: impl Reactive<Color>) -> Self {
        if let Run::Text { background, .. } = &mut self.0 {
            *background = Some(Box::new(move || source.get()));
        }
        self
    }

    pub fn weight(self, weight: u16) -> Self {
        self.styled(|s| s.weight = Some(weight))
    }

    pub fn bold(self) -> Self {
        self.weight(crate::style::weight::BOLD)
    }

    pub fn italic(self) -> Self {
        self.styled(|s| s.italic = Some(true))
    }

    pub fn size(self, size: f32) -> Self {
        self.styled(|s| s.size = Some(size))
    }

    pub fn family(self, family: impl Into<SharedStr>) -> Self {
        let family = family.into();
        self.styled(|s| s.family = Some(family))
    }

    pub fn underline(self) -> Self {
        self.underline_with(TextDecoration::default())
    }

    pub fn strikethrough(self) -> Self {
        self.strikethrough_with(TextDecoration::default())
    }

    /// Draws a line above this span.
    pub fn overline(self) -> Self {
        self.overline_with(TextDecoration::default())
    }

    /// Configures the line below this span.
    pub fn underline_with(self, decoration: TextDecoration) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).underline =
                Some(decoration);
        })
    }

    /// Configures the line through this span.
    pub fn strikethrough_with(self, decoration: TextDecoration) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default))
                .strikethrough = Some(decoration);
        })
    }

    /// Configures the line above this span.
    pub fn overline_with(self, decoration: TextDecoration) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).overline =
                Some(decoration);
        })
    }

    /// Raises, lowers or scales this span relative to the line baseline.
    pub fn text_baseline(self, baseline: TextBaseline) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).baseline =
                Some(baseline);
        })
    }

    /// Font width as a ratio, with 1.0 for normal width.
    pub fn font_width(self, value: f32) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).font_width =
                Some(value);
        })
    }

    /// OpenType features and their values for this run.
    pub fn font_features(self, value: impl Into<mara_text::FeatureSettings>) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default))
                .font_features = Some(value.into());
        })
    }

    /// Variable font axes for this run.
    pub fn font_variations(self, value: impl Into<mara_text::VariationSettings>) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default))
                .font_variations = Some(value.into());
        })
    }

    /// Whether the font size drives the optical size axis.
    pub fn optical_sizing(self, value: bool) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default))
                .optical_sizing = Some(value);
        })
    }

    /// Draws lowercase letters as small capitals.
    pub fn small_caps(self, value: bool) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).small_caps =
                Some(value);
        })
    }

    /// Extra space between words in this run.
    pub fn word_spacing(self, px: f32) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).word_spacing =
                Some(px);
        })
    }

    /// Distance between tab stops for tabs in this run.
    pub fn tab_width(self, px: f32) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).tab_width =
                Some(px);
        })
    }

    /// Changes the displayed letter case of this run.
    pub fn text_case(self, value: TextCase) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).case =
                Some(value);
        })
    }

    /// Where lines may break inside this run.
    pub fn line_breaks(self, value: LineBreaks) -> Self {
        self.styled(|s| {
            std::sync::Arc::make_mut(s.options.get_or_insert_with(Default::default)).breaks =
                Some(value);
        })
    }

    /// Keeps this run on one line, such as a name or a number with its unit.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let line = rich_text([span("The parcel weighs "), span("12 kg").no_break()]);
    /// ```
    pub fn no_break(self) -> Self {
        self.line_breaks(LineBreaks::Never)
    }

    pub fn letter_spacing(self, spacing: f32) -> Self {
        self.styled(|s| s.letter_spacing = Some(spacing))
    }

    /// Makes the run a link with this id, reported by
    /// [`on_link`](crate::Interactive::on_link).
    pub fn link(self, id: u64) -> Self {
        self.styled(|s| s.link = Some(id))
    }
}

/// The style and text of the run. A color that follows a signal is read once, and a fill or
/// an element does not count.
impl From<TextRun> for TextEnding {
    fn from(run: TextRun) -> Self {
        match run.0 {
            Run::Text {
                text,
                mut style,
                color,
                background,
                ..
            } => {
                style.color = color.map(|c| untrack(&*c)).or(style.color);
                style.background = background.map(|c| untrack(&*c)).or(style.background);
                TextEnding::Text(text, style.into())
            }
            Run::Element(..) => TextEnding::from(""),
        }
    }
}

/// An ending for cut text: the letters fade out over the last `width` logical pixels of
/// the line.
///
/// ```
/// use mara_ui::prelude::*;
/// let title = text("A headline too long for its card")
///     .text_wrap(false)
///     .text_ending(fade_out(32.0));
/// ```
pub fn fade_out(width: f32) -> TextEnding {
    TextEnding::Fade(width)
}

/// What a list of runs is made of.
struct Paragraph {
    content: RichText,
    /// One per inline box, in order.
    elements: Vec<Element>,
    /// Span index, where a color comes from and whether it is the background.
    colors: Vec<(usize, ColorSource, bool)>,
    /// The fills of spans, by paint group.
    fills: Vec<Background>,
}

fn paragraph(runs: impl IntoIterator<Item = TextRun>) -> Paragraph {
    let mut content = String::new();
    let mut spans = Vec::new();
    let mut boxes = Vec::new();
    let mut elements = Vec::new();
    let mut colors = Vec::new();
    let mut fills = Vec::new();
    for TextRun(run) in runs {
        match run {
            Run::Text {
                text,
                mut style,
                color,
                background,
                fill,
            } => {
                if let Some(fill) = fill
                    && let Some(group) = u8::try_from(fills.len() + 1)
                        .ok()
                        .filter(|&g| g < u8::MAX)
                        .and_then(NonZeroU8::new)
                {
                    style.paint_group = Some(group);
                    fills.push(*fill);
                }
                let start = content.len();
                content.push_str(&text);
                if let Some(color) = color {
                    colors.push((spans.len(), color, false));
                }
                if let Some(color) = background {
                    colors.push((spans.len(), color, true));
                }
                spans.push(Span {
                    range: start..content.len(),
                    style,
                });
            }
            // Its size is known once it is laid out.
            Run::Element(element, align) => {
                boxes.push(InlineBox {
                    index: content.len(),
                    id: elements.len() as u64,
                    width: 0.0,
                    height: 0.0,
                    align: align.slot(),
                });
                elements.push(*element);
            }
        }
    }
    let mut rich = RichText::from(content);
    rich.spans = spans;
    rich.boxes = boxes;
    Paragraph {
        content: rich,
        elements,
        colors,
        fills,
    }
}

fn follow_colors(scope: Scope, sink: &Sink, colors: Vec<(usize, ColorSource, bool)>) {
    for (span, source, background) in colors {
        let sink = sink.clone();
        scope.effect(move || {
            sink.send(NodeUpdate::SpanColor {
                span,
                color: source(),
                background,
            });
        });
    }
}

/// Several differently styled pieces that wrap as one paragraph. For content
/// that changes use [`rich_text_rx`]; for colors that change, such as with the
/// theme, [`TextRun::color_rx`] is enough.
pub fn rich_text(runs: impl IntoIterator<Item = TextRun>) -> Element {
    let Paragraph {
        content,
        elements,
        colors,
        fills,
    } = paragraph(runs);
    let mut element = Element::new(Kind::Text(content));
    element.children = elements;
    if !colors.is_empty() || !fills.is_empty() {
        element.inits.push(Box::new(move |cx: &MountCx| {
            let sink = cx.sink();
            if !fills.is_empty() {
                sink.send(NodeUpdate::SpanFills(fills.into()));
            }
            follow_colors(cx.scope, &sink, colors);
        }));
    }
    element
}

/// [`rich_text`] whose pieces follow signals: an edited message, a highlighted
/// search hit. `view` runs again when something it read changes, and the text
/// changes in place. Inline elements are built anew each time, so keep state
/// they need outside of them; read colors through [`TextRun::color_rx`] so that
/// a theme switch does not count as a change of content.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// let cx = Scope::new_root();
/// let query = cx.signal(String::from("map"));
/// let line = rich_text_rx(move || {
///     let hit = query.get();
///     [span("Found: "), span(hit).bold()]
/// });
/// ```
pub fn rich_text_rx<I: IntoIterator<Item = TextRun>>(view: impl Fn() -> I + 'static) -> Element {
    let mut element = Element::new(Kind::Text(RichText::default()));
    element.inits.push(Box::new(move |cx: &MountCx| {
        let sink = cx.sink();
        let owner = cx.scope;
        let mut current: Option<Scope> = None;
        owner.effect(move || {
            let runs: Vec<TextRun> = view().into_iter().collect();
            untrack(|| {
                if let Some(scope) = current.take() {
                    scope.dispose();
                }
                let scope = owner.child_scope();
                current = Some(scope);
                let Paragraph {
                    content,
                    elements,
                    colors,
                    fills,
                } = paragraph(runs);
                sink.send(NodeUpdate::Rich {
                    content,
                    elements,
                    scope,
                });
                sink.send(NodeUpdate::SpanFills(fills.into()));
                follow_colors(scope, &sink, colors);
            });
        });
    }));
    element
}
