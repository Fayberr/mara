use crate::TextStyle;
use crate::shape::ParleyLayout;
use crate::source::{BoxMap, Source};
use icu_properties::{CodePointSetData, props::Emoji};
use icu_segmenter::GraphemeClusterSegmenter;
use mara_types::{Color, SharedStr};
use skrifa::{FontRef, MetadataProvider, string::StringId};
use std::sync::Arc;

/// Adjusts the size of fallback glyphs while preserving their source text.
#[derive(Clone, Debug, PartialEq)]
pub enum FontSizeAdjust {
    /// Match the x-height of the primary font whenever both faces report one.
    XHeight,
    /// Use the given size multiplier for glyphs shaped with the named family.
    Family(SharedStr, f32),
}

/// Chooses which presentation to request for emoji with both presentations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EmojiPresentation {
    /// Use the presentation in the source text.
    #[default]
    Default,
    /// Prefer monochrome text glyphs.
    Text,
    /// Prefer color emoji glyphs.
    Color,
}

/// A color font's base CPAL palette and optional replacements for individual entries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontPalette {
    /// Index in the font's CPAL table. An unavailable index uses palette zero.
    pub index: u16,
    /// Palette entry replacements.
    pub overrides: Arc<[(u16, Color)]>,
}

impl FontPalette {
    /// Uses an unmodified palette from the font.
    pub fn new(index: u16) -> Self {
        Self {
            index,
            overrides: Arc::default(),
        }
    }

    /// Replaces entries in the selected palette. Later entries win.
    pub fn with_colors(mut self, colors: impl Into<Arc<[(u16, Color)]>>) -> Self {
        self.overrides = colors.into();
        self
    }
}

pub(crate) fn emoji(source: &mut Source, map: &mut BoxMap, presentation: EmojiPresentation) {
    let selector = match presentation {
        EmojiPresentation::Text => '\u{fe0e}',
        EmojiPresentation::Color => '\u{fe0f}',
        EmojiPresentation::Default => return,
    };
    let set = CodePointSetData::new::<Emoji>();
    let mut starts = GraphemeClusterSegmenter::new()
        .segment_str(&source.text)
        .peekable();
    let mut points = Vec::new();
    while let Some(at) = starts.next() {
        let Some(&end) = starts.peek() else { break };
        let cluster = &source.text[at..end];
        let mut chars = cluster.chars();
        let Some(ch) = chars.next() else { continue };
        if chars.next().is_none() && set.contains(ch) && !matches!(ch, '0'..='9' | '#' | '*') {
            points.push(at);
        }
    }
    let changes = source.rewrite(|at, ch, _| {
        if points.binary_search(&at).is_ok() {
            return Some((String::from_iter([ch, selector]), None));
        }
        None
    });
    map.push_display(changes);
}

pub(crate) fn adjust(
    layout: &ParleyLayout,
    source: &mut Source,
    style: &TextStyle,
    adjust: &FontSizeAdjust,
) -> bool {
    let mut probe = layout.clone();
    probe.break_all_lines(None);
    let mut sizes = Vec::new();
    for run in probe
        .lines()
        .flat_map(|line| line.items())
        .filter_map(|item| match item {
            parley::PositionedLayoutItem::GlyphRun(run) => Some(run),
            _ => None,
        })
    {
        let shaped = run.run();
        let factor = match adjust {
            FontSizeAdjust::XHeight => {
                let to = run.span_metrics().x_height;
                shaped
                    .font_metrics()
                    .x_height
                    .filter(|&from| from > 0.0 && to > 0.0)
                    .map_or(1.0, |from| to / from)
            }
            FontSizeAdjust::Family(family, factor) => {
                let data = shaped.font();
                let matches = FontRef::from_index(data.data.as_ref(), data.index)
                    .ok()
                    .is_some_and(|face| {
                        [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME]
                            .into_iter()
                            .any(|id| {
                                face.localized_strings(id)
                                    .english_or_first()
                                    .is_some_and(|name| name.chars().eq(family.chars()))
                            })
                    });
                if matches { *factor } else { 1.0 }
            }
        };
        if factor.is_finite() && factor > 0.0 && (factor - 1.0).abs() > 0.001 {
            sizes.push((shaped.text_range(), factor));
        }
    }
    if sizes.is_empty() {
        return false;
    }
    sizes.sort_by_key(|(range, _)| range.start);
    source.rewrite(|at, ch, span| {
        let n = sizes.partition_point(|(range, _)| range.start <= at);
        let (range, factor) = sizes.get(n.checked_sub(1)?)?;
        range.contains(&at).then(|| {
            (
                ch.to_string(),
                Some(span.size.unwrap_or(style.size) * factor),
            )
        })
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Constraints, TextOptions, TextSystem};
    use mara_scene::{FixedSize, GlyphFormat, GlyphMode, GlyphSource, Op, Scene};
    use mara_types::Point;

    #[test]
    fn color_options_keep_separate_cached_glyphs() {
        let font = include_bytes!("../../../assets/test-fonts/NotoColorEmoji-COLRv1.ttf");
        let mut text = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let input = "🌈".into();
        let style = TextStyle {
            family: "Noto Color Emoji".into(),
            size: 32.0,
            ..TextStyle::default()
        };
        let mut render = |options| {
            let style = TextStyle {
                options,
                ..style.clone()
            };
            let layout = text.layout(&input, &style, Constraints::default());
            assert_eq!(layout.text(), "🌈");
            let mut scene = Scene::new((60, 60), Color::WHITE);
            layout.paint(Point::ZERO, &mut scene);
            let key = scene
                .ops()
                .iter()
                .find_map(|op| match op {
                    Op::Glyphs(run) => Some(run.glyph_key(
                        run.glyphs[0].id,
                        FixedSize::from_px(32.0),
                        0,
                        GlyphMode::Gray,
                    )),
                    _ => None,
                })
                .expect("one emoji glyph");
            let bitmap = text.rasterize(&key).expect("emoji rasterizes");
            (key, bitmap)
        };
        let (key, default) = render(None);
        let (recolored, custom) = render(Some(Arc::new(TextOptions {
            font_palette: Some(FontPalette::new(0).with_colors([(7, Color::BLACK)])),
            ..TextOptions::default()
        })));
        let (_, mono) = render(Some(Arc::new(TextOptions {
            emoji_presentation: Some(EmojiPresentation::Text),
            ..TextOptions::default()
        })));
        assert_ne!(key.font, recolored.font);
        assert_eq!(default.format, GlyphFormat::Bgra);
        assert_ne!(default.data, custom.data);
        assert_ne!(mono.format, GlyphFormat::Bgra);
        assert!(!mono.data.is_empty());
    }
}
