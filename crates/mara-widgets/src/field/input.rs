//! Turns keys and input method events into edits.

use super::model::Field;
use mara_text::Motion;
use mara_types::{ImeEvent, Key, KeyCode, KeyEvent};

/// What the field asks of its surroundings after a key.
#[derive(Default)]
pub(super) struct Response {
    /// The key was for the field; nothing else should act on it.
    pub used: bool,
    pub submit: bool,
    pub copy: Option<String>,
    pub paste: bool,
}

/// The letter of a shortcut, also on keyboard layouts without Latin letters.
fn letter(event: &KeyEvent) -> Option<char> {
    if let Key::Character(c) = &event.key
        && let Some(c) = c.chars().next()
        && c.is_ascii_alphabetic()
    {
        return Some(c.to_ascii_lowercase());
    }
    match event.code {
        KeyCode::KeyA => Some('a'),
        KeyCode::KeyC => Some('c'),
        KeyCode::KeyV => Some('v'),
        KeyCode::KeyX => Some('x'),
        KeyCode::KeyY => Some('y'),
        KeyCode::KeyZ => Some('z'),
        _ => None,
    }
}

pub(super) fn key(field: &mut Field, event: &KeyEvent) -> Response {
    let mut out = Response {
        used: true,
        ..Response::default()
    };
    // While composing, keys belong to the input method: Enter accepts the
    // composition rather than submitting.
    if field.editor.preedit().is_some() {
        return out;
    }
    let m = event.modifiers;
    // Control with Alt is AltGr, which types characters.
    let command = (m.control && !m.alt) || m.super_key;
    let extend = m.shift;
    let multiline = field.options.multiline;
    let along = |word: Motion, plain: Motion| if command { word } else { plain };
    match event.key {
        Key::ArrowLeft => field.go(along(Motion::WordLeft, Motion::Left), extend),
        Key::ArrowRight => field.go(along(Motion::WordRight, Motion::Right), extend),
        // A single line field leaves up and down to lists around it.
        Key::ArrowUp if multiline => field.go(along(Motion::ParagraphStart, Motion::Up), extend),
        Key::ArrowDown if multiline => field.go(along(Motion::ParagraphEnd, Motion::Down), extend),
        Key::Home => field.go(along(Motion::TextStart, Motion::LineStart), extend),
        Key::End => field.go(along(Motion::TextEnd, Motion::LineEnd), extend),
        Key::PageUp | Key::PageDown if multiline => {
            let motion = if event.key == Key::PageUp {
                Motion::Up
            } else {
                Motion::Down
            };
            for _ in 1..field.rows.1.max(2) {
                field.go(motion, extend);
            }
        }
        Key::Backspace => field.delete(false, command),
        Key::Delete if extend => out.copy = field.cut(),
        Key::Delete => field.delete(true, command),
        Key::Insert if command => out.copy = field.copy(),
        Key::Insert if extend => out.paste = true,
        Key::Enter
            if !multiline || command || (field.options.submit_on_enter && !m.shift && !m.alt) =>
        {
            out.submit = true;
        }
        Key::Enter => {
            field.insert("\n");
        }
        _ => match (command, letter(event)) {
            (true, Some('a')) => field.editor.select_all(),
            (true, Some('c')) => out.copy = field.copy(),
            (true, Some('x')) => out.copy = field.cut(),
            (true, Some('v')) => out.paste = true,
            (true, Some('z')) if extend => {
                field.editor.redo();
            }
            (true, Some('z')) => {
                field.editor.undo();
            }
            (true, Some('y')) => {
                field.editor.redo();
            }
            (false, _) => match &event.text {
                Some(text) if event.key != Key::Tab => {
                    field.insert(text);
                }
                _ => out.used = false,
            },
            _ => out.used = false,
        },
    }
    out
}

/// Returns whether anything visible changed.
pub(super) fn ime(field: &mut Field, event: &ImeEvent) -> bool {
    match event {
        // Composing would show a password in plain text.
        ImeEvent::Preedit(..) if field.options.password => false,
        ImeEvent::Preedit(text, cursor) => field.editor.set_preedit(text, cursor.clone()),
        ImeEvent::Commit(text) => {
            let composing = field.editor.set_preedit("", None);
            field.insert(text) || composing
        }
        ImeEvent::Enabled | ImeEvent::Disabled => field.editor.ime(event),
    }
}
