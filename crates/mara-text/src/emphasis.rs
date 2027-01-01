//! Mark placement uses Parley's grapheme advances, including the split advance of
//! ligatures. This keeps wrapping, selection and the accessible text independent.

use crate::decoration::{Decoration, SignShape};
use crate::paint::{Note, PaintList};
use crate::shape::Shaper;
use crate::source::{BoxMap, Cuts, Source};
use crate::{LineHeight, RubyPosition, SpanStyle, TextBaseline, TextOptions, TextStyle};
use mara_types::{Point, Rect, SharedStr};
use std::sync::Arc;

/// Which sign to repeat over or under the letters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum EmphasisMark {
    /// Filled dot.
    #[default]
    Dot,
    /// Hollow circle.
    Circle,
    /// Filled sesame mark.
    Sesame,
    /// The first grapheme of this string, drawn in the current font.
    Custom(SharedStr),
}

impl EmphasisMark {
    pub(crate) fn custom(&self) -> Option<&str> {
        let Self::Custom(value) = self else {
            return None;
        };
        let end = icu_segmenter::GraphemeClusterSegmenter::new()
            .segment_str(value)
            .nth(1)?;
        Some(&value[..end])
    }

    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Dot => Some("\u{2022}"),
            Self::Circle => Some("\u{25cb}"),
            Self::Sesame => Some("\u{fe45}"),
            Self::Custom(_) => self.custom(),
        }
    }

    fn shape(&self) -> Option<SignShape> {
        match self {
            Self::Dot => Some(SignShape::Dot),
            Self::Circle => Some(SignShape::Circle),
            Self::Sesame => Some(SignShape::Sesame),
            Self::Custom(_) => None,
        }
    }
}

/// A sign repeated on each non-space grapheme of the text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextEmphasis {
    /// What to draw.
    pub mark: EmphasisMark,
    /// The side of the letters where the sign is drawn.
    pub position: RubyPosition,
}

impl TextEmphasis {
    /// Places the chosen sign over each base grapheme.
    pub fn new(mark: EmphasisMark) -> Self {
        Self {
            mark,
            position: RubyPosition::Over,
        }
    }

    /// Places the sign under each base grapheme.
    pub fn under(mut self) -> Self {
        self.position = RubyPosition::Under;
        self
    }
}

pub(crate) fn get<'a>(
    local: Option<&'a TextOptions>,
    base: Option<&'a TextOptions>,
) -> Option<&'a TextEmphasis> {
    local
        .and_then(|o| o.emphasis.as_ref())
        .or_else(|| base?.emphasis.as_ref())
}

struct Sign {
    style: SpanStyle,
    mark: EmphasisMark,
    size: f32,
    paint: PaintList,
    center: f32,
    rise: f32,
    fall: f32,
    shape: Option<SignShape>,
}

impl Sign {
    fn new(
        mut style: SpanStyle,
        mark: EmphasisMark,
        size: f32,
        shaper: &mut Shaper<'_>,
        fonts: &mut crate::fonts::FontRegistry,
    ) -> Self {
        let root = TextStyle {
            size,
            line_height: LineHeight::Normal,
            letter_spacing: 0.0,
            options: shaper.style.options.as_ref().map(|options| {
                Arc::new(TextOptions {
                    emphasis: None,
                    indent: None,
                    ..(**options).clone()
                })
            }),
            ..shaper.style.clone()
        };
        let mut sign_style = style.clone();
        sign_style.size = Some(size);
        sign_style.letter_spacing = Some(0.0);
        let options = sign_style.options.get_or_insert_with(Default::default);
        Arc::make_mut(options).baseline = Some(TextBaseline::Normal);
        Arc::make_mut(options).emphasis = None;
        let mut probe = Shaper {
            style: &root,
            fcx: shaper.fcx,
            lcx: shaper.lcx,
            lines: shaper.lines,
            scale: shaper.scale,
            extras: None,
            placed: Default::default(),
        };
        let text = mark.text().unwrap_or_default();
        let layout = probe.probe(text, &sign_style);
        let mut glyphs = layout
            .get(0)
            .into_iter()
            .flat_map(|line| line.items())
            .filter_map(|item| match item {
                parley::PositionedLayoutItem::GlyphRun(run) => Some(run),
                _ => None,
            });
        let (rise, fall, center, shape) =
            match glyphs.next().filter(|run| run.glyphs().any(|g| g.id != 0)) {
                Some(run) => {
                    let base_run = run.run();
                    let (rise, fall) = crate::annotation::normalized_em(&base_run);
                    let center = glyph_center(&run).unwrap_or(layout.width() * 0.5);
                    (rise, fall, center, None)
                }
                None => {
                    let radius = size * shaper.scale;
                    (radius * 0.8, radius * 0.2, 0.0, mark.shape())
                }
            };
        let mut paint = PaintList::default();
        if shape.is_none() {
            paint = PaintList::collect::<false>(
                &layout,
                1,
                text,
                fonts,
                None,
                &mut None,
                Note::default(),
            );
        }
        style.background = None;
        Self {
            style,
            mark,
            size,
            paint,
            center,
            rise,
            fall,
            shape,
        }
    }
}

fn glyph_center(run: &parley::layout::GlyphRun<'_, crate::shape::Ink>) -> Option<f32> {
    use skrifa::{
        FontRef, GlyphId, MetadataProvider,
        instance::{LocationRef, Size},
    };
    let shaped = run.run();
    let font = shaped.font();
    let font = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
    let coords: Vec<_> = shaped
        .normalized_coords()
        .iter()
        .map(|c| skrifa::instance::NormalizedCoord::from_bits(c.to_bits()))
        .collect();
    let glyphs = font.glyph_metrics(Size::new(shaped.font_size()), LocationRef::new(&coords));
    let glyph = run.positioned_glyphs().next()?;
    let bounds = glyphs.bounds(GlyphId::new(glyph.id.into()))?;
    Some(glyph.x + (bounds.x_min.floor() + bounds.x_max.ceil()) * 0.5)
}

/// Inputs for mapping displayed graphemes back to their styles.
pub(crate) struct Placement<'a> {
    pub layout: &'a crate::shape::ParleyLayout,
    pub source: &'a Source,
    pub map: &'a BoxMap,
    pub cuts: &'a Cuts,
    pub visible: usize,
}

pub(crate) struct Marks {
    signs: Vec<Sign>,
    marks: Vec<PlacedMark>,
}

struct PlacedMark {
    line: usize,
    sign: usize,
    center: f32,
    baseline: f32,
    ink: crate::shape::Ink,
}

pub(crate) fn place(
    placement: Placement<'_>,
    shaper: &mut Shaper<'_>,
    fonts: &mut crate::fonts::FontRegistry,
    extents: &mut [crate::annotation::Extents],
) -> Marks {
    let base = shaper.style.options.as_deref();
    let mut signs: Vec<Sign> = Vec::new();
    let mut marks = Vec::new();
    for (n, line) in placement.layout.lines().take(placement.visible).enumerate() {
        let mut items = line
            .items()
            .filter_map(|item| match item {
                parley::PositionedLayoutItem::GlyphRun(run) => Some(run),
                _ => None,
            })
            .peekable();
        for run in line.runs() {
            while items
                .peek()
                .is_some_and(|item| item.run().index() < run.index())
            {
                items.next();
            }
            let Some(first) = items
                .peek()
                .filter(|item| item.run().index() == run.index())
            else {
                continue;
            };
            let baseline = first.baseline();
            let shift = baseline - line.metrics().baseline;
            let (ascent, descent) = crate::annotation::em_box_for_run(&run);
            let size = run.font_size() * 0.5 / shaper.scale;
            let mut x = first.offset();
            for cluster in run.visual_clusters() {
                let advance = cluster.advance();
                let mid = x + advance * 0.5;
                x += advance;
                let at = cluster.text_range().start;
                if advance <= 0.0 || placement.cuts.in_mark(at) {
                    continue;
                }
                let index = placement.map.untransform(placement.cuts.paint_index(at));
                let Some(ch) = placement
                    .source
                    .text
                    .get(index..)
                    .and_then(|s| s.chars().next())
                else {
                    continue;
                };
                if ch.is_whitespace()
                    || ch.is_control()
                    || matches!(ch, crate::source::BOX_CHAR | '\u{AD}')
                {
                    continue;
                }
                let mut span = placement.source.style_at(index);
                let Some(emphasis) = get(span.options.as_deref(), base).cloned() else {
                    continue;
                };
                span.background = None;
                let spacing = span.letter_spacing.unwrap_or(shaper.style.letter_spacing);
                let center = mid - spacing * shaper.scale * 0.5;
                let index = signs
                    .iter()
                    .position(|s| s.style == span && s.mark == emphasis.mark && s.size == size)
                    .unwrap_or_else(|| {
                        let index = signs.len();
                        signs.push(Sign::new(span, emphasis.mark, size, shaper, fonts));
                        index
                    });
                let sign = &signs[index];
                let (y, extent) = match emphasis.position {
                    RubyPosition::Over => {
                        (-(ascent + sign.fall).ceil(), ascent + sign.rise + sign.fall)
                    }
                    RubyPosition::Under => (
                        (descent + sign.rise).ceil(),
                        descent + sign.rise + sign.fall + shift,
                    ),
                };
                extents[n].include(emphasis.position, extent.round());
                marks.push(PlacedMark {
                    line: n,
                    sign: index,
                    center,
                    baseline: baseline + y,
                    ink: cluster.style().brush,
                });
            }
        }
    }
    Marks { signs, marks }
}

impl Marks {
    pub fn paint(self, scale: f32, frame: Option<&crate::frame::Frame>, out: &mut PaintList) {
        for mark in self.marks {
            let sign = &self.signs[mark.sign];
            let by = frame.map_or(Point::ZERO, |f| f.shift(mark.line));
            let x = by.x + mark.center;
            let y = by.y + mark.baseline;
            let px = sign.size * scale;
            if let Some(shape) = sign.shape {
                let (offset, radius) = match shape {
                    SignShape::Dot => (0.36, 0.15),
                    SignShape::Circle => (0.29, 0.23),
                    SignShape::Sesame => (0.39, 0.19),
                };
                out.decorations.push(Decoration::emphasis(
                    shape,
                    mark.ink.group,
                    mark.ink.color,
                    Point::new(x, y - px * offset),
                    px * radius,
                ));
                continue;
            }
            let start = out.runs.len();
            let baseline = sign.paint.runs.first().map_or(0.0, |run| run.baseline);
            out.append_shifted(&sign.paint, Point::new(x - sign.center, y - baseline));
            for run in &mut out.runs[start..] {
                run.group = mark.ink.group;
                run.color = mark.ink.color;
            }
            let bounds =
                Rect::new(x - px, y - sign.rise, px * 2.0, sign.rise + sign.fall).outset(2.0);
            out.shifted_bounds = out.shifted_bounds.union(bounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Constraints, RichText, TextSystem};
    use mara_scene::{Op, Scene};
    use mara_types::Color;

    #[test]
    fn emphasis_marks_each_grapheme_and_preserves_line_breaks() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let input = RichText::from("a\u{301} ff z");
        let mut style = TextStyle::default();
        let size = style.size;
        let width = Constraints::width(29.0).scaled(1.25);
        let plain = system.layout(&input, &style, width);
        for emphasis in [
            TextEmphasis::new(EmphasisMark::Dot),
            TextEmphasis::new(EmphasisMark::Circle).under(),
            TextEmphasis::new(EmphasisMark::Sesame),
            TextEmphasis::new(EmphasisMark::Custom("*more".into())),
        ] {
            let below = emphasis.position == RubyPosition::Under;
            style.options = Some(Arc::new(TextOptions {
                emphasis: Some(emphasis),
                ..Default::default()
            }));
            let layout = system.layout(&input, &style, width);
            assert_eq!(layout.text(), input.text.as_str());
            assert_eq!(layout.size().width, plain.size().width);
            assert!(layout.size().height > plain.size().height);
            assert!(
                layout
                    .lines()
                    .iter()
                    .map(|l| &l.range)
                    .eq(plain.lines().iter().map(|l| &l.range))
            );
            let mut scene = Scene::new((80, 140), Color::WHITE);
            layout.paint(Point::ZERO, &mut scene);
            let signs: Vec<f32> = scene
                .ops()
                .iter()
                .filter_map(|op| match op {
                    Op::Glyphs(run) if run.size == size * 0.5 * 1.25 => Some(run.glyphs[0].y),
                    Op::Path(path) => path.path.bounds().map(|b| b.y + b.height * 0.5),
                    _ => None,
                })
                .collect();
            assert_eq!(signs.len(), 4);
            let mut signs = signs.into_iter();
            let graphemes = icu_segmenter::GraphemeClusterSegmenter::new();
            for line in layout.lines() {
                let text = &input.text[line.range.clone()];
                let boundaries: Vec<_> = graphemes.segment_str(text).collect();
                for range in boundaries.windows(2) {
                    if text[range[0]..range[1]].trim().is_empty() {
                        continue;
                    }
                    let sign = signs.next().expect("mark for each base grapheme");
                    assert_eq!(sign > line.baseline * 1.25, below);
                }
            }
            assert!(signs.next().is_none());
        }
    }
}
