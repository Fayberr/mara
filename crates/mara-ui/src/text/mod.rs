//! The one place mara-ui touches text: the layouts of each text node.

pub use mara_text::{
    BoxAlign, InlineBox, LineHeight, RichText, Span, SpanStyle, TextAlign, TextStyle, TextWrap,
    WrapStyle,
};
pub(crate) use mara_text::{TextLayout, TextSystem};

use mara_text::Constraints;

/// A text node's content and the one layout made of it.
///
/// [`TextSystem`] has its own cache, but it is bounded; this one keeps the shaped
/// paragraph of every node, however many there are, so that a new width only
/// breaks its lines again.
pub(crate) struct TextNode {
    pub content: RichText,
    /// The layout and the width limit its lines are for.
    held: Option<(Option<f32>, TextLayout)>,
    /// Whether the lines are the painted ones and not those of a measurement.
    fitted: bool,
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
            held: None,
            fitted: false,
        }
    }

    /// How many layouts the node holds.
    #[cfg(test)]
    fn retained(&self) -> usize {
        usize::from(self.held.is_some())
    }

    /// Forgets the shaped text, after the content, style or scale changed.
    pub fn invalidate(&mut self) {
        self.held = None;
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
        let stale = |(_, layout): &(Option<f32>, TextLayout)| {
            layout.scale() != scale || !system.is_current(layout)
        };
        if self.held.as_ref().is_some_and(stale) {
            self.invalidate();
        }
    }

    /// The layout with the lines of `max_width`.
    fn lines_at(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) -> &TextLayout {
        let constraints = Constraints { max_width, scale };
        let next = match self.held.take() {
            Some((limit, layout)) if same_width(limit, max_width) => (limit, layout),
            Some((_, layout)) => {
                self.fitted = false;
                let layout = system.relayout(layout, &self.content, style, constraints);
                (max_width, layout)
            }
            None => {
                self.fitted = true;
                let layout = system.layout(&self.content, style, constraints);
                (max_width, layout)
            }
        };
        &self.held.insert(next).1
    }

    /// Lays out with a width limit, for measuring.
    pub fn measure(
        &mut self,
        system: &mut TextSystem,
        style: &TextStyle,
        max_width: Option<f32>,
        scale: f32,
    ) -> TextLayout {
        self.drop_stale(system, scale);
        self.lines_at(system, style, max_width, scale).clone()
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
        match &self.held {
            Some((limit, layout))
                if same_width(*limit, max_width)
                    && layout.scale() == scale
                    && system.is_current(layout) =>
            {
                layout.clone()
            }
            // A copy is broken again, which shapes nothing.
            Some((_, layout)) => system.relayout(layout.clone(), &self.content, style, constraints),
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
        self.drop_stale(system, scale);
        let width = Some(width.max(0.0));
        let layout = self.lines_at(system, style, width, scale).clone();
        self.fitted = true;
        layout
    }

    /// The layout last painted.
    pub fn shown(&self) -> Option<&TextLayout> {
        let held = self.held.as_ref().filter(|_| self.fitted);
        held.map(|(_, layout)| layout)
    }
}

#[cfg(test)]
mod tests;
