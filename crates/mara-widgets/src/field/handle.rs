//! Reaching a field from code: typing at its caret and reading or moving the
//! selection, for an emoji picker, a "mention" button or a command in a menu.

use super::{Bound, Link, editor_to_plain_offset, plain_to_editor_offset};
use mara_reactive::{Scope, Signal, untrack, with_owner};
use mara_text::{Document, TextObject};
use std::ops::Range;
use std::rc::Rc;

/// A text field, from code. Make one with
/// [`cx.text_handle()`](TextHandleExt::text_handle) and give it to a field with
/// its `handle` method.
///
/// Positions are byte offsets in the field's plain text, which is the bound
/// string, or [`Document::plain_text`] for a rich field. Changes made here
/// reach the bound signal and `on_change` as typing does, keep to
/// `max_length` and can be undone. Without a mounted field every method does
/// nothing.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_widgets::{TextHandleExt, button, text_area};
///
/// fn composer(cx: Scope) -> Element {
///     let draft = cx.signal(String::new());
///     let field = cx.text_handle();
///     column()
///         .child(text_area(draft).handle(field))
///         .child(button("Party").on_click(move || {
///             field.insert("\u{1F389}");
///             field.focus();
///         }))
/// }
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TextHandle {
    link: Signal<Option<Link>>,
}

impl std::fmt::Debug for TextHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextHandle").finish_non_exhaustive()
    }
}

/// Makes [`TextHandle`]s.
pub trait TextHandleExt {
    /// A handle owned by this scope.
    fn text_handle(self) -> TextHandle;
}

impl TextHandleExt for Scope {
    #[track_caller]
    fn text_handle(self) -> TextHandle {
        TextHandle {
            link: self.signal(None),
        }
    }
}

impl TextHandle {
    /// Points the handle at a field, until the field's scope goes.
    pub(super) fn attach(self, link: &Link) {
        self.link.set(Some(link.clone()));
        if let Some(scope) = link.scope {
            let field = Rc::downgrade(&link.field);
            scope.on_cleanup(move || {
                // A field built in this one's place may hold the handle already.
                let ours = untrack(|| {
                    self.link.try_with(|l| {
                        l.as_ref()
                            .is_some_and(|l| Rc::as_ptr(&l.field) == field.as_ptr())
                    })
                }) == Some(true);
                if ours {
                    self.link.set(None);
                }
            });
        }
    }

    /// The mounted field, up to date with its value.
    fn field(self) -> Option<Link> {
        let link = untrack(|| self.link.try_with(Clone::clone)).flatten()?;
        // The app may have set the value earlier in this same event.
        link.sync();
        Some(link)
    }

    /// Types `text` at the caret, over the selection if there is one. False if
    /// nothing changed: no field, or no room left.
    pub fn insert(self, text: &str) -> bool {
        self.field().is_some_and(|link| {
            link.edit(|f| {
                f.commit_composition();
                f.editor.break_undo_group();
                let changed = f.insert(text);
                f.editor.break_undo_group();
                f.touched();
                changed
            })
        })
    }

    /// Like [`insert`](Self::insert) for something that is one piece, such as a
    /// mention. A field that is not rich takes the object's text.
    pub fn insert_object(self, object: TextObject) -> bool {
        self.field().is_some_and(|link| {
            link.edit(|f| {
                if !f.options.rich {
                    return f.insert(&object.text);
                }
                f.commit_composition();
                let mut fragment = Document::default();
                fragment.push_object(object);
                f.editor.break_undo_group();
                let changed = f.replace_within_limit(f.editor.selection(), &fragment);
                f.editor.break_undo_group();
                f.touched();
                changed
            })
        })
    }

    /// What is selected, empty at the caret while nothing is. Read inside an
    /// effect or a view, it follows the caret.
    pub fn selection(self) -> Range<usize> {
        let found = self.link.try_with(|link| {
            let link = link.as_ref()?;
            link.revision.try_with(|_| ());
            let field = link.field.try_borrow().ok()?;
            let document = field.editor.document();
            let selection = field.editor.selection();
            Some(
                editor_to_plain_offset(document, selection.start)
                    ..editor_to_plain_offset(document, selection.end),
            )
        });
        found.flatten().unwrap_or(0..0)
    }

    /// Selects a range, or puts the caret where an empty one starts. The ends
    /// move back to the nearest character boundary, and out of an object to
    /// its start or end.
    pub fn set_selection(self, range: Range<usize>) {
        if let Some(link) = self.field() {
            link.edit(|f| {
                f.commit_composition();
                let document = f.editor.document();
                let anchor = plain_to_editor_offset(document, range.start);
                let focus = plain_to_editor_offset(document, range.end.max(range.start));
                f.editor.set_selection(anchor, focus);
                f.touched();
            });
        }
    }

    /// Gives the field keyboard focus, with the caret where it was.
    pub fn focus(self) {
        let link = untrack(|| self.link.try_with(Clone::clone)).flatten();
        if let Some(link) = link
            && let (Some(scope), Some(handle)) = (link.scope, link.focus)
        {
            // Asked from the field's side, so that any caller reaches its window.
            with_owner(scope, || mara_ui::focus(handle));
        }
    }
}

impl Link {
    /// Takes over what the app has set as the value.
    pub(super) fn sync(&self) {
        let changed = match self.value {
            Bound::Text(value) => {
                untrack(|| value.try_with(|v| self.field.borrow_mut().set_text(v)))
            }
            Bound::Document(value) => {
                untrack(|| value.try_with(|d| self.field.borrow_mut().set_document(d)))
            }
        };
        if changed == Some(true) {
            self.redraw();
        }
    }
}
