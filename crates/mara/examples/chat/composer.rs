//! The message composer: Markdown styled as it is typed, people, channels, emoji and
//! commands completed at the caret, and a small spell checker.

use crate::messages::face;
use crate::model::{CHANNELS, Chat, PEOPLE};
use crate::style::{Colors, HASH, SEND, action, colors, icon};
use mara::prelude::*;
use mara::reactive::{effect, signal, untrack};
use mara::ui::{ImageId, Span, SpanStyle, TextRun};
use mara::widgets::Insertion;
use std::ops::Range;
use std::rc::Rc;

/// What the objects in a draft stand for.
const PERSON: u32 = 1;
const CHANNEL: u32 = 2;
const EMOJI: u32 = 3;

pub fn composer(chat: &Chat) -> Element {
    let dark = chat.dark;
    let reply = chat.reply;
    let typing = chat.typing;
    let sends = chat.clone();
    column()
        .padding((9.0, 18.0))
        .gap(5.0)
        .shrink(0.0)
        .border_top_rx(move || (1.0, colors(dark.get()).line))
        .child(show(
            move || reply.with(Option::is_some),
            move |_| reply_bar(reply, dark),
        ))
        .child(
            row()
                .gap(9.0)
                .align(Align::End)
                .child(
                    column()
                        .grow(1.0)
                        .basis(0.0)
                        .min_width(0.0)
                        .child(field(chat)),
                )
                .child(send_button(dark, move || sends.send())),
        )
        .child(
            row()
                .height(18.0)
                .padding((2.0, 0.0))
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .color_rx(move || colors(dark.get()).muted)
                .child(
                    text_rx(move || if typing.get() { "Sam is typing…" } else { "" })
                        .font_size(11.0),
                )
                .child(text("Shift + Enter for a new line").font_size(10.0)),
        )
}

/// The text field, whose document keeps the chat's plain draft up to date.
fn field(chat: &Chat) -> impl IntoElement {
    let dark = chat.dark;
    let draft = chat.draft;
    let document = signal(Document::from(draft.get_untracked()));
    // The app clears the draft after sending and on another channel.
    effect(move || {
        let plain = draft.get();
        untrack(|| {
            if document.with(Document::plain_text) != plain {
                document.set(Document::from(plain));
            }
        });
    });
    let custom: Rc<Vec<(&str, Image)>> = Rc::new(custom_emoji());
    let (views, rows) = (custom.clone(), custom.clone());
    let sends = chat.clone();
    rich_text_area(document)
        .rows(1, 5)
        .placeholder("Write a message…")
        .test_id("composer")
        .radius(10.0)
        .padding((8.0, 11.0))
        .aria_label("Message")
        .submit_on_enter(true)
        .on_change(move |plain| draft.set(plain.to_owned()))
        .on_submit(move |_| sends.send())
        .object_view(move |object| object_view(object, &views, dark))
        .highlight(move |paragraph| markdown(paragraph, colors(dark.get_untracked())))
        .completion('@', people)
        .completion('#', channels)
        .completion(':', move |query| emoji(query, &custom))
        .completion_at_start('/', commands)
        .suggestion_view(move |suggestion| suggestion_row(suggestion, &rows, dark))
        .spell_check(Typos)
}

fn reply_bar(reply: Signal<Option<SharedStr>>, dark: Signal<bool>) -> Element {
    row()
        .gap(8.0)
        .align(Align::Center)
        .child(
            text_rx(move || format!("Replying to {}", reply.get().unwrap_or_default()))
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .font_size(11.0)
                .text_wrap(false)
                .ellipsis(true)
                .color_rx(move || colors(dark.get()).muted),
        )
        .child(action(
            dark,
            "Cancel reply",
            crate::style::CROSS,
            move || {
                reply.set(None);
            },
        ))
}

fn send_button(dark: Signal<bool>, send: impl FnMut() + 'static) -> Element {
    let ink = move || {
        if dark.get() {
            Color::hex(0x19322a)
        } else {
            Color::WHITE
        }
    };
    row()
        .width(77.0)
        .height(37.0)
        .shrink(0.0)
        .radius(9.0)
        .gap(4.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .role(Role::Button)
        .aria_label("Send")
        .cursor(CursorIcon::Pointer)
        .test_id("send")
        .bg_rx(move || colors(dark.get()).accent)
        .color_rx(ink)
        .hover(move |s| s.opacity(0.85))
        .focus_visible(move |s| s.opacity(0.85))
        .on_click(send)
        .child(icon(SEND, ink))
        .child(text("Send").font_weight(680).font_size(12.0))
}

fn pill(label: SharedStr, dark: Signal<bool>) -> Element {
    row()
        .height(18.0)
        .padding((0.0, 5.0))
        .radius(4.0)
        .align(Align::Center)
        .bg_rx(move || colors(dark.get()).wash)
        .child(
            text(label)
                .font_size(12.0)
                .font_weight(620)
                .color_rx(move || colors(dark.get()).accent),
        )
}

fn object_view(object: &TextObject, custom: &[(&str, Image)], dark: Signal<bool>) -> Element {
    let picture = (object.kind == EMOJI)
        .then(|| custom.get(usize::try_from(object.id).ok()?))
        .flatten();
    match picture {
        Some((_, picture)) => image(picture.clone()).size(17.0),
        None => pill(object.text.clone(), dark),
    }
}

/// Whether some word of `name` starts with `query`, whatever the case.
fn matches(name: &str, query: &str) -> bool {
    let query = query.to_lowercase();
    name.to_lowercase()
        .split([' ', '-'])
        .any(|word| word.starts_with(&query))
}

fn people(query: &str) -> Vec<Suggestion> {
    PEOPLE
        .iter()
        .enumerate()
        .filter(|(_, person)| matches(person.name, query))
        .map(|(id, person)| {
            let first = person.name.split(' ').next().unwrap_or(person.name);
            Suggestion::new(person.name)
                .detail(person.presence)
                .object(TextObject::new(PERSON, id as u64, format!("@{first}")))
        })
        .collect()
}

fn channels(query: &str) -> Vec<Suggestion> {
    CHANNELS
        .iter()
        .enumerate()
        .filter(|(_, name)| matches(name, query))
        .map(|(id, name)| {
            let object = TextObject::new(CHANNEL, id as u64, format!("#{name}"));
            Suggestion::new(*name).object(object)
        })
        .collect()
}

/// The emoji the bundled font has, and the team's own pictures.
fn emoji(query: &str, custom: &[(&str, Image)]) -> Vec<Suggestion> {
    // A lone colon is often punctuation.
    if query.is_empty() {
        return Vec::new();
    }
    let own = custom.iter().enumerate().map(|(id, (name, _))| {
        let object = TextObject::new(EMOJI, id as u64, format!(":{name}:"));
        Suggestion::new(format!(":{name}:"))
            .detail("Team emoji")
            .object(object)
    });
    let standard = [
        ("thumbsup", "\u{1F44D}"),
        ("smile", "\u{1F600}"),
        ("heart", "\u{2764}\u{FE0F}"),
        ("rainbow", "\u{1F308}"),
    ];
    let standard = standard
        .into_iter()
        .map(|(name, glyph)| Suggestion::new(format!(":{name}:")).text(glyph));
    own.chain(standard)
        .filter(|s| s.label.trim_start_matches(':').starts_with(query))
        .collect()
}

fn commands(query: &str) -> Vec<Suggestion> {
    [
        ("tide", "Low water at 09:10, back on the path by 10:40."),
        ("checkin", "Back at the shelter, all readings logged."),
        ("kettle", "The kettle is on."),
    ]
    .into_iter()
    .filter(|(name, _)| name.starts_with(query))
    .map(|(name, message)| {
        Suggestion::new(format!("/{name}"))
            .detail(message)
            .text(message)
    })
    .collect()
}

fn suggestion_row(
    suggestion: &Suggestion,
    custom: &[(&str, Image)],
    dark: Signal<bool>,
) -> Element {
    let lead = match &suggestion.insert {
        Insertion::Object(o) if o.kind == PERSON => Some(face(o.id as usize % PEOPLE.len(), 22.0)),
        Insertion::Object(o) if o.kind == CHANNEL => {
            Some(icon(HASH, move || colors(dark.get()).accent))
        }
        Insertion::Object(o) if o.kind == EMOJI => Some(object_view(o, custom, dark)),
        Insertion::Text(glyph) if suggestion.label.starts_with(':') => {
            Some(text(glyph.clone()).font_size(15.0))
        }
        _ => None,
    };
    row()
        .grow(1.0)
        .min_width(0.0)
        .align(Align::Center)
        .gap(8.0)
        .children(lead.map(|lead| {
            row()
                .width(22.0)
                .shrink(0.0)
                .justify(Justify::Center)
                .child(lead)
        }))
        .child(
            // Two sizes of text, so they share a baseline rather than a middle.
            row()
                .grow(1.0)
                .min_width(0.0)
                .align(Align::Baseline)
                .gap(8.0)
                .child(
                    text(suggestion.label.clone())
                        .shrink(1.0)
                        .min_width(0.0)
                        .max_lines(1)
                        .ellipsis(true)
                        .font_size(12.0)
                        .font_weight(620),
                )
                .child(
                    text(suggestion.detail.clone())
                        .shrink(0.0)
                        .max_width(110.0)
                        .font_size(11.0)
                        .max_lines(1)
                        .ellipsis(true)
                        .color_rx(move || colors(dark.get()).muted),
                ),
        )
}

/// A few common slips. A real app would ask the system's dictionary.
struct Typos;

const SLIPS: [(&str, &str); 9] = [
    ("teh", "the"),
    ("recieve", "receive"),
    ("seperate", "separate"),
    ("definately", "definitely"),
    ("occured", "occurred"),
    ("untill", "until"),
    ("wich", "which"),
    ("tommorow", "tomorrow"),
    ("beleive", "believe"),
];

impl SpellCheck for Typos {
    fn check(&self, paragraph: &str) -> Vec<Range<usize>> {
        let mut words = Vec::new();
        let mut start = None;
        let mut code = false;
        for (at, c) in paragraph.char_indices().chain([(paragraph.len(), ' ')]) {
            if c.is_alphabetic() {
                start.get_or_insert(at);
                continue;
            }
            if let Some(from) = start.take()
                && !code
                && SLIPS
                    .iter()
                    .any(|(slip, _)| paragraph[from..at].eq_ignore_ascii_case(slip))
            {
                words.push(from..at);
            }
            code ^= c == '`';
        }
        words
    }

    fn suggestions(&self, word: &str) -> Vec<String> {
        SLIPS
            .iter()
            .filter(|(slip, _)| word.eq_ignore_ascii_case(slip))
            .map(|(_, right)| {
                let mut right = (*right).to_owned();
                if word.starts_with(char::is_uppercase)
                    && let Some(first) = right.get_mut(..1)
                {
                    first.make_ascii_uppercase();
                }
                right
            })
            .collect()
    }
}

/// One parsed inline Markdown token with its outer (including signs) and inner byte ranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MdKind {
    Code,
    Link,
    Bold,
    Strike,
    Spoiler,
    Italic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MdToken {
    whole: Range<usize>,
    inner: Range<usize>,
    kind: MdKind,
}

/// Parses one paragraph using the same `pairs`/`links` rules as the composer highlighter.
fn parse_tokens(paragraph: &str) -> Vec<MdToken> {
    let mut rest = paragraph.as_bytes().to_vec();
    let mut tokens = Vec::new();
    for (whole, inner) in pairs(&rest, "`") {
        tokens.push(MdToken {
            whole: whole.clone(),
            inner: inner.clone(),
            kind: MdKind::Code,
        });
        rest[whole].fill(b'x');
    }
    for range in links(&rest) {
        tokens.push(MdToken {
            whole: range.clone(),
            inner: range.clone(),
            kind: MdKind::Link,
        });
        rest[range].fill(b'x');
    }
    for (sign, kind) in [
        ("**", MdKind::Bold),
        ("~~", MdKind::Strike),
        ("||", MdKind::Spoiler),
        ("*", MdKind::Italic),
        ("_", MdKind::Italic),
    ] {
        for (whole, inner) in pairs(&rest, sign) {
            tokens.push(MdToken {
                whole: whole.clone(),
                inner: inner.clone(),
                kind,
            });
            // Blank out consumed signs and insides so nested tokens are never split across runs.
            rest[whole].fill(b'x');
        }
    }
    tokens.sort_by_key(|t| t.whole.start);
    tokens
}

/// Renders a sent message with the composer's Markdown parser and signs hidden.
pub(crate) fn message_body(body: SharedStr, dark: Signal<bool>) -> Element {
    let s = body.as_str();
    let has_tokens = s.split('\n').any(|line| !parse_tokens(line).is_empty());
    if !has_tokens {
        return text(body).line_height(LineHeight::Px(20.0));
    }
    let mut runs: Vec<TextRun> = Vec::new();
    for (li, line) in s.split('\n').enumerate() {
        if li > 0 {
            runs.push(mara::prelude::span("\n"));
        }
        let tokens = parse_tokens(line);
        let mut at = 0;
        for tok in tokens {
            if tok.whole.start > at {
                runs.push(mara::prelude::span(line[at..tok.whole.start].to_owned()));
            }
            let inner = line[tok.inner.clone()].to_owned();
            let run = match tok.kind {
                MdKind::Code => inline(
                    row()
                        .height(18.0)
                        .padding((0.0, 3.0))
                        .radius(4.0)
                        .bg_rx(move || colors(dark.get()).sidebar)
                        .border_width(1.0)
                        .border_color_rx(move || colors(dark.get()).line)
                        .align(Align::Center)
                        .child(
                            text(inner)
                                .font_family("JetBrains Mono")
                                .font_size(11.5)
                                .color_rx(move || colors(dark.get()).ink),
                        ),
                ),
                MdKind::Link => mara::prelude::span(inner)
                    .color_rx(move || colors(dark.get()).accent)
                    .underline(),
                MdKind::Bold => mara::prelude::span(inner).bold(),
                MdKind::Strike => mara::prelude::span(inner).strikethrough(),
                MdKind::Spoiler => inline(
                    row()
                        .height(18.0)
                        .padding((0.0, 4.0))
                        .radius(4.0)
                        .bg_rx(move || colors(dark.get()).line)
                        .align(Align::Center)
                        .child(
                            text(inner)
                                .font_size(12.5)
                                .color_rx(move || colors(dark.get()).muted),
                        ),
                ),
                MdKind::Italic => mara::prelude::span(inner).italic(),
            };
            runs.push(run);
            at = tok.whole.end;
        }
        if at < line.len() {
            runs.push(mara::prelude::span(line[at..].to_owned()));
        }
    }
    rich_text(runs).line_height(LineHeight::Px(20.0))
}

/// Styles the Markdown of one paragraph. The signs stay, muted, so that what is sent is
/// what is seen. Code is taken first and nothing inside it is read as anything else.
fn markdown(paragraph: &str, p: Colors) -> Vec<Span> {
    let mut spans = Vec::new();
    // Code and links are read once; their insides are blanked so signs there do not count.
    let mut rest = paragraph.as_bytes().to_vec();
    let code = SpanStyle {
        family: Some("JetBrains Mono".into()),
        size: Some(12.0),
        background: Some(p.wash),
        ..SpanStyle::default()
    };
    for (whole, inner) in pairs(&rest, "`") {
        spans.push(span(whole.clone(), code.clone()));
        rest[inner].fill(b'x');
    }
    let link = SpanStyle {
        color: Some(p.accent),
        underline: Some(true),
        ..SpanStyle::default()
    };
    for range in links(&rest) {
        spans.push(span(range.clone(), link.clone()));
        rest[range].fill(b'x');
    }
    let styles: [(&str, SpanStyle); 5] = [
        (
            "**",
            SpanStyle {
                weight: Some(700),
                ..SpanStyle::default()
            },
        ),
        (
            "~~",
            SpanStyle {
                strikethrough: Some(true),
                ..SpanStyle::default()
            },
        ),
        (
            "||",
            SpanStyle {
                // A spoiler is readable here, but visibly covered.
                background: Some(p.line),
                color: Some(p.muted),
                ..SpanStyle::default()
            },
        ),
        (
            "*",
            SpanStyle {
                italic: Some(true),
                ..SpanStyle::default()
            },
        ),
        (
            "_",
            SpanStyle {
                italic: Some(true),
                ..SpanStyle::default()
            },
        ),
    ];
    let signs = SpanStyle {
        color: Some(p.muted),
        ..SpanStyle::default()
    };
    for (sign, style) in styles {
        for (whole, inner) in pairs(&rest, sign) {
            spans.push(span(inner.clone(), style.clone()));
            spans.push(span(whole.start..inner.start, signs.clone()));
            spans.push(span(inner.end..whole.end, signs.clone()));
            // Taken, so that "**" is not also read as two of "*".
            rest[whole.start..inner.start].fill(b' ');
            rest[inner.end..whole.end].fill(b' ');
        }
    }
    spans
}

fn span(range: Range<usize>, style: SpanStyle) -> Span {
    Span { range, style }
}

/// Stretches between two `sign`s, as the whole range and the inside. The inside does not
/// start or end with a space, and `_` only counts at the edges of words.
fn pairs(text: &[u8], sign: &str) -> Vec<(Range<usize>, Range<usize>)> {
    let sign = sign.as_bytes();
    let n = sign.len();
    let word = |i: Option<&u8>| i.is_some_and(u8::is_ascii_alphanumeric);
    let space = |i: Option<&u8>| i.is_none_or(u8::is_ascii_whitespace);
    let at = |i: usize| text.get(i..i + n) == Some(sign);
    let mut found = Vec::new();
    let mut i = 0;
    while i + n <= text.len() {
        let opens =
            at(i) && !space(text.get(i + n)) && !(sign == b"_" && i > 0 && word(text.get(i - 1)));
        if !opens {
            i += 1;
            continue;
        }
        let close = (i + n + 1..(text.len() + 1).saturating_sub(n)).find(|&j| {
            at(j) && !space(text.get(j - 1)) && !(sign == b"_" && word(text.get(j + n)))
        });
        match close {
            Some(j) => {
                found.push((i..j + n, i + n..j));
                i = j + n;
            }
            None => i += n,
        }
    }
    found
}

/// Web addresses, without punctuation that ends the sentence around them.
fn links(text: &[u8]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if !(rest.starts_with(b"https://") || rest.starts_with(b"http://")) {
            i += 1;
            continue;
        }
        let mut end = i + rest
            .iter()
            .position(|b| b.is_ascii_whitespace() || *b == b')' || *b == b'>')
            .unwrap_or(rest.len());
        while end > i && matches!(text[end - 1], b'.' | b',' | b'!' | b'?' | b':') {
            end -= 1;
        }
        found.push(i..end);
        i = end.max(i + 1);
    }
    found
}

/// Small round pictures for the team's own emoji, drawn here to need no files.
fn custom_emoji() -> Vec<(&'static str, Image)> {
    const SIDE: u32 = 64;
    let picture = |id: u64, paint: &dyn Fn(f32, f32) -> Color| {
        let mut pixels = Vec::with_capacity((SIDE * SIDE) as usize);
        for y in 0..SIDE {
            for x in 0..SIDE {
                // From -1 to 1 across the picture.
                let at = |v: u32| (v as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
                let (u, v) = (at(x), at(y));
                // The disc's edge, one pixel soft.
                let cover = ((1.0 - u.hypot(v)) * SIDE as f32 / 2.0 + 0.5).clamp(0.0, 1.0);
                let color = paint(u, v);
                pixels.push(color.with_alpha(color.a * cover).to_premul_bgra8());
            }
        }
        Image::new(ImageId(0x454D_4F4A_0000 + id), (SIDE, SIDE), 0, pixels)
    };
    let tide = picture(0, &|u, v| {
        let wave = 0.18 * (u * 4.6).sin();
        match v - wave {
            d if d > 0.38 => Color::hex(0x1f5f73),
            d if d > -0.02 => Color::hex(0x3f8f9c),
            d if d > -0.2 => Color::hex(0xf4f7f2),
            _ => Color::hex(0xbfe0e4),
        }
    });
    let sunny = picture(1, &|u, v| {
        if u.hypot(v) < 0.52 {
            Color::hex(0xf2b134)
        } else {
            Color::hex(0xfbe3a3)
        }
    });
    let sprout = picture(2, &|u, v| {
        let leaf = |cx: f32, cy: f32| ((u - cx) * 1.2).hypot((v - cy) * 2.0) < 0.55;
        if leaf(-0.36, -0.18) || leaf(0.36, -0.34) || (u.abs() < 0.09 && v > -0.2 && v < 0.7) {
            Color::hex(0x2f7d4f)
        } else {
            Color::hex(0xd9ead3)
        }
    });
    vec![("tide", tide), ("sunny", sunny), ("sprout", sprout)]
}

#[cfg(test)]
mod tests;
