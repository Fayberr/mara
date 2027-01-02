//! Moving a laid out paragraph to another width. Shaping does not depend on the
//! width, so only the lines are made again.

use crate::cache::{Part, same_shaped_text};
use crate::ellipsis::{FIT_EPSILON, line_width};
use crate::layout::{LayoutData, Repr, TextLayout};
use crate::source::{BoxMap, Source};
use crate::system::{TextSystem, usable};
use crate::types::{Constraints, RichText, TextAlign, TextStyle};
use std::sync::Arc;

/// What lines are broken from, apart from the runs themselves.
pub(crate) struct Paragraph<'a> {
    pub boxes: BoxMap,
    /// In physical pixels.
    pub min_content: f32,
    pub empty: bool,
    /// The text as it was shaped, when that is at hand.
    pub source: Option<&'a Source>,
}

impl TextSystem {
    /// The same result as [`layout`](Self::layout), made from a layout of the same paragraph
    /// at another width: its shaped text is broken into lines again instead of being shaped.
    ///
    /// Layouts with the same shaped text, scale and fonts can reuse their runs. A
    /// change in text or shaping properties starts with a fresh layout. A cut
    /// layout no longer holds the whole paragraph, so it is fetched from the
    /// cache or laid out again.
    ///
    /// ```
    /// use mara_text::{Constraints, TextStyle, TextSystem};
    /// let mut system = TextSystem::new();
    /// let (text, style) = ("one two three".into(), TextStyle::default());
    /// let wide = system.layout(&text, &style, Constraints::width(400.0));
    /// let narrow = system.relayout(wide, &text, &style, Constraints::width(40.0));
    /// assert!(narrow.lines().len() > 1);
    /// ```
    pub fn relayout(
        &mut self,
        previous: TextLayout,
        text: &RichText,
        style: &TextStyle,
        c: Constraints,
    ) -> TextLayout {
        if style
            .options
            .as_ref()
            .is_some_and(|options| options.fit.is_some())
        {
            return self.layout(text, style, c);
        }
        let (max_width, scale) = usable(c);
        let data = match previous.0 {
            Repr::One(data)
                if !data.cut
                    && data.fonts == self.fonts
                    && data.scale == scale
                    && data.style.same_shaping(style)
                    && data.text == text.text
                    && data.input.as_ref().map_or_else(
                        || {
                            text.boxes.is_empty()
                                && !text.spans.iter().any(|s| s.style.has_shaping())
                        },
                        |input| same_shaped_text(input, text),
                    )
                    && data.breaks_again(text, style) =>
            {
                data
            }
            _ => return self.layout(text, style, c),
        };
        if data.style == *style
            && data
                .input
                .as_ref()
                .map_or(text.spans.is_empty() && text.boxes.is_empty(), |input| {
                    **input == *text
                })
            && data.holds_at(style, max_width)
        {
            return TextLayout(Repr::One(data));
        }
        let part = Part::default();
        if let Some(layout) = self
            .layouts
            .cache
            .layout(text, style, max_width, scale, part)
        {
            return layout;
        }
        // Lines that nobody else holds are made again where they are.
        let (layout, boxes, min_content, empty, shared) = match Arc::try_unwrap(data) {
            Ok(d) => (d.layout, d.boxes_map, d.min_content, d.empty, false),
            Err(d) => {
                let boxes = d.boxes_map.clone();
                (d.layout.clone(), boxes, d.min_content, d.empty, true)
            }
        };
        let paragraph = Paragraph {
            boxes,
            min_content,
            empty,
            source: None,
        };
        let next = self.finish(layout, paragraph, text, style, max_width, scale, part);
        if shared {
            self.layouts
                .cache
                .insert_layout(text, style, max_width, scale, part, next.clone());
        }
        next
    }

    /// A paragraph of a document at another width, the way [`relayout`](Self::relayout) does it
    /// for a whole text. `style` is the one it was made with.
    pub(crate) fn refit(
        &mut self,
        layout: &TextLayout,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
        part: Part,
    ) -> TextLayout {
        let Repr::One(data) = &layout.0 else {
            return layout.clone();
        };
        if data.holds_at(style, max_width) {
            return layout.clone();
        }
        let plain;
        let text = match &data.input {
            Some(input) => &**input,
            None => {
                plain = RichText {
                    text: data.text.clone(),
                    ..RichText::default()
                };
                &plain
            }
        };
        let fitted = style.options.as_ref().is_some_and(|o| o.fit.is_some());
        if fitted || data.cut || !data.breaks_again(text, style) {
            return self.layout_apart(text, style, Constraints { max_width, scale }, part);
        }
        let paragraph = Paragraph {
            boxes: data.boxes_map.clone(),
            min_content: data.min_content,
            empty: data.empty,
            source: None,
        };
        self.finish(
            data.layout.clone(),
            paragraph,
            text,
            style,
            max_width,
            scale,
            part,
        )
    }

    /// Whether `layout` was made with the fonts this system has now.
    pub fn is_current(&self, layout: &TextLayout) -> bool {
        match &layout.0 {
            Repr::One(data) => data.fonts == self.fonts,
            Repr::Stack(stack) => stack.parts.iter().all(|p| self.is_current(&p.layout)),
        }
    }
}

impl LayoutData {
    /// Whether breaking the shaped text into lines again gives all that laying it out would.
    fn breaks_again(&self, text: &RichText, style: &TextStyle) -> bool {
        let reads_text = style.ellipsis || style.wrap_style == crate::WrapStyle::Pretty;
        !reads_text
            || (!crate::casing::requested(text, style)
                && self.boxes_map.tabs().is_empty()
                && self
                    .boxes_map
                    .extras
                    .as_ref()
                    .is_none_or(|e| e.ruby.is_empty())
                && !style.options.as_ref().is_some_and(|o| {
                    o.small_caps == Some(true)
                        || o.autospace == Some(true)
                        || o.font_size_adjust.is_some()
                        || o.emoji_presentation.is_some()
                        || o.hyphenator.is_some()
                })
                && !text.spans.iter().any(|s| {
                    s.style
                        .options
                        .as_ref()
                        .is_some_and(|o| o.small_caps == Some(true))
                }))
    }

    /// Whether these lines are also the ones of `max_width`: one line, left to right,
    /// starting at the left, whole and still fitting.
    fn holds_at(&self, style: &TextStyle, max_width: Option<f32>) -> bool {
        if !matches!(style.align, TextAlign::Start | TextAlign::Left)
            || self.truncated
            || self.visible != 1
            || self.layout.is_rtl()
            || self.frame.as_ref().is_some_and(|f| f.width.is_some())
        {
            return false;
        }
        // As the size is rounded. One that its own limit clamped is not what a wider
        // limit gives.
        let width = (line_width(&self.layout, 0) - FIT_EPSILON).max(0.0).ceil();
        self.size.width == width / self.scale
            && max_width.is_none_or(|max| width <= max * self.scale + FIT_EPSILON)
    }
}

#[cfg(test)]
mod tests {
    use crate::layout::{Repr, TextLayout};
    use crate::system::TextSystem;
    use crate::types::{Constraints, TextStyle};
    use std::sync::Arc;

    fn same_lines(a: &TextLayout, b: &TextLayout) -> bool {
        matches!((&a.0, &b.0), (Repr::One(a), Repr::One(b)) if Arc::ptr_eq(a, b))
    }

    #[test]
    fn one_line_that_still_fits_is_kept() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let (text, style) = ("tide and harbor".into(), TextStyle::default());
        let first = system.layout(&text, &style, Constraints::width(400.0));
        let content = first.size().width;
        for width in [900.0, content] {
            let next = system.relayout(first.clone(), &text, &style, Constraints::width(width));
            assert!(same_lines(&first, &next), "{width}");
        }
        let next = system.relayout(first.clone(), &text, &style, Constraints::default());
        assert!(same_lines(&first, &next), "unlimited");
        let narrow = Constraints::width(content - 1.0);
        let next = system.relayout(first.clone(), &text, &style, narrow);
        assert!(!same_lines(&first, &next));
        assert_eq!(next.lines().len(), 2);
    }
}

#[cfg(test)]
mod baseline_tests {
    use crate::{
        Constraints, RichText, SpanStyle, TextBaseline, TextOptions, TextPosition, TextStyle,
        TextSystem,
    };
    use std::sync::Arc;

    #[test]
    fn baseline_changes_are_shaped_and_carets_stay_on_the_line() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let style = TextStyle::default();
        let c = Constraints::default();
        let plain = RichText::from("H2O x2");
        let before = system.layout(&plain, &style, c);
        let rise = SpanStyle {
            options: Some(Arc::new(TextOptions {
                baseline: Some(TextBaseline::Superscript),
                ..Default::default()
            })),
            ..Default::default()
        };
        let styled = plain.with_span(1..2, rise.clone()).with_span(5..6, rise);
        let after = system.relayout(before.clone(), &styled, &style, c);
        assert_eq!(system.shaped_count(), 2);
        assert!(after.size().width < before.size().width);
        let caret = after.caret_rect(TextPosition::downstream(1));
        assert_eq!(caret.y, after.lines()[0].top);
        assert_eq!(caret.height, after.lines()[0].height);
        assert_eq!(after.selection_rects(1..2).len(), 1);
    }
}

#[cfg(test)]
mod spacing_tests {
    use crate::{Constraints, TextIndent, TextOptions, TextPosition, TextStyle, TextSystem};
    use std::sync::Arc;

    #[test]
    fn tab_stops_align_carets_and_selections_after_different_prefixes() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let style = TextStyle {
            options: Some(Arc::new(TextOptions {
                tab_width: Some(64.0),
                ..Default::default()
            })),
            ..Default::default()
        };
        let text = "a\tX\tY\nabc\tX\tY".into();
        for scale in [1.0, 1.25] {
            let layout = system.layout(
                &text,
                &style,
                Constraints {
                    max_width: Some(200.0),
                    scale,
                },
            );
            for byte in [2, 10] {
                assert!((layout.caret_rect(TextPosition::downstream(byte)).x - 64.0).abs() < 0.1);
                assert!(layout.selection_rects(byte - 1..byte)[0].width > 30.0);
            }
            for byte in [4, 12] {
                assert!((layout.caret_rect(TextPosition::downstream(byte)).x - 128.0).abs() < 0.1);
            }
            assert!(layout.boxes().is_empty());
        }
    }

    #[test]
    fn indents_take_width_and_word_spacing_changes_advance() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let c = Constraints::width(90.0);
        let text = "one two three four".into();
        let base = TextStyle::default();
        let plain = system.layout(&text, &base, c);
        let hanging = TextStyle {
            options: Some(Arc::new(TextOptions {
                word_spacing: Some(5.0),
                indent: Some(TextIndent::Hanging(15.0)),
                ..Default::default()
            })),
            ..base
        };
        let layout = system.relayout(plain, &text, &hanging, c);
        assert_eq!(system.shaped_count(), 2);
        assert_eq!(layout.lines()[0].x, 0.0);
        assert_eq!(layout.lines()[1].x, 15.0);
        assert!(layout.size().width <= 90.01);
    }
}
