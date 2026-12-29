//! The system clipboard carries plain text. What was copied with objects or styles
//! is remembered here, so pasting it back inside the app restores them.

use mara_text::Document;
use std::cell::RefCell;

thread_local! {
    static COPIED: RefCell<Option<(String, Document)>> = const { RefCell::new(None) };
}

/// Line endings change on the way through some clipboards.
fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Records what is going to the clipboard as plain text.
pub(super) fn remember(fragment: &Document) {
    let plain = !fragment.styles().is_empty() || fragment.objects().next().is_some();
    COPIED.with_borrow_mut(|copied| {
        *copied = plain.then(|| (normalized(&fragment.plain_text()), fragment.clone()));
    });
}

/// The fragment behind `text`, if the clipboard still holds what was copied here.
pub(super) fn recall(text: &str) -> Option<Document> {
    COPIED.with_borrow(|copied| {
        let (plain, fragment) = copied.as_ref()?;
        (*plain == normalized(text)).then(|| fragment.clone())
    })
}
