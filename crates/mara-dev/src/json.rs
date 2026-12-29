//! Minimal RFC 8259 JSON parser for reading cargo's metadata and build messages.
//!
//! Avoids pulling a JSON crate into `mara-dev`. Malformed or overly nested input
//! returns `None` without panicking.

use std::collections::BTreeMap;

/// Maximum nesting depth allowed while parsing.
const MAX_DEPTH: usize = 64;

/// One parsed JSON value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<Value>),
    Object(BTreeMap<String, Value>),
}

impl Value {
    pub(crate) fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(map) => map.get(key),
            _ => None,
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub(crate) fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Number(n) if *n >= 0.0 && n.is_finite() => Some(*n as u64),
            _ => None,
        }
    }

    pub(crate) fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub(crate) fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    pub(crate) fn as_object(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Value::Object(map) => Some(map),
            _ => None,
        }
    }
}

/// Parses one complete JSON value, ignoring surrounding whitespace.
pub(crate) fn parse(input: &str) -> Option<Value> {
    let mut parser = Parser {
        bytes: input.as_bytes(),
        pos: 0,
    };
    let value = parser.value(0)?;
    parser.skip_ws();
    (parser.pos == parser.bytes.len()).then_some(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, expected: &[u8]) -> Option<()> {
        if self.bytes.get(self.pos..)?.starts_with(expected) {
            self.pos += expected.len();
            Some(())
        } else {
            None
        }
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'n' => {
                self.expect(b"null")?;
                Some(Value::Null)
            }
            b't' => {
                self.expect(b"true")?;
                Some(Value::Bool(true))
            }
            b'f' => {
                self.expect(b"false")?;
                Some(Value::Bool(false))
            }
            b'"' => self.string().map(Value::Str),
            b'[' => self.array(depth + 1).map(Value::Array),
            b'{' => self.object(depth + 1).map(Value::Object),
            b'-' | b'0'..=b'9' => self.number().map(Value::Number),
            _ => None,
        }
    }

    fn string(&mut self) -> Option<String> {
        if self.bump()? != b'"' {
            return None;
        }
        let mut out = String::new();
        let mut chunk_start = self.pos;
        while let Some(b) = self.peek() {
            match b {
                b'"' => {
                    let s = std::str::from_utf8(self.bytes.get(chunk_start..self.pos)?).ok()?;
                    out.push_str(s);
                    self.pos += 1;
                    return Some(out);
                }
                b'\\' => {
                    let s = std::str::from_utf8(self.bytes.get(chunk_start..self.pos)?).ok()?;
                    out.push_str(s);
                    self.pos += 1;
                    let esc = self.bump()?;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.hex4()?;
                            let ch = if (0xd800..=0xdbff).contains(&code) {
                                self.expect(b"\\u")?;
                                let low = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&low) {
                                    return None;
                                }
                                let scalar = 0x10000
                                    + (((code as u32 - 0xd800) << 10) | (low as u32 - 0xdc00));
                                char::from_u32(scalar)?
                            } else {
                                char::from_u32(code as u32)?
                            };
                            out.push(ch);
                        }
                        _ => return None,
                    }
                    chunk_start = self.pos;
                }
                0x00..=0x1f => return None,
                _ => self.pos += 1,
            }
        }
        None
    }

    fn hex4(&mut self) -> Option<u16> {
        let bytes = self.bytes.get(self.pos..self.pos + 4)?;
        let s = std::str::from_utf8(bytes).ok()?;
        let value = u16::from_str_radix(s, 16).ok()?;
        self.pos += 4;
        Some(value)
    }

    fn array(&mut self, depth: usize) -> Option<Vec<Value>> {
        if self.bump()? != b'[' {
            return None;
        }
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(items);
        }
        loop {
            items.push(self.value(depth)?);
            self.skip_ws();
            match self.bump()? {
                b',' => continue,
                b']' => return Some(items),
                _ => return None,
            }
        }
    }

    fn object(&mut self, depth: usize) -> Option<BTreeMap<String, Value>> {
        if self.bump()? != b'{' {
            return None;
        }
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(map);
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            if self.bump()? != b':' {
                return None;
            }
            let val = self.value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.bump()? {
                b',' => continue,
                b'}' => return Some(map),
                _ => return None,
            }
        }
    }

    fn number(&mut self) -> Option<f64> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return None;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return None;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return None;
            }
        }
        let slice = std::str::from_utf8(self.bytes.get(start..self.pos)?).ok()?;
        slice.parse::<f64>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cargo_style_messages() {
        let sample = r#"{"reason":"compiler-artifact","target":{"kind":["example"],"name":"chat"},"executable":"/tmp/chat","fresh":false,"filenames":["/tmp/chat"]}"#;
        let v = parse(sample).expect("valid json");
        assert_eq!(
            v.get("reason").and_then(Value::as_str),
            Some("compiler-artifact")
        );
        assert_eq!(
            v.get("executable").and_then(Value::as_str),
            Some("/tmp/chat")
        );
        assert_eq!(v.get("fresh").and_then(Value::as_bool), Some(false));
        assert_eq!(
            v.get("target")
                .and_then(|t| t.get("name"))
                .and_then(Value::as_str),
            Some("chat")
        );
    }

    #[test]
    fn handles_escapes_and_surrogates() {
        let v = parse(r#"["a\nb\t\"\\", "\u00e9", "\uD83D\uDE00", -12.5e2, null, true]"#)
            .expect("valid json");
        let items = v.as_array().unwrap();
        assert_eq!(items[0].as_str(), Some("a\nb\t\"\\"));
        assert_eq!(items[1].as_str(), Some("é"));
        assert_eq!(items[2].as_str(), Some("😀"));
        assert!(items[3].number_eq(-1250.0));
        assert_eq!(items[4], Value::Null);
        assert_eq!(items[5].as_bool(), Some(true));
    }

    impl Value {
        fn number_eq(&self, expected: f64) -> bool {
            matches!(self, Value::Number(n) if (*n - expected).abs() < 1e-9)
        }
    }

    #[test]
    fn rejects_malformed_and_deep_input() {
        for bad in [
            "",
            "{",
            "[1,]",
            r#""unterminated"#,
            r#""\uD800""#,
            "1.",
            "tru",
            "1 2",
        ] {
            assert!(parse(bad).is_none(), "{bad:?}");
        }
        let deep = "[".repeat(MAX_DEPTH + 4);
        assert!(parse(&deep).is_none());
    }
}
