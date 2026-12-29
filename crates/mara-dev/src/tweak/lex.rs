//! Just enough of Rust's lexical grammar to find literals reliably: comments,
//! every string form, characters as opposed to lifetimes, numbers and names.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Ident,
    Number,
    Str,
    /// Characters and byte strings: literals that cannot be tweaked.
    Other,
    Punct(u8),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    /// 1-based, as `line!()` and `column!()` count: columns in characters.
    pub line: u32,
    pub column: u32,
}

fn ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn ident_part(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Splits `source` into tokens, leaving out white space and comments.
pub(super) fn lex(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut at = 0;
    let (mut line, mut line_start) = (1u32, 0usize);
    let (mut column, mut counted) = (1u32, 0usize);
    while let Some(c) = source[at..].chars().next() {
        let rest = &source[at..];
        let (kind, len) = if c.is_whitespace() {
            (None, c.len_utf8())
        } else if rest.starts_with("//") {
            (None, rest.find('\n').unwrap_or(rest.len()))
        } else if rest.starts_with("/*") {
            (None, block_comment(rest))
        } else if let Some(len) = raw_string(rest) {
            let kind = if rest.starts_with('r') {
                Kind::Str
            } else {
                Kind::Other
            };
            (Some(kind), len)
        } else if c == '"' {
            (Some(Kind::Str), quoted(rest, '"'))
        } else if rest.starts_with("b\"") || rest.starts_with("c\"") {
            (Some(Kind::Other), 1 + quoted(&rest[1..], '"'))
        } else if rest.starts_with("b'") {
            (Some(Kind::Other), 1 + quoted(&rest[1..], '\''))
        } else if c == '\'' {
            character(rest)
        } else if c.is_ascii_digit() {
            (Some(Kind::Number), number(rest))
        } else if ident_start(c) {
            // Raw identifiers: `r#type`.
            let skip = if rest.starts_with("r#") { 2 } else { 0 };
            let len = rest[skip..]
                .find(|c| !ident_part(c))
                .unwrap_or(rest.len() - skip);
            (Some(Kind::Ident), skip + len)
        } else {
            let kind = if c.is_ascii() {
                Some(Kind::Punct(c as u8))
            } else {
                Some(Kind::Other)
            };
            (kind, c.len_utf8())
        };
        let len = len.max(c.len_utf8());
        if let Some(kind) = kind {
            column += source[counted..at].chars().count() as u32;
            counted = at;
            tokens.push(Token {
                kind,
                start: at,
                end: at + len,
                line,
                column,
            });
        }
        for (i, b) in source.as_bytes()[at..at + len].iter().enumerate() {
            if *b == b'\n' {
                line += 1;
                line_start = at + i + 1;
            }
        }
        at += len;
        if counted < line_start {
            (counted, column) = (line_start, 1);
        }
    }
    tokens
}

fn block_comment(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    let (mut at, mut depth) = (0, 0u32);
    while at < bytes.len() {
        if bytes[at..].starts_with(b"/*") {
            depth += 1;
            at += 2;
        } else if bytes[at..].starts_with(b"*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += 1;
        }
    }
    bytes.len()
}

/// Length of `r"..."`, `r#"..."#`, `br"..."` or `cr"..."` at the start.
fn raw_string(rest: &str) -> Option<usize> {
    let prefix = if rest.starts_with('r') {
        1
    } else if rest.starts_with("br") || rest.starts_with("cr") {
        2
    } else {
        return None;
    };
    let hashes = rest[prefix..].bytes().take_while(|&b| b == b'#').count();
    let open = prefix + hashes;
    if rest.as_bytes().get(open) != Some(&b'"') {
        return None;
    }
    let close = format!("\"{}", "#".repeat(hashes));
    let body = open + 1;
    Some(
        rest[body..]
            .find(&close)
            .map_or(rest.len(), |i| body + i + close.len()),
    )
}

/// Length of a quoted literal with escapes, including both quotes.
fn quoted(rest: &str, quote: char) -> usize {
    let mut chars = rest.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if c == quote {
            return i + 1;
        }
    }
    rest.len()
}

/// A character literal, or the apostrophe that starts a lifetime.
fn character(rest: &str) -> (Option<Kind>, usize) {
    let mut chars = rest.char_indices().skip(1);
    match (chars.next(), chars.next()) {
        (Some((_, '\\')), _) => (Some(Kind::Other), quoted(rest, '\'')),
        (Some(_), Some((i, '\''))) => (Some(Kind::Other), i + 1),
        _ => (Some(Kind::Punct(b'\'')), 1),
    }
}

fn number(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    let hex = rest.starts_with("0x");
    let word = |from: usize| {
        let mut at = from;
        while let Some(&b) = bytes.get(at) {
            let sign = (b == b'+' || b == b'-') && !hex && matches!(bytes[at - 1], b'e' | b'E');
            if b.is_ascii_alphanumeric() || b == b'_' || sign {
                at += 1;
            } else {
                break;
            }
        }
        at
    };
    let mut at = word(1);
    if bytes.get(at) == Some(&b'.') {
        match bytes.get(at + 1) {
            Some(d) if d.is_ascii_digit() => at = word(at + 1),
            // `1.` is a float, `1..2` is a range and `1.max(2)` is a call.
            Some(&b) if b == b'.' || b == b'_' || b.is_ascii_alphabetic() => {}
            _ => at += 1,
        }
    }
    at
}
