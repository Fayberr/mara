//! Reads the JSON part of a model file, without trusting it: how deep and how large it may get
//! is limited, because a parsed value takes far more memory than its text.

use super::error::{Result, broken, too_large};

const MAX_DEPTH: usize = 64;
const MAX_VALUES: usize = 4 << 20;
/// They are searched one after the other.
const MAX_MEMBERS: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Text(Box<str>),
    List(Vec<Value>),
    /// Few members each, so they are looked up one after the other.
    Object(Vec<(Box<str>, Value)>),
}

impl Value {
    /// A member, or `None` if this is no object or has none of that name.
    pub fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Object(members) => members.iter().find(|m| &*m.0 == name).map(|m| &m.1),
            _ => None,
        }
    }

    pub fn list(&self, name: &str) -> &[Value] {
        match self.get(name) {
            Some(Self::List(items)) => items,
            _ => &[],
        }
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        self.get(name) == Some(&Self::Bool(true))
    }

    pub fn number(&self) -> Option<f32> {
        match self {
            Self::Number(n) => Some(*n as f32).filter(|n| n.is_finite()),
            _ => None,
        }
    }

    pub fn number_or(&self, name: &str, other: f32) -> f32 {
        self.get(name).and_then(Self::number).unwrap_or(other)
    }

    /// A whole number that is not negative: an index, a count or an offset.
    pub fn whole(&self) -> Option<usize> {
        match self {
            // Above 2^53 not every whole number exists, and no file is that large.
            Self::Number(n) if *n >= 0.0 && *n < 9e15 && n.fract() == 0.0 => Some(*n as usize),
            _ => None,
        }
    }

    /// The whole number of that name. `Ok(None)` if it is not there, an error if it is none.
    pub fn index(&self, name: &str) -> Result<Option<usize>> {
        match self.get(name) {
            None => Ok(None),
            Some(value) => match value.whole() {
                Some(index) => Ok(Some(index)),
                None => Err(broken(format!("`{name}` is no whole number"))),
            },
        }
    }

    /// Exactly `N` numbers, or `other` if the member is missing.
    pub fn numbers<const N: usize>(&self, name: &str, other: [f32; N]) -> Result<[f32; N]> {
        if self.get(name).is_none() {
            return Ok(other);
        }
        let items = self.list(name);
        let mut out = other;
        if items.len() != N {
            return Err(broken(format!("`{name}` has not {N} numbers")));
        }
        for (out, item) in out.iter_mut().zip(items) {
            *out = item
                .number()
                .ok_or_else(|| broken(format!("`{name}` has not {N} numbers")))?;
        }
        Ok(out)
    }
}

pub(super) fn parse(text: &[u8]) -> Result<Value> {
    let text = std::str::from_utf8(text).map_err(|_| broken("its JSON is not UTF-8"))?;
    let mut reader = Reader {
        text: text.strip_prefix('\u{feff}').unwrap_or(text),
        at: 0,
        values: 0,
    };
    let value = reader.value(0)?;
    reader.blank();
    if reader.at < reader.text.len() {
        return Err(reader.wrong("something follows the end"));
    }
    Ok(value)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    values: usize,
}

impl Reader<'_> {
    fn wrong(&self, what: &str) -> super::ModelError {
        broken(format!("its JSON is wrong at byte {}: {what}", self.at))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn blank(&mut self) {
        while let Some(b' ' | b'\t' | b'\r' | b'\n') = self.peek() {
            self.at += 1;
        }
    }

    /// Skips blanks and then `byte`, if it is there.
    fn take(&mut self, byte: u8) -> bool {
        self.blank();
        let there = self.peek() == Some(byte);
        self.at += usize::from(there);
        there
    }

    fn word(&mut self, word: &str, value: Value) -> Result<Value> {
        if self.text.as_bytes()[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            return Ok(value);
        }
        Err(self.wrong("an unknown word"))
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        self.values += 1;
        if depth > MAX_DEPTH || self.values > MAX_VALUES {
            return Err(too_large("its JSON has too many values or levels"));
        }
        self.blank();
        match self.peek() {
            Some(b'{') => {
                self.at += 1;
                let mut members = Vec::new();
                if self.take(b'}') {
                    return Ok(Value::Object(members));
                }
                loop {
                    self.blank();
                    let name = self.string()?;
                    if !self.take(b':') {
                        return Err(self.wrong("no `:` after a name"));
                    }
                    if members.len() >= MAX_MEMBERS {
                        return Err(too_large("its JSON has an object of over 4096 members"));
                    }
                    members.push((name, self.value(depth + 1)?));
                    if self.take(b'}') {
                        return Ok(Value::Object(members));
                    }
                    if !self.take(b',') {
                        return Err(self.wrong("neither `,` nor `}`"));
                    }
                }
            }
            Some(b'[') => {
                self.at += 1;
                let mut items = Vec::new();
                if self.take(b']') {
                    return Ok(Value::List(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    if self.take(b']') {
                        return Ok(Value::List(items));
                    }
                    if !self.take(b',') {
                        return Err(self.wrong("neither `,` nor `]`"));
                    }
                }
            }
            Some(b'"') => self.string().map(Value::Text),
            Some(b'-' | b'0'..=b'9') => {
                let from = self.at;
                while let Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') = self.peek() {
                    self.at += 1;
                }
                let number = self.text[from..self.at].parse();
                number
                    .map(Value::Number)
                    .map_err(|_| self.wrong("no number"))
            }
            Some(b't') => self.word("true", Value::Bool(true)),
            Some(b'f') => self.word("false", Value::Bool(false)),
            Some(b'n') => self.word("null", Value::Null),
            _ => Err(self.wrong("no value")),
        }
    }

    fn string(&mut self) -> Result<Box<str>> {
        if self.peek() != Some(b'"') {
            return Err(self.wrong("no text"));
        }
        self.at += 1;
        let mut out = String::new();
        loop {
            let from = self.at;
            while !matches!(self.peek(), None | Some(b'"' | b'\\')) {
                self.at += 1;
            }
            // Both ends lie beside ASCII characters, never inside another one.
            out.push_str(&self.text[from..self.at]);
            match self.peek() {
                None => return Err(self.wrong("a text without end")),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out.into());
                }
                _ => {}
            }
            self.at += 1;
            let escape = self.peek();
            self.at += 1;
            out.push(match escape {
                Some(c @ (b'"' | b'\\' | b'/')) => char::from(c),
                Some(b'b') => '\u{8}',
                Some(b'f') => '\u{c}',
                Some(b'n') => '\n',
                Some(b'r') => '\r',
                Some(b't') => '\t',
                Some(b'u') => {
                    let first = self.hex()?;
                    let pair = (0xd800..0xdc00).contains(&first)
                        && self.text.as_bytes()[self.at..].starts_with(b"\\u");
                    let code = if pair {
                        self.at += 2;
                        let second = self.hex()?.wrapping_sub(0xdc00) & 0x3ff;
                        0x10000 + ((first - 0xd800) << 10) + second
                    } else {
                        first
                    };
                    char::from_u32(code).unwrap_or('\u{fffd}')
                }
                _ => return Err(self.wrong("an unknown escape")),
            });
        }
    }

    fn hex(&mut self) -> Result<u32> {
        let digits = self.text.get(self.at..self.at + 4);
        let code = digits
            .filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|d| u32::from_str_radix(d, 16).ok());
        self.at += 4;
        code.ok_or_else(|| broken("its JSON has a wrong `\\u`"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_json_allows() {
        let text = r#" {"a": [1, -2.5e1, true, null], "b\n\u00e4\ud83d\ude00": "x\"y", "c": {}} "#;
        let value = parse(text.as_bytes()).expect("valid");
        assert_eq!(value.list("a")[1].number(), Some(-25.0));
        assert_eq!(value.list("a")[0].whole(), Some(1));
        assert_eq!(value.list("a")[1].whole(), None);
        assert_eq!(value.text("b\nä😀"), Some("x\"y"));
        assert_eq!(value.get("c"), Some(&Value::Object(Vec::new())));
        assert_eq!(value.numbers("missing", [1.0]), Ok([1.0]));
        assert!(value.numbers("a", [0.0; 3]).is_err());
    }

    #[test]
    fn wrong_and_endless_text_is_an_error() {
        for text in [
            "",
            "{",
            "[1,",
            "{\"a\"}",
            "\"a",
            "\"\\",
            "\"\\u12",
            "\"\\uä\"",
            "1 2",
            "tru",
            "-",
            "[1}",
            "{1:2}",
            "\"\\ud800\\u",
        ] {
            assert!(parse(text.as_bytes()).is_err(), "{text}");
        }
        assert!(parse("[".repeat(1_000_000).as_bytes()).is_err());
        assert!(parse(&[b'"', 0xff, b'"']).is_err());
    }
}
