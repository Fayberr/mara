//! The elements that show the objects of a rich field: children of the element that
//! draws the text, which places each in the room the text left for it.

use super::model::Field;
use crate::style::token;
use crate::theme::Theme;
use mara_reactive::Signal;
use mara_text::TextObject;
use mara_ui::{Element, IntoElement, Styled, column, each, row, show, stack, text};
use std::collections::HashMap;
use std::rc::Rc;

pub(super) type ObjectView = Rc<dyn Fn(&TextObject) -> Element>;

#[derive(Clone, PartialEq)]
pub(super) struct ObjectItem {
    pub object: TextObject,
    /// Tells equal objects apart, so that each keeps its own element.
    pub nth: usize,
    pub selected: bool,
}

/// The objects on screen, in order.
pub(super) fn items(field: &Field) -> Vec<ObjectItem> {
    let document = field.editor.display_document();
    let selection = field.editor.display_selection();
    let mut seen: HashMap<&TextObject, usize> = HashMap::new();
    let selected = field.focused;
    document
        .objects()
        .map(|(at, object)| {
            let nth = seen.entry(object).or_default();
            let item = ObjectItem {
                object: object.clone(),
                nth: *nth,
                selected: selected && selection.contains(&at),
            };
            *nth += 1;
            item
        })
        .collect()
}

/// A pill with the plain form, for apps that give no view of their own.
pub(super) fn pill(theme: Signal<Theme>, object: &TextObject) -> Element {
    row()
        .padding((0.0, 4.0))
        .radius_rx(token(theme, |t| t.radius.sm))
        .bg_rx(token(theme, |t| t.colors.accent_subtle))
        .color_rx(token(theme, |t| t.colors.accent_text))
        .child(text(object.text.clone()))
}

pub(super) fn list(
    theme: Signal<Theme>,
    objects: Signal<Vec<ObjectItem>>,
    view: ObjectView,
) -> Element {
    each(
        objects,
        |item| (item.object.clone(), item.nth),
        move |_, item| {
            let shown = item.with_untracked(|i| view(&i.object));
            // The tint goes over the element, which may well be opaque.
            stack().child(shown).child(show(
                move || item.with(|i| i.selected),
                move |_| {
                    column()
                        .absolute()
                        .inset(0.0)
                        .radius_rx(token(theme, |t| t.radius.sm))
                        .bg_rx(token(theme, |t| t.colors.selection))
                        .into_element()
                },
            ))
        },
    )
}
