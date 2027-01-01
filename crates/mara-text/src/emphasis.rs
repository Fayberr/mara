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

/// Reserve extra leading in both directions. The original baseline stays shared
/// with other spans on the line. An explicit line height is a lower bound.
pub(crate) fn height(height: LineHeight, size: f32) -> parley::LineHeight {
    let extra = size * 2.25;
    let original = match height {
        LineHeight::Normal => 0.0,
        LineHeight::Factor(f) => f * size,
        LineHeight::Px(px) => px,
    };
    parley::LineHeight::Absolute(extra.max(original))
}

struct Sign {
    style: SpanStyle,
    mark: EmphasisMark,
    size: f32,
    paint: PaintList,
    width: f32,
    rise: f32,
    fall: f32,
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
        let text = mark.custom().unwrap_or_default();
        let layout = probe.probe(text, &sign_style);
        let rise = layout.first_baseline().unwrap_or(0.0);
        let width = layout.width();
        let fall = (layout.height() - rise).max(0.0);
        let paint =
            PaintList::collect::<false>(&layout, 1, text, fonts, None, &mut None, Note::default());
        // Retain the source style as the cache key.
        style.background = None;
        Self {
            style,
            mark,
            size,
            paint,
            width,
            rise,
            fall,
        }
    }
}

/// Inputs for mapping displayed graphemes back to their styles.
pub(crate) struct Placement<'a> {
    pub layout: &'a crate::shape::ParleyLayout,
    pub source: &'a Source,
    pub map: &'a BoxMap,
    pub cuts: &'a Cuts,
    pub frame: Option<&'a crate::frame::Frame>,
    pub visible: usize,
}

pub(crate) fn paint(
    placement: Placement<'_>,
    shaper: &mut Shaper<'_>,
    fonts: &mut crate::fonts::FontRegistry,
    out: &mut PaintList,
) {
    let base = shaper.style.options.as_deref();
    let mut signs: Vec<Sign> = Vec::new();
    for (n, line) in placement.layout.lines().take(placement.visible).enumerate() {
        let m = line.metrics();
        let by = placement.frame.map_or(Point::ZERO, |f| f.shift(n));
        let mut x = by.x + m.offset + m.inline_min_coord;
        for run in line.runs() {
            let metrics = run.font_metrics();
            let size = run.font_size() * 0.5 / shaper.scale;
            for cluster in run.visual_clusters() {
                let advance = cluster.advance();
                let center = x + advance * 0.5;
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
                if let Some(shape) = emphasis.mark.shape() {
                    let radius = size * shaper.scale * 0.19;
                    let mark_baseline = by.y
                        + m.baseline
                        + match emphasis.position {
                            RubyPosition::Over => -metrics.ascent - radius,
                            RubyPosition::Under => metrics.descent + radius,
                        };
                    let ink = cluster.style().brush;
                    out.decorations.push(Decoration::emphasis(
                        shape,
                        ink.group,
                        ink.color,
                        Point::new(center, mark_baseline),
                        radius,
                    ));
                    continue;
                }
                span.background = None;
                let sign = match signs
                    .iter()
                    .position(|s| s.style == span && s.mark == emphasis.mark && s.size == size)
                {
                    Some(i) => &signs[i],
                    None => {
                        signs.push(Sign::new(span, emphasis.mark, size, shaper, fonts));
                        &signs[signs.len() - 1]
                    }
                };
                let x = center - sign.width * 0.5;
                let y = by.y
                    + m.baseline
                    + match emphasis.position {
                        RubyPosition::Over => -metrics.ascent - sign.fall - sign.rise,
                        RubyPosition::Under => metrics.descent,
                    };
                out.append_shifted(&sign.paint, Point::new(x, y));
                let bounds = Rect::new(x, y, sign.width, sign.rise + sign.fall).outset(2.0);
                out.shifted_bounds = out.shifted_bounds.union(bounds);
            }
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
            for sign in signs {
                let line = layout
                    .lines()
                    .iter()
                    .find(|line| sign < (line.top + line.height) * 1.25)
                    .expect("inside line");
                assert_eq!(sign > line.baseline * 1.25, below);
            }
        }
    }
}
