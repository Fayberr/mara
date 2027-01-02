//! Paragraphs laid out one by one and stacked, so that an edit shapes only the paragraph
//! it is in. What a document shares with the one laid out before it is taken over from there.

use crate::cache::Part as Mode;
use crate::layout::{LayoutData, Repr, TextLayout};
use crate::system::{TextSystem, usable};
use crate::types::{
    Constraints, InlineBox, LineInfo, PlacedBox, RichText, Span, TextAlign, TextPosition, TextStyle,
};
use mara_types::{Point, Rect, SharedStr, Size};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// Documents remembered: a field is laid out at up to two widths, and there may be two fields.
const MAX_DOCUMENTS: usize = 4;
/// Widths at which the same text is remembered.
const MAX_WIDTHS: usize = 2;

/// One paragraph of a [`Stack`].
#[derive(Debug)]
pub(crate) struct Part {
    pub layout: TextLayout,
    /// Where the paragraph starts in the whole text.
    pub start: usize,
    /// Its length without the newline that ends it.
    pub len: usize,
    /// In logical pixels from the top; a whole number of physical ones.
    pub top: f32,
    mode: Mode,
}

/// Paragraphs under each other, answering the questions one layout does.
#[derive(Debug)]
pub(crate) struct Stack {
    pub text: SharedStr,
    /// Never empty.
    pub parts: Vec<Part>,
    pub size: Size,
    pub min_content_width: f32,
    pub scale: f32,
    pub lines: Vec<LineInfo>,
    pub boxes: Vec<PlacedBox>,
}

/// A stack and what it was made from.
#[derive(Debug)]
struct Document {
    text: RichText,
    style: TextStyle,
    max_width: Option<f32>,
    scale: f32,
    stack: Arc<Stack>,
}

/// The stacks made last, newest first.
#[derive(Debug, Default)]
pub(crate) struct Documents(Vec<Document>);

/// An earlier document to take paragraphs from, and how many bytes at the start and at the
/// end of the text are the same in both.
struct Base {
    stack: Arc<Stack>,
    same_width: bool,
    plain: bool,
    head: usize,
    tail: usize,
}

impl Documents {
    fn find(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) -> Option<Arc<Stack>> {
        let at = self.0.iter().position(|d| {
            d.max_width == max_width && d.scale == scale && d.style == *style && d.text == *text
        })?;
        self.0[..=at].rotate_right(1);
        Some(self.0[0].stack.clone())
    }

    /// The document that shares most with `text`, one of the same width if there is a choice.
    fn base(
        &self,
        text: &RichText,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) -> Option<Base> {
        self.0
            .iter()
            .filter(|d| d.scale == scale && d.style == *style)
            .map(|d| {
                let (head, tail) = shared(text.text.as_bytes(), d.text.text.as_bytes());
                Base {
                    stack: d.stack.clone(),
                    same_width: d.max_width == max_width,
                    plain: d.text.spans.is_empty() && d.text.boxes.is_empty(),
                    head,
                    tail,
                }
            })
            .reduce(|best, next| {
                let worth = |b: &Base| (b.head + b.tail, b.same_width);
                if worth(&next) > worth(&best) {
                    next
                } else {
                    best
                }
            })
    }

    /// Keeps `new`. The version before an edit, given as `base`, makes room for it.
    fn remember(&mut self, new: Document, base: Option<&Base>) {
        if let Some(base) = base
            && base.same_width
            && (base.head + base.tail) * 2 >= new.text.text.len()
        {
            self.0.retain(|d| !Arc::ptr_eq(&d.stack, &base.stack));
        }
        let mut widths = 1;
        self.0.retain(|d| {
            let same = d.scale == new.scale && d.style == new.style && d.text == new.text;
            widths += usize::from(same);
            !same || widths <= MAX_WIDTHS
        });
        self.0.insert(0, new);
        self.0.truncate(MAX_DOCUMENTS);
    }
}

/// How many bytes two texts share at the start and, after those, at the end.
fn shared(a: &[u8], b: &[u8]) -> (usize, usize) {
    const STEP: usize = 64;
    fn count<'a>(pairs: impl Iterator<Item = (&'a [u8], &'a [u8])>, back: bool) -> usize {
        let mut same = 0;
        for (a, b) in pairs {
            if a == b {
                same += a.len();
                continue;
            }
            let pairs = a.iter().zip(b);
            return same
                + if back {
                    pairs.rev().take_while(|(a, b)| a == b).count()
                } else {
                    pairs.take_while(|(a, b)| a == b).count()
                };
        }
        same
    }
    let len = a.len().min(b.len());
    let head = count(a[..len].chunks(STEP).zip(b[..len].chunks(STEP)), false);
    let (a, b) = (&a[a.len() - (len - head)..], &b[b.len() - (len - head)..]);
    (head, count(a.rchunks(STEP).zip(b.rchunks(STEP)), true))
}

impl TextSystem {
    /// Like [`layout`](Self::layout), but each paragraph is shaped on its own, and those of the
    /// last documents are kept, so that changing one costs what that one costs. Meant for
    /// editing long text. Each paragraph also gets a direction of its own.
    ///
    /// With `max_lines`, `ellipsis`, columns or trimming set, this is the same as [`layout`](Self::layout).
    ///
    /// ```
    /// use mara_text::{Constraints, TextStyle, TextSystem};
    /// let mut system = TextSystem::new();
    /// let style = TextStyle::default();
    /// let layout =
    ///     system.layout_paragraphs(&"one\ntwo".into(), &style, Constraints::width(200.0));
    /// assert_eq!(layout.lines().len(), 2);
    /// ```
    pub fn layout_paragraphs(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        c: Constraints,
    ) -> TextLayout {
        if style.max_lines.is_some()
            || style.ellipsis
            || !text.text.contains('\n')
            || style.options.as_ref().is_some_and(|o| o.frames())
        {
            return self.layout(text, style, c);
        }
        let (max_width, scale) = usable(c);
        if let Some(known) = self.layouts.documents.find(text, style, max_width, scale) {
            return TextLayout(Repr::Stack(known));
        }
        let base = self.layouts.documents.base(text, style, max_width, scale);
        let paragraphs = split(text);
        let mut stack = self.stack(text, &paragraphs, style, c, base.as_ref());
        if c.max_width.is_none() && !matches!(style.align, TextAlign::Left) {
            // Alignment is relative to the longest line of all of them.
            let fitted = Constraints {
                max_width: Some(stack.size.width),
                ..c
            };
            let unaligned = Base {
                stack: Arc::new(stack),
                same_width: false,
                plain: text.spans.is_empty() && text.boxes.is_empty(),
                head: text.text.len(),
                tail: 0,
            };
            stack = self.stack(text, &paragraphs, style, fitted, Some(&unaligned));
        }
        let stack = Arc::new(stack);
        let document = Document {
            text: text.clone(),
            style: style.clone(),
            max_width,
            scale,
            stack: stack.clone(),
        };
        self.layouts.documents.remember(document, base.as_ref());
        TextLayout(Repr::Stack(stack))
    }

    fn stack(
        &mut self,
        rich: &RichText,
        paragraphs: &[Paragraph],
        style: &TextStyle,
        c: Constraints,
        base: Option<&Base>,
    ) -> Stack {
        let (max_width, scale) = usable(c);
        let plain = rich.spans.is_empty() && rich.boxes.is_empty();
        let source = base.map(|base| Source::new(rich, paragraphs, base, plain));
        let mut parts = Vec::with_capacity(paragraphs.len());
        let (mut lines, mut boxes) = (Vec::with_capacity(paragraphs.len()), Vec::new());
        let (mut width, mut min_content, mut top_px) = (0.0_f32, 0.0_f32, 0.0_f32);
        let mut rtl = false;
        for (i, p) in paragraphs.iter().enumerate() {
            let mode = Mode {
                hard_end: p.hard_end,
                // An empty line goes the way of the text above it.
                rtl: rtl && p.len == 0,
            };
            let kept = source.as_ref().and_then(|s| s.part(i, p, mode));
            let layout = match kept {
                Some(part) if base.is_some_and(|b| b.same_width) => part.layout.clone(),
                Some(part) => self.refit(&part.layout, style, max_width, scale, mode),
                None => self.layout_apart(&p.rich(rich), style, c, mode),
            };
            rtl = layout.is_rtl();

            let top = top_px / scale;
            let size = layout.size();
            width = width.max(size.width);
            min_content = min_content.max(layout.min_content_width());
            lines.extend(layout.lines().iter().map(|line| LineInfo {
                range: line.range.start + p.start..line.range.end + p.start,
                top: line.top + top,
                baseline: line.baseline + top,
                ..line.clone()
            }));
            boxes.extend(layout.boxes().iter().filter_map(|b| {
                let id = *p.ids.get(usize::try_from(b.id).ok()?)?;
                let rect = Rect::new(b.rect.x, b.rect.y + top, b.rect.width, b.rect.height);
                Some(PlacedBox { id, rect })
            }));
            // Line boxes are whole physical pixels; rounding only undoes the division.
            top_px += (size.height * scale).round();
            parts.push(Part {
                layout,
                start: p.start,
                len: p.len,
                top,
                mode,
            });
        }
        Stack {
            text: rich.text.clone(),
            parts,
            size: Size::new(width, top_px / scale),
            min_content_width: min_content,
            scale,
            lines,
            boxes,
        }
    }
}

/// Finds the paragraphs of a document in an earlier one.
struct Source<'a> {
    base: &'a Base,
    /// Neither document has spans or boxes.
    plain: bool,
    /// So many paragraphs at the start, and all from `after` on, stand where they stood.
    before: usize,
    after: usize,
    /// Those of the earlier document in between, by their text.
    between: HashMap<&'a str, usize>,
    text: &'a str,
    count: usize,
}

impl<'a> Source<'a> {
    fn new(rich: &'a RichText, paragraphs: &[Paragraph], base: &'a Base, plain: bool) -> Self {
        let text = rich.text.as_str();
        let old = &base.stack.parts;
        let before = paragraphs
            .iter()
            .zip(old)
            .take_while(|(p, o)| p.end() <= base.head && p.start == o.start && p.end() == o.end())
            .count();
        let (end, old_end) = (text.len(), base.stack.text.len());
        let after = paragraphs[before..]
            .iter()
            .rev()
            .zip(old[before..].iter().rev())
            .take_while(|(p, o)| {
                end - p.start <= base.tail
                    && end - p.start == old_end - o.start
                    && end - p.end() == old_end - o.end()
            })
            .count();
        let between = if before + after < paragraphs.len() {
            (before..old.len() - after)
                .map(|n| (&base.stack.text[old[n].start..old[n].end()], n))
                .collect()
        } else {
            HashMap::new()
        };
        Self {
            base,
            plain: plain && base.plain,
            before,
            after: paragraphs.len() - after,
            between,
            text,
            count: paragraphs.len(),
        }
    }

    /// What the earlier document has for paragraph `i`, if it looks the same there.
    fn part(&self, i: usize, p: &Paragraph, mode: Mode) -> Option<&'a Part> {
        let old = &self.base.stack.parts;
        let at = if i < self.before {
            i
        } else if i >= self.after {
            old.len() - (self.count - i)
        } else {
            *self.between.get(&self.text[p.start..p.end()])?
        };
        let part = old.get(at)?;
        (part.mode == mode && (self.plain || p.marked_like(part))).then_some(part)
    }
}

impl Part {
    /// Where the next paragraph starts, or the text ends.
    fn end(&self) -> usize {
        self.start + self.len + usize::from(self.mode.hard_end)
    }

    fn data(&self) -> Option<&LayoutData> {
        match &self.layout.0 {
            Repr::One(data) => Some(data),
            Repr::Stack(_) => None,
        }
    }
}

/// A paragraph of a [`RichText`].
struct Paragraph {
    start: usize,
    /// Without the newline that ends it.
    len: usize,
    hard_end: bool,
    /// Relative to the start of the paragraph, as the boxes are.
    spans: Vec<Span>,
    boxes: Vec<InlineBox>,
    /// The caller's ids of the boxes, which are numbered within the paragraph so that
    /// boxes coming or going elsewhere do not make it a different paragraph.
    ids: Vec<u64>,
}

impl Paragraph {
    fn end(&self) -> usize {
        self.start + self.len + usize::from(self.hard_end)
    }

    /// The paragraph on its own, with its newline.
    fn rich(&self, whole: &RichText) -> RichText {
        RichText {
            text: SharedStr::from(whole.text[self.start..self.end()].to_owned()),
            spans: self.spans.clone(),
            boxes: self.boxes.clone(),
        }
    }

    fn marked_like(&self, part: &Part) -> bool {
        part.data().is_some_and(|data| match &data.input {
            Some(input) => input.spans == self.spans && input.boxes == self.boxes,
            None => self.spans.is_empty() && self.boxes.is_empty(),
        })
    }
}

fn split(rich: &RichText) -> Vec<Paragraph> {
    let text = rich.text.as_str();
    let paragraph = |start, len, hard_end| Paragraph {
        start,
        len,
        hard_end,
        spans: Vec::new(),
        boxes: Vec::new(),
        ids: Vec::new(),
    };
    let mut paragraphs = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices('\n') {
        paragraphs.push(paragraph(start, at - start, true));
        start = at + 1;
    }
    paragraphs.push(paragraph(start, text.len() - start, false));

    // The paragraph a byte belongs to; the end of the text belongs to the last one.
    let holding = |paragraphs: &[Paragraph], index: usize| {
        paragraphs
            .partition_point(|p| p.start <= index)
            .saturating_sub(1)
    };
    for span in &rich.spans {
        let end = span.range.end.min(text.len());
        if span.range.start >= end {
            continue;
        }
        let first = holding(&paragraphs, span.range.start);
        let last = holding(&paragraphs, end - 1);
        for p in &mut paragraphs[first..=last] {
            p.spans.push(Span {
                range: span.range.start.max(p.start) - p.start..end.min(p.end()) - p.start,
                style: span.style.clone(),
            });
        }
    }
    let mut sorted: Vec<&InlineBox> = rich.boxes.iter().collect();
    sorted.sort_by_key(|b| b.index);
    for b in sorted {
        let index = b.index.min(text.len());
        let i = holding(&paragraphs, index);
        let p = &mut paragraphs[i];
        p.boxes.push(InlineBox {
            index: index - p.start,
            id: p.ids.len() as u64,
            ..*b
        });
        p.ids.push(b.id);
    }
    paragraphs
}

impl Stack {
    fn index_at(&self, index: usize) -> usize {
        self.parts
            .partition_point(|p| p.start <= index)
            .saturating_sub(1)
    }

    fn index_at_y(&self, y: f32) -> usize {
        self.parts.partition_point(|p| p.top <= y).saturating_sub(1)
    }

    pub fn part_at(&self, index: usize) -> &Part {
        &self.parts[self.index_at(index)]
    }

    /// The paragraphs that can show between two heights, or all of them.
    pub fn rows(&self, rows: Option<(f32, f32)>) -> &[Part] {
        let Some((top, bottom)) = rows else {
            return &self.parts;
        };
        // One more on either side, since glyphs may reach past their line.
        let first = self.index_at_y(top).saturating_sub(1);
        let last = (self.index_at_y(bottom) + 2).min(self.parts.len());
        &self.parts[first..last.max(first)]
    }

    fn local(&self, pos: TextPosition) -> (usize, TextPosition) {
        let i = self.index_at(pos.index);
        let index = pos.index - self.parts[i].start;
        (i, TextPosition::new(index, pos.affinity))
    }

    /// A position inside a paragraph as one in the whole text.
    fn global(&self, i: usize, pos: TextPosition) -> TextPosition {
        let part = &self.parts[i];
        TextPosition::new(part.start + pos.index.min(part.len), pos.affinity)
    }

    pub fn hit_test(&self, p: Point) -> TextPosition {
        let i = self.index_at_y(p.y);
        let part = &self.parts[i];
        let at = Point::new(p.x, p.y - part.top);
        self.global(i, part.layout.hit_test(at))
    }

    pub fn caret_rect(&self, pos: TextPosition) -> Rect {
        let (i, local) = self.local(pos);
        let part = &self.parts[i];
        let mut rect = part.layout.caret_rect(local);
        rect.y += part.top;
        rect
    }

    pub fn selection_rects(&self, range: Range<usize>) -> Vec<Rect> {
        let end = range.end.min(self.text.len());
        if range.start >= end {
            return Vec::new();
        }
        let (first, last) = (self.index_at(range.start), self.index_at(end));
        let mut rects = Vec::new();
        for part in &self.parts[first..=last] {
            let local = range.start.saturating_sub(part.start)..end.saturating_sub(part.start);
            rects.extend(part.layout.selection_rects(local).into_iter().map(|mut r| {
                r.y += part.top;
                r
            }));
        }
        rects
    }

    pub fn link_at(&self, p: Point) -> Option<u64> {
        let part = &self.parts[self.index_at_y(p.y)];
        part.layout.link_at(Point::new(p.x, p.y - part.top))
    }

    /// One step left or right on screen, crossing into the neighbor at either end.
    pub fn visual_step(&self, pos: TextPosition, right: bool) -> TextPosition {
        let (i, local) = self.local(pos);
        let part = &self.parts[i];
        let next = part.layout.visual_step(local, right);
        if next.index != local.index && next.index <= part.len {
            return self.global(i, next);
        }
        let forward = right != part.layout.is_rtl();
        match forward {
            true if i + 1 < self.parts.len() => TextPosition::downstream(self.parts[i + 1].start),
            false if i > 0 => {
                let before = &self.parts[i - 1];
                TextPosition::upstream(before.start + before.len)
            }
            _ => self.global(i, local),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::layout::{Repr, TextLayout};
    use crate::system::TextSystem;
    use crate::types::{Constraints, TextStyle};

    fn system() -> TextSystem {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        TextSystem::with_fonts_only(vec![font.to_vec()])
    }

    /// How many texts `lay_out` shaped.
    fn shaped(system: &mut TextSystem, lay_out: impl FnOnce(&mut TextSystem)) -> usize {
        let before = system.shaped_count;
        lay_out(system);
        system.shaped_count - before
    }

    /// An editor holding a pasted file: far more text and lines than the
    /// shared cache keeps.
    #[test]
    fn editing_a_long_document_shapes_only_the_edited_paragraph() {
        let mut system = system();
        let style = TextStyle::default();
        let width = Constraints::width(400.0);
        let mut text: String = (0..3000)
            .map(|i| format!("line {i} of a long pasted document\n"))
            .collect();
        system.layout_paragraphs(&text.clone().into(), &style, width);
        let again = shaped(&mut system, |s| {
            s.layout_paragraphs(&text.clone().into(), &style, width);
        });
        assert_eq!(again, 0, "nothing changed");
        text.insert(5, 'x');
        let edited = shaped(&mut system, |s| {
            s.layout_paragraphs(&text.into(), &style, width);
        });
        assert_eq!(edited, 1, "one paragraph changed");
    }

    #[test]
    fn a_document_at_another_width_shapes_nothing_and_shares_the_lines_that_fit() {
        let mut system = system();
        let style = TextStyle::default();
        let text: String = (0..300)
            .map(|i| match i % 3 {
                0 => format!("line {i}\n"),
                1 => "\n".to_owned(),
                _ => format!("line {i} is a good deal longer than all the others\n"),
            })
            .collect();
        let text = crate::types::RichText::from(text);
        let wide = system.layout_paragraphs(&text, &style, Constraints::width(600.0));
        let mut narrow = wide.clone();
        let again = shaped(&mut system, |s| {
            for width in [500.0, 200.0, 190.0, 180.0] {
                narrow = s.layout_paragraphs(&text, &style, Constraints::width(width));
            }
        });
        assert_eq!(again, 0);
        assert!(
            narrow.lines().len() > wide.lines().len(),
            "some are wrapped"
        );
        let parts = |layout: &TextLayout| match &layout.0 {
            Repr::Stack(stack) => stack.clone(),
            Repr::One(_) => panic!("several paragraphs"),
        };
        let (wide, narrow) = (parts(&wide), parts(&narrow));
        let same = wide
            .parts
            .iter()
            .zip(&narrow.parts)
            .filter(|(a, b)| matches!((&a.layout.0, &b.layout.0), (Repr::One(a), Repr::One(b)) if std::sync::Arc::ptr_eq(a, b)))
            .count();
        // The empty end of the text is measured by a space and broken again.
        assert_eq!(same, 200, "all others that are one line at both widths");
        assert_eq!(
            system.layouts.documents.0.len(),
            2,
            "two widths of one text"
        );
    }

    /// The version before an edit makes room, and the field beside it stays.
    #[test]
    fn two_edited_documents_do_not_push_each_other_out() {
        let mut system = system();
        let style = TextStyle::default();
        let mut texts = [
            "one\nfirst field\n".repeat(200),
            "two\nsecond\n".repeat(200),
        ];
        let widths = [300.0, 290.0];
        let lay_out = |s: &mut TextSystem, text: &String| {
            for width in widths {
                s.layout_paragraphs(&text.clone().into(), &style, Constraints::width(width));
            }
        };
        texts.iter().for_each(|text| lay_out(&mut system, text));
        let count = shaped(&mut system, |s| {
            for n in 0..10 {
                texts[0].insert(n, 'x');
                lay_out(s, &texts[0]);
            }
            lay_out(s, &texts[1]);
        });
        assert_eq!(count, 10, "one paragraph for each edit");
    }

    /// One paragraph past the cache's size, and any other text beside it, must
    /// not throw each other out.
    #[test]
    fn a_huge_paragraph_is_shaped_once_beside_other_text() {
        let mut system = system();
        let style = TextStyle::default();
        let huge: crate::types::RichText = "tide and harbor ".repeat(8000).into();
        let count = shaped(&mut system, |s| {
            for _ in 0..4 {
                s.layout(&huge, &style, Constraints::width(400.0));
                s.layout(&"Ag".into(), &style, Constraints::default());
            }
        });
        assert_eq!(count, 2, "each text once");
    }
}
