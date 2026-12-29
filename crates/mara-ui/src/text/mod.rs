//! The one place mara-ui touches text: the layouts of each text node.

pub use mara_text::{
    BoxAlign, InlineBox, LineHeight, RichText, Span, SpanStyle, TextAlign, TextStyle, TextWrap,
    WrapStyle,
};
pub(crate) use mara_text::{TextLayout, TextSystem};

use mara_text::Constraints;

/// A text node's content and the layouts made of it.
///
/// [`TextSystem`] has its own cache, but it is bounded; this one keeps what the
/// node is currently showing, however many nodes there are.
pub(crate) struct TextNode {
    pub content: RichText,
    /// Keyed by the width limit asked for. After painting, only the painted one stays.
    layouts: Vec<(Option<f32>, TextLayout)>,
}

fn same_width(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        // Layout and paint derive the same width along different float paths.
        (Some(a), Some(b)) => (a - b).abs() < 0.01,
        (None, None) => true,
        _ => false,
    }
}

impl TextNode {
    pub fn new(content: RichText) -> Self {
        Self {
            content,
            layouts: Vec::new(),
        }
    }

    /// Forgets all layouts, after the content, style or scale changed.
    pub fn invalidate(&mut self) {
        self.layouts.clear();
    }

    /// Updates the sizes reserved for inline elements.
    pub fn set_boxes(&mut self, boxes: &[InlineBox]) {
        if self.content.boxes != boxes {
            self.content.boxes = boxes.to_vec();
            self.invalidate();
        }
    }

    /// Lays out with a width limit, for measuring.
    pub fn measure(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) -> TextLayout {
        const KEPT: usize = 3;
        if let Some((_, layout)) = self
            .layouts
            .iter()
            .find(|(width, _)| same_width(*width, max_width))
        {
            return layout.clone();
        }
        let constraints = Constraints { max_width, scale };
        let layout = system.layout(&self.content, style, constraints);
        if self.layouts.len() == KEPT {
            self.layouts.remove(0);
        }
        self.layouts.push((max_width, layout.clone()));
        layout
    }

    /// The layout to paint and hit test in a content box `width` wide.
    ///
    /// Alignment is relative to the width limit, so anything but left aligned
    /// text is laid out again at the final width. An unwrapped layout that
    /// fits is reused as it is.
    pub fn fit(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        width: f32,
        scale: f32,
    ) -> TextLayout {
        let width = width.max(0.0);
        let left = matches!(style.align, TextAlign::Start | TextAlign::Left);
        let reusable = self.layouts.iter().position(|(limit, layout)| {
            same_width(*limit, Some(width))
                || (limit.is_none()
                    && left
                    && !layout.is_rtl()
                    && !layout.is_truncated()
                    && layout.size().width <= width + 0.01)
        });
        let layout = match reusable {
            Some(index) => self.layouts.swap_remove(index),
            None => (Some(width), self.measure(system, style, Some(width), scale)),
        };
        self.layouts.clear();
        self.layouts.push(layout);
        self.layouts[0].1.clone()
    }

    /// The layout last painted.
    pub fn shown(&self) -> Option<&TextLayout> {
        match &self.layouts[..] {
            [(_, layout)] => Some(layout),
            _ => None,
        }
    }
}
