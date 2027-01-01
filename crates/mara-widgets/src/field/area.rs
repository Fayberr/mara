//! The multiline field, plain or rich.

use super::corner::{self, AreaResize};
use super::methods::common_methods;
use super::objects::{self, ObjectView};
use super::{Bound, Parts, parts};
use mara_reactive::{Reactive, Signal};
use mara_text::{Document, TextObject};
use mara_types::SharedStr;
use mara_ui::{Element, Interactive, IntoElement, StyleParts, Styled, column};
use std::cell::Cell;
use std::rc::Rc;

/// A multiline text field. Built by [`text_area`] or [`rich_text_area`].
pub struct TextArea {
    parts: Parts,
    resize: Option<AreaResize>,
}
common_methods!(TextArea);

/// A multiline text field that grows with its text up to a limit and then
/// scrolls. Enter starts a new line and Ctrl+Enter submits, unless
/// [`TextArea::submit_on_enter`] is set.
pub fn text_area(value: Signal<String>) -> TextArea {
    area(Bound::Text(value))
}

/// A [`text_area`] whose value is a [`Document`]: text with atomic objects such as
/// mentions and custom emoji, shown by [`TextArea::object_view`]. An object is one
/// step for the caret and one unit for deletion, copies as its plain text and pastes
/// back as itself inside the app. The callbacks get the plain text; read `value`
/// for the objects.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::{Document, TextObject, rich_text_area};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let mut greeting = Document::from("Hi ");
/// greeting.push_object(TextObject::new(1, 42, "@Sam"));
/// let draft = cx.signal(greeting);
/// let composer = rich_text_area(draft).submit_on_enter(true);
/// # });
/// ```
pub fn rich_text_area(value: Signal<Document>) -> TextArea {
    area(Bound::Document(value))
}

fn area(value: Bound) -> TextArea {
    let root = column()
        .padding((7.0, 9.0))
        .min_width(160.0)
        // Running text needs more air than a single line.
        .line_height(1.45);
    TextArea {
        parts: parts(value, root, true),
        resize: None,
    }
}

impl TextArea {
    /// As in a messenger: Enter runs [`on_submit`](Self::on_submit) and
    /// Shift+Enter starts a new line. While an input method is composing, Enter
    /// only accepts the composition.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_widgets::text_area;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let draft = cx.signal(String::new());
    /// let composer = text_area(draft)
    ///     .submit_on_enter(true)
    ///     .on_submit(move |_| draft.set(String::new()));
    /// # });
    /// ```
    pub fn submit_on_enter(mut self, on: bool) -> Self {
        self.parts.options.submit_on_enter = on;
        self
    }

    /// The fewest and most lines shown before a manual height is set.
    pub fn rows(mut self, min: usize, max: usize) -> Self {
        let min = min.max(1);
        self.parts.rows = (min, max.max(min));
        self
    }

    /// Puts a corner in the field that drags it to another size, also with the arrow keys
    /// while it has the keyboard. It gets no lower than the fewest [`rows`](Self::rows).
    /// A manual height stops automatic growth. Double-click the corner to restore
    /// the automatic size.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_widgets::{AreaResize, text_area};
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let notes = text_area(cx.signal(String::new())).resizable(AreaResize::Height);
    /// # });
    /// ```
    pub fn resizable(mut self, way: AreaResize) -> Self {
        self.resize = Some(way);
        self
    }

    /// What shows each object of a [`rich_text_area`]: any element or image. It
    /// flows with the text at its own size, its text on the baseline, or else
    /// centered on the capitals. The default is a pill with the plain text.
    pub fn object_view<E: IntoElement>(
        mut self,
        view: impl Fn(&TextObject) -> E + 'static,
    ) -> Self {
        let view: ObjectView = Rc::new(move |object| view(object).into_element());
        self.parts.object_view = Some(view);
        self
    }
}

impl IntoElement for TextArea {
    fn into_element(mut self) -> Element {
        let rich = self.parts.options.rich;
        let theme = self.parts.theme;
        let view = self.parts.object_view.take();
        let min_height = self
            .resize
            .filter(|way| way.height())
            .map(|_| Rc::new(Cell::new(0.0)));
        self.parts.resize_min_height = min_height.clone();
        let (root, mut text, link) = self.parts.build();
        let caret = link.field.borrow().caret;
        if rich {
            // After the completion's anchor, which the leaf expects first.
            let view = view.unwrap_or_else(|| Rc::new(move |o| objects::pill(theme, o)));
            text = text.child(objects::list(theme, link.objects, view));
        }
        match self.resize {
            None => root.child(super::clip(text, caret)),
            Some(way) => {
                let viewport = if way.height() {
                    super::filling_clip(text, caret)
                } else {
                    super::clip(text, caret)
                };
                // Keep the marks clear of a full last line at the corner.
                let root = root.child(viewport.margin_bottom(6.0));
                corner::add(root, way, &link.field, min_height, theme)
            }
        }
    }
}
