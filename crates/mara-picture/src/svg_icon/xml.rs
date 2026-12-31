//! Reads an SVG file into a flat list of its elements.

use super::SvgIconError;
use std::collections::HashMap;

pub(super) struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    /// The element around it, by its place in the list.
    pub parent: Option<usize>,
    /// Where the list goes on after all that is inside it.
    pub end: usize,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// The elements in the order of the file, and where each `id` is.
pub(super) struct Document {
    pub nodes: Vec<Node>,
    pub ids: HashMap<String, usize>,
}

impl Document {
    pub fn node(&self, at: usize) -> Option<&Node> {
        self.nodes.get(at)
    }

    /// The element that `#name` or `url(#name)` means.
    pub fn target(&self, link: &str) -> Option<usize> {
        let link = link.trim();
        let link = link
            .strip_prefix("url(")
            .and_then(|l| l.split(')').next())
            .unwrap_or(link);
        let id = link.trim().trim_matches(['"', '\'']).strip_prefix('#')?;
        self.ids.get(id).copied()
    }
}

/// How far up an end tag looks for its start, so that a damaged file cannot take long.
const LOOK_UP: usize = 32;

pub(super) fn read(input: &str) -> Result<Document, SvgIconError> {
    let mut pos = 0usize;
    let bytes = input.as_bytes();
    let mut nodes: Vec<Node> = Vec::new();
    let mut ids = HashMap::new();
    let mut open: Vec<usize> = Vec::new();
    let error = |message: &str| SvgIconError {
        message: message.into(),
    };

    while let Some(rel) = input[pos..].find('<') {
        pos += rel;
        let rest = &input[pos..];
        let skipped = [
            ("<!--", "-->", "unterminated XML comment"),
            ("<?", "?>", "unterminated processing instruction"),
            ("<!", ">", "unterminated declaration"),
        ]
        .into_iter()
        .find(|(start, ..)| rest.starts_with(start));
        if let Some((start, end, message)) = skipped {
            let length = rest[start.len()..]
                .find(end)
                .ok_or_else(|| error(message))?;
            pos += start.len() + length + end.len();
            continue;
        }
        pos += 1; // skip '<'
        if bytes.get(pos) == Some(&b'/') {
            pos += 1;
            let name = read_ident(input, &mut pos);
            skip_until(input, &mut pos, b'>');
            let found = open
                .iter()
                .rev()
                .take(LOOK_UP)
                .position(|&at| nodes.get(at).is_some_and(|node| node.name == name));
            for _ in 0..found.map_or(0, |up| up + 1) {
                let end = nodes.len();
                if let Some(node) = open.pop().and_then(|at| nodes.get_mut(at)) {
                    node.end = end;
                }
            }
            continue;
        }

        let name = read_ident(input, &mut pos);
        if name.is_empty() {
            return Err(error("expected element name after '<'"));
        }
        let (attrs, self_closing) = read_attrs(input, &mut pos)?;
        let at = nodes.len();
        let node = Node {
            name,
            attrs,
            parent: open.last().copied(),
            end: if self_closing { at + 1 } else { usize::MAX },
        };
        if let Some(id) = node.attr("id") {
            ids.entry(id.to_string()).or_insert(at);
        }
        nodes.push(node);
        if !self_closing {
            open.push(at);
        }
    }
    let end = nodes.len();
    for node in &mut nodes {
        node.end = node.end.min(end);
    }
    Ok(Document { nodes, ids })
}

fn skip_ws(input: &str, pos: &mut usize) {
    let bytes = input.as_bytes();
    while let Some(&b) = bytes.get(*pos) {
        if b.is_ascii_whitespace() {
            *pos += 1;
        } else {
            break;
        }
    }
}

fn skip_until(input: &str, pos: &mut usize, target: u8) {
    let bytes = input.as_bytes();
    while let Some(&b) = bytes.get(*pos) {
        *pos += 1;
        if b == target {
            break;
        }
    }
}

fn read_ident(input: &str, pos: &mut usize) -> String {
    let start = *pos;
    let bytes = input.as_bytes();
    while let Some(&b) = bytes.get(*pos) {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.') {
            *pos += 1;
        } else {
            break;
        }
    }
    input[start..*pos].to_string()
}

fn read_attrs(input: &str, pos: &mut usize) -> Result<(Vec<(String, String)>, bool), SvgIconError> {
    let mut attrs = Vec::new();
    let bytes = input.as_bytes();
    loop {
        skip_ws(input, pos);
        match bytes.get(*pos) {
            None => {
                return Err(SvgIconError {
                    message: "unterminated SVG tag".into(),
                });
            }
            Some(b'>') => {
                *pos += 1;
                return Ok((attrs, false));
            }
            Some(b'/') => {
                *pos += 1;
                skip_ws(input, pos);
                if bytes.get(*pos) == Some(&b'>') {
                    *pos += 1;
                    return Ok((attrs, true));
                }
                return Err(SvgIconError {
                    message: "expected '>' after '/'".into(),
                });
            }
            Some(_) => {
                let name = read_ident(input, pos);
                if name.is_empty() {
                    return Err(SvgIconError {
                        message: "expected attribute name".into(),
                    });
                }
                skip_ws(input, pos);
                if bytes.get(*pos) != Some(&b'=') {
                    continue;
                }
                *pos += 1;
                skip_ws(input, pos);
                let quote = match bytes.get(*pos) {
                    Some(&q @ (b'"' | b'\'')) => {
                        *pos += 1;
                        q
                    }
                    _ => {
                        return Err(SvgIconError {
                            message: format!("expected quoted value for attribute '{name}'"),
                        });
                    }
                };
                let start = *pos;
                while let Some(&b) = bytes.get(*pos) {
                    if b == quote {
                        break;
                    }
                    *pos += 1;
                }
                if bytes.get(*pos) != Some(&quote) {
                    return Err(SvgIconError {
                        message: format!("unterminated value for attribute '{name}'"),
                    });
                }
                let value = input[start..*pos].to_string();
                *pos += 1;
                attrs.push((name, value));
            }
        }
    }
}
