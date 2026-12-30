//! Reading a shortcut as it is shown, such as `Ctrl+Shift+S`, to act on it.

use super::Entry;
use mara_types::{Key, KeyEvent};

#[derive(Debug, PartialEq)]
pub(super) struct Chord {
    control: bool,
    shift: bool,
    alt: bool,
    super_key: bool,
    key: Key,
}

impl Chord {
    /// Words joined by `+` or spaces, the key last. `None` for text that is
    /// only for reading, and for a letter without Ctrl, Alt or Cmd, which
    /// would be taken from whoever is typing.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        // `Ctrl++` names the plus key.
        let (text, plus) = match text.strip_suffix('+') {
            Some(rest) => (rest, true),
            None => (text, false),
        };
        let mut words: Vec<&str> = text.split(['+', ' ']).filter(|w| !w.is_empty()).collect();
        let last = if plus { "+" } else { words.pop()? };
        let mut chord = Self {
            control: false,
            shift: false,
            alt: false,
            super_key: false,
            key: named(last)?,
        };
        for word in words {
            match word.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => chord.control = true,
                "shift" => chord.shift = true,
                "alt" | "option" => chord.alt = true,
                "cmd" | "super" | "meta" | "win" => chord.super_key = true,
                _ => return None,
            }
        }
        let commanded = chord.control || chord.alt || chord.super_key;
        let typed = matches!(chord.key, Key::Character(_) | Key::Space);
        (commanded || !typed).then_some(chord)
    }

    pub fn matches(&self, event: &KeyEvent) -> bool {
        let m = event.modifiers;
        let same = match (&self.key, &event.key) {
            (Key::Character(a), Key::Character(b)) => a.eq_ignore_ascii_case(b),
            (a, b) => a == b,
        };
        same && m.control == self.control
            && m.shift == self.shift
            && m.alt == self.alt
            && m.super_key == self.super_key
    }
}

fn named(word: &str) -> Option<Key> {
    let lower = word.to_ascii_lowercase();
    Some(match lower.as_str() {
        "enter" | "return" => Key::Enter,
        "esc" | "escape" => Key::Escape,
        "del" | "delete" => Key::Delete,
        "backspace" => Key::Backspace,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "insert" => Key::Insert,
        _ => {
            if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                return (1..=24).contains(&n).then_some(Key::Function(n));
            }
            let mut chars = word.chars();
            let first = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            Key::Character(first.to_string().into())
        }
    })
}

/// Runs the first enabled entry, also in submenus, whose shortcut the event
/// is. Returns whether there was one.
pub(super) fn run(entries: &[Entry], event: &KeyEvent) -> bool {
    for entry in entries {
        let Entry::Item(item) = entry else {
            continue;
        };
        if item.is_disabled() {
            continue;
        }
        if let Some(submenu) = &item.submenu {
            if run(submenu, event) {
                return true;
            }
        } else if let Some(action) = &item.action
            && item
                .keys
                .as_ref()
                .and_then(|keys| Chord::parse(keys))
                .is_some_and(|chord| chord.matches(event))
        {
            // An action that opens the same menu's shortcut again is running.
            if let Ok(mut action) = action.try_borrow_mut() {
                action();
            }
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_shortcuts_are_read_back() {
        let chord = Chord::parse("Ctrl+Shift+S").expect("a chord");
        assert!(chord.control && chord.shift && !chord.alt);
        assert_eq!(chord.key, Key::Character("S".into()));
        assert_eq!(Chord::parse("Ctrl N"), Chord::parse("ctrl+N"));
        assert_eq!(
            Chord::parse("Ctrl++").map(|c| c.key),
            Some(Key::Character("+".into()))
        );
        assert_eq!(Chord::parse("F5").map(|c| c.key), Some(Key::Function(5)));
        assert_eq!(Chord::parse("Del").map(|c| c.key), Some(Key::Delete));
        for only_shown in [
            "",
            "N",
            "Shift+N",
            "Space",
            "Ctrl+K Ctrl+S",
            "F99",
            "Hyper+X",
        ] {
            assert_eq!(Chord::parse(only_shown), None, "{only_shown}");
        }
    }
}
