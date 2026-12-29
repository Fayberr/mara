//! Turning the text of a literal back into a value.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashSet;

/// Reads `literal` into `value`, whose type decides how. Returns `false`, leaving
/// `value` alone, if the text does not fit the type.
///
/// The type is checked at run time on purpose: a trait bound on `tweak!` would
/// change how the compiler infers the type of the literal.
pub fn parse_into<T: 'static>(literal: &str, value: &mut T) -> bool {
    let any: &mut dyn Any = value;
    macro_rules! integers {
        ($($t:ty),*) => {$(
            if let Some(slot) = any.downcast_mut::<$t>() {
                return integer(literal)
                    .and_then(|n| <$t>::try_from(n).ok())
                    .map(|n| *slot = n)
                    .is_some();
            }
        )*};
    }
    integers!(i32, u32, usize, u8, u16, u64, i64, i8, i16, isize, i128);
    if let Some(slot) = any.downcast_mut::<f32>() {
        return float(literal).map(|n| *slot = n as f32).is_some();
    }
    if let Some(slot) = any.downcast_mut::<f64>() {
        return float(literal).map(|n| *slot = n).is_some();
    }
    if let Some(slot) = any.downcast_mut::<bool>() {
        return literal.parse().map(|b| *slot = b).is_ok();
    }
    if let Some(slot) = any.downcast_mut::<&'static str>() {
        return string(literal).map(|s| *slot = intern(s)).is_some();
    }
    false
}

/// Splits a number into its digits and whether it is negative, without `_` and
/// without a type suffix.
fn digits(literal: &str) -> (bool, u32, String) {
    let (negative, rest) = match literal.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, literal),
    };
    let mut text = rest.replace('_', "");
    let radix = match text.get(..2) {
        Some("0x") => 16,
        Some("0o") => 8,
        Some("0b") => 2,
        _ => 10,
    };
    if radix != 10 {
        text.drain(..2);
    }
    // In hex, `f32` is digits, so only integer suffixes are possible there.
    let suffixes: &[&str] = &[
        "i128", "isize", "usize", "u128", "i16", "i32", "i64", "u16", "u32", "u64", "i8", "u8",
        "f32", "f64",
    ];
    for suffix in suffixes {
        if radix == 16 && suffix.starts_with('f') {
            continue;
        }
        if let Some(head) = text.strip_suffix(suffix) {
            text.truncate(head.len());
            break;
        }
    }
    (negative, radix, text)
}

fn integer(literal: &str) -> Option<i128> {
    let (negative, radix, text) = digits(literal);
    let n = i128::from_str_radix(&text, radix).ok()?;
    Some(if negative { -n } else { n })
}

fn float(literal: &str) -> Option<f64> {
    let (negative, radix, text) = digits(literal);
    let n = if radix == 10 {
        text.parse::<f64>().ok().filter(|n| n.is_finite())?
    } else {
        i128::from_str_radix(&text, radix).ok()? as f64
    };
    Some(if negative { -n } else { n })
}

/// The content of a string literal, escapes resolved.
fn string(literal: &str) -> Option<String> {
    if let Some(raw) = literal.strip_prefix('r') {
        let hashes = raw.bytes().take_while(|&b| b == b'#').count();
        let body = raw.get(hashes + 1..raw.len().checked_sub(hashes + 1)?)?;
        return Some(body.to_string());
    }
    let body = literal.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next()? {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '0' => '\0',
            'x' => {
                let hex: String = [chars.next()?, chars.next()?].iter().collect();
                char::from(u8::from_str_radix(&hex, 16).ok()?)
            }
            'u' => {
                chars.next()?;
                let hex: String = chars
                    .by_ref()
                    .take_while(|&c| c != '}')
                    .filter(|&c| c != '_')
                    .collect();
                char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?
            }
            // A backslash before a line break swallows the indentation.
            '\n' | '\r' => {
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                continue;
            }
            other => other,
        });
    }
    Some(out)
}

thread_local! {
    static STRINGS: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

/// A `'static` copy, made once per distinct text. Only dev builds get here, and
/// it grows with the number of edits, not with time.
fn intern(text: String) -> &'static str {
    STRINGS.with(|set| {
        let mut set = set.borrow_mut();
        if let Some(found) = set.get(text.as_str()) {
            return *found;
        }
        let leaked: &'static str = Box::leak(text.into_boxed_str());
        set.insert(leaked);
        leaked
    })
}
