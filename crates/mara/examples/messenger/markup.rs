//! The little markup of messages: `**bold**`, `*italic*`, `` `code` ``, fenced
//! code, `||spoilers||`, `- ` lists, `<@id>` mentions, `:custom:` emoji and
//! links.

use crate::server::UserId;
use std::sync::Arc;

/// The `kind` of a mention in a draft.
pub const PERSON: u32 = 1;
/// The `kind` of a custom emoji in a draft.
pub const EMOJI: u32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text {
        text: String,
        bold: bool,
        italic: bool,
        code: bool,
    },
    Mention(UserId),
    Custom(String),
    Link(String),
    Spoiler(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Bullet(Vec<Inline>),
    Code(String),
}

pub fn parse(body: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = body.lines();
    let mut paragraph: Vec<Inline> = Vec::new();
    let flush = |paragraph: &mut Vec<Inline>, blocks: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(std::mem::take(paragraph)));
        }
    };
    while let Some(line) = lines.next() {
        if line.trim_start().starts_with("```") {
            flush(&mut paragraph, &mut blocks);
            let mut code = Vec::new();
            for line in lines.by_ref() {
                if line.trim_start().starts_with("```") {
                    break;
                }
                code.push(line);
            }
            blocks.push(Block::Code(code.join("\n")));
        } else if let Some(item) = line.strip_prefix("- ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Bullet(inline(item)));
        } else if line.trim().is_empty() {
            flush(&mut paragraph, &mut blocks);
        } else {
            if !paragraph.is_empty() {
                push_text(&mut paragraph, "\n", Style::default());
            }
            paragraph.extend(inline(line));
        }
    }
    flush(&mut paragraph, &mut blocks);
    blocks
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
}

fn push_text(out: &mut Vec<Inline>, add: &str, style: Style) {
    if add.is_empty() {
        return;
    }
    if let Some(Inline::Text {
        text,
        bold,
        italic,
        code: false,
    }) = out.last_mut()
        && *bold == style.bold
        && *italic == style.italic
    {
        text.push_str(add);
        return;
    }
    out.push(Inline::Text {
        text: add.to_owned(),
        bold: style.bold,
        italic: style.italic,
        code: false,
    });
}

/// The text between a marker at the start of `rest` and the next one.
fn enclosed<'a>(rest: &'a str, marker: &str) -> Option<(&'a str, usize)> {
    let inner = rest.strip_prefix(marker)?;
    let end = inner.find(marker)?;
    (end > 0).then(|| (&inner[..end], end + 2 * marker.len()))
}

fn inline(line: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut style = Style::default();
    let mut at = 0;
    let mut plain_from = 0;
    while at < line.len() {
        let rest = &line[at..];
        let found: Option<(Inline, usize)> = if let Some((code, used)) = enclosed(rest, "`") {
            let code = Inline::Text {
                text: code.to_owned(),
                bold: false,
                italic: false,
                code: true,
            };
            Some((code, used))
        } else if let Some((hidden, used)) = enclosed(rest, "||") {
            Some((Inline::Spoiler(hidden.to_owned()), used))
        } else if let Some(mention) = rest.strip_prefix("<@") {
            mention.find('>').and_then(|end| {
                let id = mention[..end].parse().ok()?;
                Some((Inline::Mention(id), end + 3))
            })
        } else if rest.starts_with(':') {
            custom(rest)
        } else if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            Some((Inline::Link(rest[..end].to_owned()), end))
        } else {
            None
        };
        if let Some((piece, used)) = found {
            push_text(&mut out, &line[plain_from..at], style);
            out.push(piece);
            at += used;
            plain_from = at;
            continue;
        }
        let toggle = if rest.starts_with("**") {
            Some((2, true))
        } else if rest.starts_with('*') {
            Some((1, false))
        } else {
            None
        };
        // A single star only counts when it opens or closes a word.
        if let Some((used, strong)) = toggle {
            push_text(&mut out, &line[plain_from..at], style);
            if strong {
                style.bold = !style.bold;
            } else {
                style.italic = !style.italic;
            }
            at += used;
            plain_from = at;
            continue;
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    push_text(&mut out, &line[plain_from..], style);
    out
}

fn custom(rest: &str) -> Option<(Inline, usize)> {
    let name_end = rest[1..].find(':')?;
    let name = &rest[1..1 + name_end];
    crate::art::custom_emoji(name)?;
    Some((Inline::Custom(name.to_owned()), name_end + 2))
}

/// The message as one line without markup, for notifications and previews.
pub fn plain(body: &str, name: impl Fn(UserId) -> Arc<str>) -> String {
    let mut out = String::new();
    for block in parse(body) {
        if !out.is_empty() {
            out.push(' ');
        }
        let inline = match block {
            Block::Code(code) => {
                out.push_str(code.lines().next().unwrap_or_default());
                continue;
            }
            Block::Paragraph(i) | Block::Bullet(i) => i,
        };
        for piece in inline {
            match piece {
                Inline::Text { text, .. } | Inline::Link(text) => {
                    out.push_str(&text.replace('\n', " "));
                }
                Inline::Mention(id) => {
                    out.push('@');
                    out.push_str(&name(id));
                }
                Inline::Custom(name) => {
                    out.push(':');
                    out.push_str(&name);
                    out.push(':');
                }
                Inline::Spoiler(_) => out.push_str("(spoiler)"),
            }
        }
    }
    out
}
