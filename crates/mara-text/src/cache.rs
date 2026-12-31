//! Two levels: shaping is kept per text and style, finished layouts per width on top of it.
//! A layout pass measures the same paragraph at several widths, and shaping is the costly part.

use crate::layout::TextLayout;
use crate::shape::ParleyLayout;
use crate::source::{BoxMap, Source};
use crate::types::{RichText, TextAlign, TextStyle, WrapStyle, hash_color};
use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

/// Layout memory grows with text length, so both caches are bounded by it.
const MAX_TEXT_BYTES: usize = 48 * 1024;
const MAX_ENTRIES: usize = 512;
/// A text past this is held apart from the others: counted with them, one
/// pasted message would push out every label, and each label would push out it.
const BIG_TEXT: usize = MAX_TEXT_BYTES / 4;
/// Such texts kept: one being edited and the version before it.
const MAX_BIG: usize = 2;
/// Calls of `layout_paragraphs` whose paragraphs are remembered. A field
/// measures, places and paints, at up to two widths.
const MAX_DOCUMENTS: usize = 4;

#[derive(Debug)]
pub(crate) struct ShapedText {
    pub source: Source,
    pub boxes: BoxMap,
    /// Not broken into lines.
    pub layout: ParleyLayout,
    /// In physical pixels.
    pub min_content: f32,
    pub empty: bool,
}

/// How a paragraph stands among others, see `layout_paragraphs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Part {
    /// The text ends in a newline whose empty line belongs to the next paragraph.
    pub hard_end: bool,
    /// Run right to left, for a paragraph with no direction of its own.
    pub rtl: bool,
}

/// What a finished layout depends on beyond the text and its style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Fit {
    max_width: Option<u32>,
    align: TextAlign,
    wrap_style: WrapStyle,
    max_lines: Option<u32>,
    ellipsis: bool,
    part: Part,
    paint: bool,
}

impl Fit {
    /// Shaping depends on the direction only.
    fn shaping(part: Part) -> Self {
        Self {
            part: Part {
                hard_end: false,
                ..part
            },
            ..Self::default()
        }
    }

    fn new(style: &TextStyle, max_width: Option<f32>, part: Part) -> Self {
        Self {
            max_width: max_width.map(f32::to_bits),
            align: style.align,
            wrap_style: style.wrap_style,
            max_lines: style.max_lines,
            ellipsis: style.ellipsis,
            part,
            paint: true,
        }
    }
}

#[derive(Debug)]
struct Entry<T> {
    text: RichText,
    style: TextStyle,
    scale: u32,
    fit: Fit,
    value: T,
    used: u64,
}

#[derive(Debug)]
struct Lru<T> {
    entries: HashMap<u64, Entry<T>>,
    /// Of the texts up to [`BIG_TEXT`].
    text_bytes: usize,
    big: usize,
}

impl<T> Default for Lru<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            text_bytes: 0,
            big: 0,
        }
    }
}

pub(crate) fn same_shaped_text(a: &RichText, b: &RichText) -> bool {
    fn spans(text: &RichText) -> impl Iterator<Item = &crate::Span> {
        text.spans.iter().filter(|s| s.style.has_shaping())
    }
    a.text == b.text && a.boxes == b.boxes && {
        let mut b = spans(b);
        spans(a).all(|a| {
            b.next()
                .is_some_and(|b| a.range == b.range && a.style.same_shaping(&b.style))
        }) && b.next().is_none()
    }
}

fn hash_decorations(options: Option<&crate::TextOptions>, h: &mut impl Hasher) {
    if let Some(options) = options {
        for decoration in options.decorations() {
            decoration.is_some().hash(h);
            if let Some(d) = decoration {
                (
                    d.style,
                    d.thickness.map(f32::to_bits),
                    d.offset.map(f32::to_bits),
                    d.skip_ink,
                )
                    .hash(h);
                if let Some(color) = d.color {
                    hash_color(color, h);
                }
            }
        }
    }
}

fn key(text: &RichText, style: &TextStyle, scale: u32, fit: Fit) -> u64 {
    let mut h = DefaultHasher::new();
    text.text.hash(&mut h);
    for span in &text.spans {
        let s = &span.style;
        if !fit.paint && !s.has_shaping() {
            continue;
        }
        span.range.hash(&mut h);
        if fit.paint {
            (s.underline, s.strikethrough).hash(&mut h);
            hash_decorations(s.options.as_deref(), &mut h);
        }
        for color in [s.color, s.background] {
            color.is_some().hash(&mut h);
            if let Some(color) = color {
                hash_color(color, &mut h);
            }
        }
        (s.weight, s.italic, s.link).hash(&mut h);
        s.paint_group.hash(&mut h);
        s.size.map(f32::to_bits).hash(&mut h);
        s.letter_spacing.map(f32::to_bits).hash(&mut h);
        s.family.hash(&mut h);
        if let Some(options) = &s.options {
            options.hash_shaping(&mut h);
        }
    }
    for b in &text.boxes {
        (b.index, b.id, b.width.to_bits(), b.height.to_bits()).hash(&mut h);
        b.align.hash(&mut h);
    }
    style.hash_shaping(&mut h);
    if fit.paint {
        hash_decorations(style.options.as_deref(), &mut h);
    }
    (scale, fit).hash(&mut h);
    h.finish()
}

impl<T: Clone> Lru<T> {
    fn get(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        scale: u32,
        fit: Fit,
        now: u64,
    ) -> Option<T> {
        let entry = self.entries.get_mut(&key(text, style, scale, fit))?;
        let same = entry.scale == scale
            && entry.fit == fit
            && if fit.paint {
                entry.style == *style && entry.text == *text
            } else {
                entry.style.same_shaping(style) && same_shaped_text(&entry.text, text)
            };
        same.then(|| {
            entry.used = now;
            entry.value.clone()
        })
    }

    fn insert(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        scale: u32,
        fit: Fit,
        value: T,
        now: u64,
    ) {
        let entry = Entry {
            text: text.clone(),
            style: style.clone(),
            scale,
            fit,
            value,
            used: now,
        };
        if let Some(old) = self.entries.insert(key(text, style, scale, fit), entry) {
            self.forget(old.text.text.len());
        }
        match text.text.len() {
            len if len > BIG_TEXT => self.big += 1,
            len => self.text_bytes += len,
        }
        if self.entries.len() > MAX_ENTRIES || self.text_bytes > MAX_TEXT_BYTES {
            self.evict(now);
        }
        if self.big > MAX_BIG {
            self.evict_big();
        }
    }

    fn forget(&mut self, len: usize) {
        if len > BIG_TEXT {
            self.big -= 1;
        } else {
            self.text_bytes -= len;
        }
    }

    fn remove(&mut self, key: u64) {
        if let Some(entry) = self.entries.remove(&key) {
            self.forget(entry.text.text.len());
        }
    }

    /// Drops the big texts not used for longest.
    fn evict_big(&mut self) {
        while self.big > MAX_BIG {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, e)| e.text.text.len() > BIG_TEXT)
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| *k);
            let Some(oldest) = oldest else {
                return;
            };
            self.remove(oldest);
        }
    }

    /// Drops the older half until both limits hold again, but never the newest entry.
    fn evict(&mut self, now: u64) {
        let small = self
            .entries
            .iter()
            .filter(|(_, e)| e.text.text.len() <= BIG_TEXT);
        let mut ages: Vec<_> = small.map(|(k, e)| (e.used, *k)).collect();
        ages.sort_unstable();
        for (used, k) in ages {
            let fits =
                self.entries.len() <= MAX_ENTRIES / 2 && self.text_bytes <= MAX_TEXT_BYTES / 2;
            if fits || used == now {
                break;
            }
            self.remove(k);
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Cache {
    shaped: Lru<Rc<ShapedText>>,
    layouts: Lru<TextLayout>,
    /// The paragraphs of recent documents, newest first. A long one has far
    /// more of them than the two caches above keep.
    documents: VecDeque<HashMap<u64, Entry<TextLayout>>>,
    clock: u64,
}

impl Cache {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    pub fn shaped(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        scale: f32,
        part: Part,
    ) -> Option<Rc<ShapedText>> {
        let now = self.tick();
        self.shaped
            .get(text, style, scale.to_bits(), Fit::shaping(part), now)
    }

    pub fn insert_shaped(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        scale: f32,
        part: Part,
        shaped: ShapedText,
    ) -> Rc<ShapedText> {
        let now = self.tick();
        let shaped = Rc::new(shaped);
        self.shaped.insert(
            text,
            style,
            scale.to_bits(),
            Fit::shaping(part),
            shaped.clone(),
            now,
        );
        shaped
    }

    pub fn layout(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
        part: Part,
    ) -> Option<TextLayout> {
        let now = self.tick();
        let fit = Fit::new(style, max_width, part);
        self.layouts.get(text, style, scale.to_bits(), fit, now)
    }

    /// Finds an already broken ellipsis candidate while ignoring decoration paint.
    /// Goes through all layouts, so it is only for decorated text with an ellipsis.
    pub fn layout_for_repaint(
        &self,
        text: &RichText,
        style: &TextStyle,
        width: Option<f32>,
        scale: f32,
        part: Part,
    ) -> Option<TextLayout> {
        let fit = Fit::new(style, width, part);
        self.layouts
            .entries
            .values()
            .find(|entry| {
                entry.fit == fit
                    && entry.scale == scale.to_bits()
                    && entry.style.same_shaping(style)
                    && crate::TextOptions::same_frame(
                        entry.style.options.as_deref(),
                        style.options.as_deref(),
                    )
                    && same_shaped_text(&entry.text, text)
            })
            .map(|entry| entry.value.clone())
    }

    pub fn insert_layout(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
        part: Part,
        layout: TextLayout,
    ) {
        let now = self.tick();
        let fit = Fit::new(style, max_width, part);
        self.layouts
            .insert(text, style, scale.to_bits(), fit, layout, now);
    }

    /// A paragraph of one of the recent documents, laid out as asked.
    pub fn paragraph(
        &self,
        text: &RichText,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
        part: Part,
    ) -> Option<TextLayout> {
        let fit = Fit::new(style, max_width, part);
        let scale = scale.to_bits();
        let at = key(text, style, scale, fit);
        let entry = self.documents.iter().find_map(|d| d.get(&at))?;
        let same = entry.scale == scale
            && entry.fit == fit
            && if fit.paint {
                entry.style == *style && entry.text == *text
            } else {
                entry.style.same_shaping(style) && same_shaped_text(&entry.text, text)
            };
        same.then(|| entry.value.clone())
    }

    /// Keeps the paragraphs of one document until a few others have come.
    pub fn remember_document<'a>(
        &mut self,
        paragraphs: impl Iterator<Item = (&'a RichText, Part, TextLayout)>,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) {
        let scale = scale.to_bits();
        let document: HashMap<_, _> = paragraphs
            .map(|(text, part, value)| {
                let fit = Fit::new(style, max_width, part);
                let entry = Entry {
                    text: text.clone(),
                    style: style.clone(),
                    scale,
                    fit,
                    value,
                    used: 0,
                };
                (key(text, style, scale, fit), entry)
            })
            .collect();
        // The same text laid out again takes no second place.
        self.documents.retain(|old| {
            old.len() != document.len() || !old.keys().all(|k| document.contains_key(k))
        });
        self.documents.push_front(document);
        self.documents.truncate(MAX_DOCUMENTS);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
