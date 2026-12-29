//! Keyboard shortcut parsing into `mara_types::KeyEvent`.

use mara_types::{Key, KeyCode, Modifiers, SharedStr};

/// Parsed keyboard shortcut ready to press and release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySpec {
    pub key: Key,
    pub code: KeyCode,
    pub modifiers: Modifiers,
    pub text: Option<SharedStr>,
}

/// Parses a shortcut such as `"Ctrl+A"`, `"Shift+Tab"`, `"Escape"`, or `"Ctrl++"`.
pub fn parse_shortcut(spec: &str) -> Result<KeySpec, String> {
    if spec.is_empty() {
        return Err("empty key shortcut".into());
    }

    let (mod_parts, key_part) = split_shortcut(spec);
    let mut modifiers = Modifiers::NONE;
    for part in mod_parts {
        let lower = part.trim().to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => modifiers.control = true,
            "shift" => modifiers.shift = true,
            "alt" | "option" => modifiers.alt = true,
            "super" | "meta" | "cmd" | "win" => modifiers.super_key = true,
            "" => return Err(format!("empty modifier in key shortcut {spec:?}")),
            other => {
                return Err(format!(
                    "unknown modifier {other:?} in key shortcut {spec:?}"
                ));
            }
        }
    }

    let (key, code, implied_shift, base_text) = parse_key_token(key_part, spec)?;
    let command = modifiers.control || modifiers.alt || modifiers.super_key;
    // "Ctrl+A" means Control + a without Shift; explicit "Ctrl+Shift+A" sets Shift.
    if implied_shift && !command {
        modifiers.shift = true;
    }
    let text = if command {
        None
    } else {
        base_text.map(|s| {
            if modifiers.shift {
                SharedStr::from(s.to_uppercase())
            } else {
                SharedStr::from(s)
            }
        })
    };
    let key = match key {
        Key::Character(ref ch) if modifiers.shift && !command && ch.len() == 1 => {
            Key::Character(SharedStr::from(ch.to_uppercase()))
        }
        other => other,
    };

    Ok(KeySpec {
        key,
        code,
        modifiers,
        text,
    })
}

/// Splits `"Ctrl+Shift+A"` into `(["Ctrl", "Shift"], "A")`, and `"Ctrl++"` into `(["Ctrl"], "+")`.
fn split_shortcut(spec: &str) -> (Vec<&str>, &str) {
    if spec == "+" {
        return (Vec::new(), "+");
    }
    if let Some(prefix) = spec.strip_suffix("++") {
        let mods = if prefix.is_empty() {
            Vec::new()
        } else {
            prefix.split('+').collect()
        };
        return (mods, "+");
    }
    let mut parts: Vec<&str> = spec.split('+').collect();
    let key = parts.pop().unwrap_or(spec);
    (parts, key)
}

fn parse_key_token(
    token: &str,
    full: &str,
) -> Result<(Key, KeyCode, bool, Option<String>), String> {
    if token.is_empty() {
        return Err(format!("missing key name in shortcut {full:?}"));
    }
    let lower = token.to_ascii_lowercase();
    let named = match lower.as_str() {
        "enter" | "return" => Some((Key::Enter, KeyCode::Enter, Some("\r".to_string()))),
        "tab" => Some((Key::Tab, KeyCode::Tab, Some("\t".to_string()))),
        "space" => Some((Key::Space, KeyCode::Space, Some(" ".to_string()))),
        "escape" | "esc" => Some((Key::Escape, KeyCode::Escape, None)),
        "backspace" | "bksp" => Some((Key::Backspace, KeyCode::Backspace, None)),
        "delete" | "del" => Some((Key::Delete, KeyCode::Delete, None)),
        "insert" | "ins" => Some((Key::Insert, KeyCode::Insert, None)),
        "home" => Some((Key::Home, KeyCode::Home, None)),
        "end" => Some((Key::End, KeyCode::End, None)),
        "pageup" | "pgup" => Some((Key::PageUp, KeyCode::PageUp, None)),
        "pagedown" | "pgdn" => Some((Key::PageDown, KeyCode::PageDown, None)),
        "arrowup" | "up" => Some((Key::ArrowUp, KeyCode::ArrowUp, None)),
        "arrowdown" | "down" => Some((Key::ArrowDown, KeyCode::ArrowDown, None)),
        "arrowleft" | "left" => Some((Key::ArrowLeft, KeyCode::ArrowLeft, None)),
        "arrowright" | "right" => Some((Key::ArrowRight, KeyCode::ArrowRight, None)),
        "capslock" => Some((Key::CapsLock, KeyCode::CapsLock, None)),
        "numlock" => Some((Key::NumLock, KeyCode::NumLock, None)),
        "scrolllock" => Some((Key::ScrollLock, KeyCode::ScrollLock, None)),
        "contextmenu" => Some((Key::ContextMenu, KeyCode::ContextMenu, None)),
        "plus" => Some((
            Key::Character(SharedStr::from("+")),
            KeyCode::Equal,
            Some("+".to_string()),
        )),
        "minus" => Some((
            Key::Character(SharedStr::from("-")),
            KeyCode::Minus,
            Some("-".to_string()),
        )),
        _ => None,
    };
    if let Some((key, code, text)) = named {
        return Ok((key, code, false, text));
    }
    if let Some(num) = lower.strip_prefix('f')
        && let Ok(n) = num.parse::<u8>()
        && (1..=24).contains(&n)
    {
        return Ok((Key::Function(n), KeyCode::Function(n), false, None));
    }

    let mut chars = token.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if ch == ' ' {
            return Ok((Key::Space, KeyCode::Space, false, Some(" ".into())));
        }
        let code = char_key_code(ch);
        let implied_shift = ch.is_ascii_uppercase();
        let lower_ch = if ch.is_ascii_uppercase() {
            ch.to_ascii_lowercase()
        } else {
            ch
        };
        let s = lower_ch.to_string();
        return Ok((
            Key::Character(SharedStr::from(s.clone())),
            code,
            implied_shift,
            Some(s),
        ));
    }

    Err(format!("unknown key {token:?} in shortcut {full:?}"))
}

pub fn char_key_code(ch: char) -> KeyCode {
    match ch.to_ascii_lowercase() {
        'a' => KeyCode::KeyA,
        'b' => KeyCode::KeyB,
        'c' => KeyCode::KeyC,
        'd' => KeyCode::KeyD,
        'e' => KeyCode::KeyE,
        'f' => KeyCode::KeyF,
        'g' => KeyCode::KeyG,
        'h' => KeyCode::KeyH,
        'i' => KeyCode::KeyI,
        'j' => KeyCode::KeyJ,
        'k' => KeyCode::KeyK,
        'l' => KeyCode::KeyL,
        'm' => KeyCode::KeyM,
        'n' => KeyCode::KeyN,
        'o' => KeyCode::KeyO,
        'p' => KeyCode::KeyP,
        'q' => KeyCode::KeyQ,
        'r' => KeyCode::KeyR,
        's' => KeyCode::KeyS,
        't' => KeyCode::KeyT,
        'u' => KeyCode::KeyU,
        'v' => KeyCode::KeyV,
        'w' => KeyCode::KeyW,
        'x' => KeyCode::KeyX,
        'y' => KeyCode::KeyY,
        'z' => KeyCode::KeyZ,
        '0' => KeyCode::Digit0,
        '1' => KeyCode::Digit1,
        '2' => KeyCode::Digit2,
        '3' => KeyCode::Digit3,
        '4' => KeyCode::Digit4,
        '5' => KeyCode::Digit5,
        '6' => KeyCode::Digit6,
        '7' => KeyCode::Digit7,
        '8' => KeyCode::Digit8,
        '9' => KeyCode::Digit9,
        '-' => KeyCode::Minus,
        '=' | '+' => KeyCode::Equal,
        '[' => KeyCode::BracketLeft,
        ']' => KeyCode::BracketRight,
        '\\' => KeyCode::Backslash,
        ';' => KeyCode::Semicolon,
        '\'' => KeyCode::Quote,
        ',' => KeyCode::Comma,
        '.' => KeyCode::Period,
        '/' => KeyCode::Slash,
        '`' => KeyCode::Backquote,
        ' ' => KeyCode::Space,
        '\n' | '\r' => KeyCode::Enter,
        '\t' => KeyCode::Tab,
        _ => KeyCode::Unidentified,
    }
}
