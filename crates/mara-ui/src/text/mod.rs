//! The one place mara-ui touches text: the layouts of each text node.

pub use mara_text::{
    BoxAlign, DecorationStyle, Direction, EmojiPresentation, EmphasisMark, FeatureSettings,
    FontPalette, FontSizeAdjust, HangingPunctuation, Hyphenator, InlineBox, LineBreaks, LineHeight,
    RichText, Ruby, RubyPosition, Span, SpanStyle, TextAlign, TextBaseline, TextCase, TextColumns,
    TextDecoration, TextEmphasis, TextEnding, TextFit, TextIndent, TextOptions, TextStyle,
    TextTrim, TextWrap, VariationSettings, WrapStyle, find_in_text, without_soft_hyphens,
};
pub(crate) use mara_text::{TextLayout, TextSystem};

mod shared;
pub(crate) use shared::SharedText;

use mara_text::{Constraints, PlacedBox};
use mara_types::Size;

/// How many measurements a node remembers: the unlimited one, its narrowest
/// and its width now.
const ANSWERS: usize = 3;

/// A measurement at one width limit.
#[derive(Clone, Copy, Default)]
struct Answer {
    /// `f32::INFINITY` for no limit.
    limit: f32,
    size: Size,
    baseline: f32,
}

/// Measurements made before, so that asking again breaks no lines.
#[derive(Default)]
struct Memo {
    /// The most recently used last.
    answers: [Answer; ANSWERS],
    len: u8,
    /// The same at every width.
    min_content: f32,
    /// How many lines the layout of the node was cut to for lack of height.
    cut_to: Option<u32>,
}

impl Memo {
    fn recall(&mut self, limit: f32) -> Option<Answer> {
        let len = usize::from(self.len);
        let answers = &mut self.answers[..len];
        let at = answers.iter().position(|a| a.limit == limit)?;
        answers[at..].rotate_left(1);
        answers.last().copied()
    }

    /// Adds an answer for a limit that is not remembered yet.
    fn record(&mut self, answer: Answer) {
        let len = usize::from(self.len);
        if len < ANSWERS {
            self.answers[len] = answer;
            self.len += 1;
            return;
        }
        // The unlimited answer holds at every window size, so the oldest other goes.
        let oldest = self.answers.iter().position(|a| a.limit.is_finite());
        self.answers[oldest.unwrap_or(0)..].rotate_left(1);
        self.answers[ANSWERS - 1] = answer;
    }
}

/// The measurements of a paragraph at one width limit.
pub(crate) struct Measured {
    size: Size,
    baseline: f32,
    min_content: f32,
    /// Only for text with inline boxes, whose places the lines say.
    boxed: Option<TextLayout>,
}

impl Measured {
    pub fn size(&self) -> Size {
        self.size
    }

    pub fn first_baseline(&self) -> f32 {
        self.baseline
    }

    pub fn min_content_width(&self) -> f32 {
        self.min_content
    }

    pub fn boxes(&self) -> &[PlacedBox] {
        self.boxed.as_ref().map_or(&[], |layout| layout.boxes())
    }
}

/// A text node's content and the one layout made of it.
///
/// [`TextSystem`] has its own cache, but it is bounded; this one keeps the shaped
/// paragraph of every node, however many there are, so that a new width only
/// breaks its lines again.
///
/// Every node of the tree is as large as this, so it stays small.
pub(crate) struct TextNode {
    pub content: RichText,
    layout: Option<TextLayout>,
    /// The width limit the lines of `layout` are for, `f32::INFINITY` for none.
    limit: f32,
    /// Whether the lines are the painted ones and not those of a measurement.
    fitted: bool,
    /// Only for text whose lines move with the width. It must go whenever
    /// `layout` does.
    memo: Option<Box<Memo>>,
}

/// Whether text in this style is cut to the height of its box.
pub(crate) fn cuts_to_height(style: &TextStyle) -> bool {
    let options = style.options.as_ref();
    options.is_some_and(|o| o.cut_to_height == Some(true))
}

fn same_width(a: f32, b: f32) -> bool {
    // Layout and paint derive the same width along different float paths.
    a == b || (a - b).abs() < 0.01
}

fn limit_of(max_width: Option<f32>) -> f32 {
    max_width.filter(|w| !w.is_nan()).unwrap_or(f32::INFINITY)
}

impl TextNode {
    pub fn new(content: RichText) -> Self {
        Self {
            content,
            layout: None,
            limit: f32::INFINITY,
            fitted: false,
            memo: None,
        }
    }

    /// How many layouts the node holds.
    #[cfg(test)]
    fn retained(&self) -> usize {
        usize::from(self.layout.is_some())
    }

    /// How many measurements the node remembers.
    #[cfg(test)]
    fn remembered(&self) -> usize {
        self.memo.as_ref().map_or(0, |memo| usize::from(memo.len))
    }

    /// Forgets the shaped text, after the content, style or scale changed.
    pub fn invalidate(&mut self) {
        self.layout = None;
        self.memo = None;
        self.fitted = false;
    }

    /// Updates the sizes reserved for inline elements.
    pub fn set_boxes(&mut self, boxes: &[InlineBox]) {
        if self.content.boxes != boxes {
            self.content.boxes = boxes.to_vec();
            self.invalidate();
        }
    }

    /// Forgets what was shaped for another scale or set of fonts.
    fn drop_stale(&mut self, system: &TextSystem, scale: f32) {
        let stale = |layout: &TextLayout| layout.scale() != scale || !system.is_current(layout);
        if self.layout.as_ref().is_some_and(stale) {
            self.invalidate();
        }
    }

    /// The layout with the lines of `max_width`.
    fn lines_at<const EXACT: bool>(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
        cut_to: Option<u32>,
    ) -> &TextLayout {
        let constraints = Constraints { max_width, scale };
        let limit = limit_of(max_width);
        let cut_before = self.memo.as_ref().and_then(|memo| memo.cut_to);
        if cut_before != cut_to {
            self.memo.get_or_insert_default().cut_to = cut_to;
        }
        let next = match self.layout.take() {
            Some(layout)
                if cut_before == cut_to
                    && if EXACT {
                        self.limit == limit
                    } else {
                        same_width(self.limit, limit)
                    } =>
            {
                layout
            }
            // A finite width can make trailing whitespace hang. A wider
            // line then needs its own measurement even if the runs still fit.
            Some(_) if limit > self.limit && self.content.text.ends_with(char::is_whitespace) => {
                self.fitted = false;
                self.limit = limit;
                system.layout(&self.content, style, constraints)
            }
            Some(layout) => {
                self.fitted = false;
                self.limit = limit;
                system.relayout(layout, &self.content, style, constraints)
            }
            None => {
                self.fitted = true;
                self.limit = limit;
                system.layout(&self.content, style, constraints)
            }
        };
        self.layout.insert(next)
    }

    /// Measures with a width limit.
    pub fn measure(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) -> Measured {
        self.drop_stale(system, scale);
        let limit = limit_of(max_width);
        // Places of inline boxes are not remembered.
        let plain = self.content.boxes.is_empty();
        if plain
            && let Some(memo) = &mut self.memo
            && let Some(answer) = memo.recall(limit)
        {
            return Measured {
                size: answer.size,
                baseline: answer.baseline,
                min_content: memo.min_content,
                boxed: None,
            };
        }
        let layout = self.lines_at::<true>(system, style, max_width, scale, None);
        let measured = Measured {
            size: layout.size(),
            baseline: layout.first_baseline(),
            min_content: layout.min_content_width(),
            boxed: (!plain).then(|| layout.clone()),
        };
        // A single line from the left serves other widths as it is, so there is
        // nothing to save by remembering it.
        let one_line = layout.lines().len() == 1
            && !layout.is_rtl()
            && !layout.is_truncated()
            && matches!(style.align, TextAlign::Start | TextAlign::Left);
        if plain && (self.memo.is_some() || !one_line) {
            let memo = self.memo.get_or_insert_default();
            memo.min_content = measured.min_content;
            memo.record(Answer {
                limit,
                size: measured.size,
                baseline: measured.baseline,
            });
        }
        measured
    }

    /// The layout at another width, for a look at its lines. What the node holds
    /// and shows stays as it is.
    pub fn peek(
        &self,
        system: &mut TextSystem,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) -> TextLayout {
        let constraints = Constraints { max_width, scale };
        match &self.layout {
            Some(layout)
                if same_width(self.limit, limit_of(max_width))
                    && layout.scale() == scale
                    && system.is_current(layout) =>
            {
                layout.clone()
            }
            // A copy is broken again, which shapes nothing.
            Some(layout) => system.relayout(layout.clone(), &self.content, style, constraints),
            None => system.layout(&self.content, style, constraints),
        }
    }

    /// The layout to paint and hit test in a content box `width` wide.
    ///
    /// Alignment is relative to the width limit, so anything but a single left
    /// aligned line is broken again at the final width.
    pub fn fit(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        width: f32,
        scale: f32,
    ) -> TextLayout {
        self.fit_cut(system, style, width, scale, None)
    }

    /// Like [`fit`](Self::fit) in a content box of `size`, which cuts the text to its height
    /// if the style says so.
    pub fn fit_in(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        size: Size,
        scale: f32,
    ) -> TextLayout {
        if !cuts_to_height(style) {
            return self.fit(system, style, size.width, scale);
        }
        // Lines are counted without an ending, which would only be made to be thrown away.
        let mut plain = style.clone();
        plain.ellipsis = false;
        let constraints = Constraints {
            max_width: Some(size.width.max(0.0)),
            scale,
        };
        let whole = system.layout(&self.content, &plain, constraints);
        // Layout hands out whole pixels, lines may be a fraction taller.
        let room = size.height + 0.5 / scale;
        let lines = whole.lines();
        let framed = style.options.as_ref().is_some_and(|o| o.frames());
        let fitting = if framed && whole.size().height > room {
            // How tall some of the lines are depends on how they are put into columns.
            let (mut fits, mut over) = (1, lines.len());
            while over - fits > 1 {
                let some = fits + (over - fits) / 2;
                plain.max_lines = u32::try_from(some).ok();
                let part = system.layout(&self.content, &plain, constraints);
                if part.size().height <= room {
                    fits = some;
                } else {
                    over = some;
                }
            }
            fits
        } else if framed {
            lines.len()
        } else {
            lines.partition_point(|l| l.top + l.height <= room).max(1)
        };
        if fitting >= lines.len() {
            return self.fit(system, style, size.width, scale);
        }
        let mut cut = style.clone();
        cut.max_lines = Some(u32::try_from(fitting).unwrap_or(u32::MAX));
        self.fit_cut(system, &cut, size.width, scale, cut.max_lines)
    }

    fn fit_cut(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        width: f32,
        scale: f32,
        cut_to: Option<u32>,
    ) -> TextLayout {
        self.drop_stale(system, scale);
        let layout = self
            .lines_at::<false>(system, style, Some(width.max(0.0)), scale, cut_to)
            .clone();
        self.fitted = true;
        layout
    }

    /// The height of the first line, the least that text cut to its height needs.
    pub fn first_line(
        &self,
        system: &mut TextSystem,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) -> f32 {
        let mut one = style.clone();
        (one.max_lines, one.ellipsis) = (Some(1), false);
        let layout = system.layout(&self.content, &one, Constraints { max_width, scale });
        layout.size().height
    }

    /// The layout last painted.
    pub fn shown(&self) -> Option<&TextLayout> {
        self.layout.as_ref().filter(|_| self.fitted)
    }
}

#[cfg(test)]
mod tests;
