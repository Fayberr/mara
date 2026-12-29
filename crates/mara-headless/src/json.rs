//! Zero-dependency JSON parser and writer for headless scripts, trees, and daemon IPC.

use std::collections::BTreeMap;
use std::fmt;

/// Parsed JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_f32(&self) -> Option<f32> {
        self.as_f64().map(|n| n as f32)
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(n) if n.is_finite() && *n >= 0.0 => Some(*n as u64),
            _ => None,
        }
    }

    pub fn as_usize(&self) -> Option<usize> {
        self.as_u64().map(|n| n as usize)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object()?.get(key)
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }

    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64()
    }

    pub fn get_f32(&self, key: &str) -> Option<f32> {
        self.get(key)?.as_f32()
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key)?.as_bool()
    }

    pub fn get_u64(&self, key: &str) -> Option<u64> {
        self.get(key)?.as_u64()
    }
}

/// JSON parsing error with byte offset, line, and column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "JSON error at {}:{}: {}",
            self.line, self.col, self.message
        )
    }
}

impl std::error::Error for JsonError {}

/// Parses a UTF-8 JSON document into a [`JsonValue`].
pub fn parse_json(input: &str) -> Result<JsonValue, JsonError> {
    let mut parser = Parser::new(input);
    parser.skip_ws();
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos < parser.bytes.len() {
        return Err(parser.err("unexpected trailing characters"));
    }
    Ok(value)
}

const MAX_DEPTH: usize = 128;

struct Parser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn err(&self, message: impl Into<String>) -> JsonError {
        let mut line = 1;
        let mut col = 1;
        for &b in &self.bytes[..self.pos.min(self.bytes.len())] {
            if b == b'\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        JsonError {
            message: message.into(),
            line,
            col,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        if depth > MAX_DEPTH {
            return Err(self.err("maximum nesting depth exceeded"));
        }
        match self.peek() {
            Some(b'n') => {
                self.expect_bytes(b"null")?;
                Ok(JsonValue::Null)
            }
            Some(b't') => {
                self.expect_bytes(b"true")?;
                Ok(JsonValue::Bool(true))
            }
            Some(b'f') => {
                self.expect_bytes(b"false")?;
                Ok(JsonValue::Bool(false))
            }
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b'[') => self.parse_array(depth + 1).map(JsonValue::Array),
            Some(b'{') => self.parse_object(depth + 1).map(JsonValue::Object),
            Some(b'-' | b'0'..=b'9') => self.parse_number().map(JsonValue::Number),
            Some(c) => Err(self.err(format!("unexpected character {:?}", c as char))),
            None => Err(self.err("unexpected end of input")),
        }
    }

    fn expect_bytes(&mut self, expected: &[u8]) -> Result<(), JsonError> {
        if self.bytes[self.pos..].starts_with(expected) {
            self.pos += expected.len();
            Ok(())
        } else {
            Err(self.err(format!(
                "expected {:?}",
                std::str::from_utf8(expected).unwrap_or("")
            )))
        }
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        if self.bump() != Some(b'"') {
            return Err(self.err("expected '\"'"));
        }
        let mut out = String::new();
        loop {
            let start = self.pos;
            while let Some(b) = self.peek() {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            if self.pos > start {
                let s = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| self.err("invalid UTF-8 in string"))?;
                out.push_str(s);
            }
            match self.bump() {
                Some(b'"') => return Ok(out),
                Some(b'\\') => match self.bump() {
                    Some(b'"') => out.push('"'),
                    Some(b'\\') => out.push('\\'),
                    Some(b'/') => out.push('/'),
                    Some(b'b') => out.push('\u{0008}'),
                    Some(b'f') => out.push('\u{000C}'),
                    Some(b'n') => out.push('\n'),
                    Some(b'r') => out.push('\r'),
                    Some(b't') => out.push('\t'),
                    Some(b'u') => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            self.expect_bytes(b"\\u")?;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err(self.err("invalid UTF-16 low surrogate"));
                            }
                            let combined = 0x10000
                                + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                            let ch = char::from_u32(combined)
                                .ok_or_else(|| self.err("invalid Unicode scalar value"))?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return Err(self.err("unexpected UTF-16 low surrogate"));
                        } else {
                            let ch = char::from_u32(u32::from(code))
                                .ok_or_else(|| self.err("invalid Unicode escape"))?;
                            out.push(ch);
                        }
                    }
                    _ => return Err(self.err("invalid escape sequence")),
                },
                Some(b) if b < 0x20 => {
                    return Err(self.err("unescaped control character in string"));
                }
                _ => return Err(self.err("unterminated string")),
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, JsonError> {
        let mut val = 0u16;
        for _ in 0..4 {
            let digit = match self.bump() {
                Some(b @ b'0'..=b'9') => u16::from(b - b'0'),
                Some(b @ b'a'..=b'f') => u16::from(b - b'a' + 10),
                Some(b @ b'A'..=b'F') => u16::from(b - b'A' + 10),
                _ => return Err(self.err("invalid hex digit in \\u escape")),
            };
            val = (val << 4) | digit;
        }
        Ok(val)
    }

    fn parse_number(&mut self) -> Result<f64, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.bump() {
            Some(b'0') => {}
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(self.err("invalid number")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digit after decimal point"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digit in exponent"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let slice = &self.input[start..self.pos];
        let num: f64 = slice
            .parse()
            .map_err(|_| self.err(format!("invalid number {slice:?}")))?;
        if !num.is_finite() {
            return Err(self.err("number is not finite"));
        }
        Ok(num)
    }

    fn parse_array(&mut self, depth: usize) -> Result<Vec<JsonValue>, JsonError> {
        self.bump(); // '['
        self.skip_ws();
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.skip_ws();
            out.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b']') => return Ok(out),
                _ => return Err(self.err("expected ',' or ']' in array")),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<BTreeMap<String, JsonValue>, JsonError> {
        self.bump(); // '{'
        self.skip_ws();
        let mut out = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.err("expected string key in object"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bump() != Some(b':') {
                return Err(self.err("expected ':' after object key"));
            }
            self.skip_ws();
            let val = self.parse_value(depth)?;
            out.insert(key, val);
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => return Ok(out),
                _ => return Err(self.err("expected ',' or '}' in object")),
            }
        }
    }
}

/// Escapes a Rust string as a JSON string literal (including quotes).
pub fn quote_json_string(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Lightweight JSON builder supporting compact or indented output.
#[derive(Clone, Debug)]
pub struct JsonWriter {
    out: String,
    pretty: bool,
    depth: usize,
    need_comma: Vec<bool>,
    after_key: bool,
}

impl JsonWriter {
    pub fn new(pretty: bool) -> Self {
        Self {
            out: String::new(),
            pretty,
            depth: 0,
            need_comma: Vec::new(),
            after_key: false,
        }
    }

    pub fn compact() -> Self {
        Self::new(false)
    }

    pub fn pretty() -> Self {
        Self::new(true)
    }

    pub fn finish(self) -> String {
        self.out
    }

    fn write_indent(&mut self) {
        if self.pretty {
            for _ in 0..self.depth {
                self.out.push_str("  ");
            }
        }
    }

    fn before_item(&mut self) {
        if self.after_key {
            self.after_key = false;
            if let Some(comma) = self.need_comma.last_mut() {
                *comma = true;
            }
            return;
        }
        if let Some(comma) = self.need_comma.last_mut() {
            if *comma {
                self.out.push(',');
            }
            *comma = true;
            if self.pretty {
                self.out.push('\n');
                self.write_indent();
            }
        }
    }

    pub fn begin_object(&mut self) {
        self.before_item();
        self.out.push('{');
        self.depth += 1;
        self.need_comma.push(false);
    }

    pub fn end_object(&mut self) {
        let had_items = self.need_comma.pop().unwrap_or(false);
        self.depth = self.depth.saturating_sub(1);
        if self.pretty && had_items {
            self.out.push('\n');
            self.write_indent();
        }
        self.out.push('}');
    }

    pub fn begin_array(&mut self) {
        self.before_item();
        self.out.push('[');
        self.depth += 1;
        self.need_comma.push(false);
    }

    pub fn end_array(&mut self) {
        let had_items = self.need_comma.pop().unwrap_or(false);
        self.depth = self.depth.saturating_sub(1);
        if self.pretty && had_items {
            self.out.push('\n');
            self.write_indent();
        }
        self.out.push(']');
    }

    pub fn key(&mut self, key: &str) {
        if let Some(comma) = self.need_comma.last_mut() {
            if *comma {
                self.out.push(',');
            }
            *comma = false;
            if self.pretty {
                self.out.push('\n');
                self.write_indent();
            }
        }
        quote_json_string(key, &mut self.out);
        if self.pretty {
            self.out.push_str(": ");
        } else {
            self.out.push(':');
        }
        self.after_key = true;
    }

    pub fn null(&mut self) {
        self.before_item();
        self.out.push_str("null");
    }

    pub fn bool(&mut self, v: bool) {
        self.before_item();
        self.out.push_str(if v { "true" } else { "false" });
    }

    pub fn u64(&mut self, v: u64) {
        self.before_item();
        use std::fmt::Write;
        let _ = write!(self.out, "{v}");
    }

    pub fn i64(&mut self, v: i64) {
        self.before_item();
        use std::fmt::Write;
        let _ = write!(self.out, "{v}");
    }

    pub fn f64(&mut self, v: f64) {
        self.before_item();
        if !v.is_finite() {
            self.out.push_str("null");
            return;
        }
        use std::fmt::Write;
        let _ = write!(self.out, "{v}");
    }

    pub fn f32(&mut self, v: f32) {
        self.before_item();
        if !v.is_finite() {
            self.out.push_str("null");
            return;
        }
        // Round to 3 decimals for clean geometry/timestamp JSON unless integer.
        let rounded = (f64::from(v) * 1000.0).round() / 1000.0;
        use std::fmt::Write;
        let _ = write!(self.out, "{rounded}");
    }

    pub fn str(&mut self, v: &str) {
        self.before_item();
        quote_json_string(v, &mut self.out);
    }

    pub fn opt_str(&mut self, v: Option<&str>) {
        match v {
            Some(s) => self.str(s),
            None => self.null(),
        }
    }

    pub fn value(&mut self, v: &JsonValue) {
        match v {
            JsonValue::Null => self.null(),
            JsonValue::Bool(b) => self.bool(*b),
            JsonValue::Number(n) => self.f64(*n),
            JsonValue::String(s) => self.str(s),
            JsonValue::Array(items) => {
                self.begin_array();
                for item in items {
                    self.value(item);
                }
                self.end_array();
            }
            JsonValue::Object(map) => {
                self.begin_object();
                for (k, val) in map {
                    self.key(k);
                    self.value(val);
                }
                self.end_object();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_escapes() {
        let input = r#"{"a": 1, "b": -2.5e2, "c": "hi\n\"world\"\u0041\uD83D\uDE00", "d": [true, false, null]}"#;
        let val = parse_json(input).expect("parse");
        assert_eq!(val.get_f64("a"), Some(1.0));
        assert_eq!(val.get_f64("b"), Some(-250.0));
        assert_eq!(val.get_str("c"), Some("hi\n\"world\"A\u{1F600}"));
        let arr = val.get("d").and_then(JsonValue::as_array).expect("array");
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0].as_bool(), Some(true));
        assert_eq!(arr[1].as_bool(), Some(false));
        assert_eq!(arr[2], JsonValue::Null);

        let mut w = JsonWriter::compact();
        w.value(&val);
        let reparsed = parse_json(&w.finish()).expect("reparse");
        assert_eq!(val, reparsed);
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(parse_json("").is_err());
        assert!(parse_json("{\"a\": 1,}").is_err());
        assert!(parse_json("[1 2]").is_err());
        assert!(parse_json("123 trailing").is_err());
        assert!(parse_json("\"unterminated").is_err());
    }
}
