use mara::prelude::*;
use mara::widgets::{Span, SpanStyle};

use crate::style::*;

use super::Studio;

const CODE: &str = "JetBrains Mono";
const CODE_TOP: f32 = 6.0;
/// 20 logical pixels are whole device pixels at 1.0, 1.25, 1.5 and 2.0. Mara rounds the lines of
/// a text field one by one but those of a text as a whole, so other heights let numbers drift.
const LINE: LineHeight = LineHeight::Px(20.0);

pub(super) fn view(cx: Scope, studio: Studio) -> Element {
    let theme = use_theme();
    let handle = cx.text_handle();
    let tab_bar = row()
        .height(40.0)
        .shrink(0.0)
        .padding_x(8.0)
        .align(Align::Center)
        .gap(4.0)
        .overflow_x(Overflow::Scroll)
        .bg_rx(tone(|p| p.surface))
        .child(each(
            studio.tabs,
            |id| *id,
            move |_, id| {
                let id = id.get_untracked();
                let accent = tone(|p| p.accent_subtle);
                row()
                    .align(Align::Center)
                    .height(32.0)
                    .gap(3.0)
                    .padding_x(4.0)
                    .shrink(0.0)
                    .radius_rx(settings().radius)
                    .bg_rx(move || {
                        if studio.current.get() == id {
                            accent()
                        } else {
                            Color::TRANSPARENT
                        }
                    })
                    .child(
                        button(studio.name(id))
                            .ghost()
                            .small()
                            .on_click(move || studio.open(id)),
                    )
                    .child(action("Close tab", CLOSE, move || studio.close(id)).size(25.0))
            },
        ));
    // One text with the face, size and line height of the code, so that both round their lines
    // alike at every scale and number n stays on line n.
    let lines = text_rx(move || {
        let count = studio.doc.with(|d| d.text().split('\n').count()).max(1);
        (1..=count)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })
    .test_id("studio-lines")
    .width(34.0)
    .shrink(0.0)
    .margin_left(8.0)
    .text_align(TextAlign::Right)
    .font_family(CODE)
    .font_size(12.0)
    .line_height(LINE)
    .color_rx(tone(|p| p.text_muted));
    column()
        .grow(1.0)
        .min_height(0.0)
        .min_width(0.0)
        .child(tab_bar)
        .child(
            row()
                .height(33.0)
                .shrink(0.0)
                .padding_x(14.0)
                .align(Align::Center)
                .gap(8.0)
                .child(kicker("TIDEBOOK"))
                .child(glyph(CHEVRON, 12.0, tone(|p| p.text_muted)))
                .child(
                    text_rx(move || studio.path(studio.current.get()))
                        .font_size(12.0)
                        .ellipsis(true),
                ),
        )
        .child(
            row()
                .grow(1.0)
                .min_height(0.0)
                .min_width(0.0)
                .child(
                    row()
                        .grow(1.0)
                        .min_height(0.0)
                        .min_width(0.0)
                        .align(Align::Start)
                        .overflow_y(Overflow::Scroll)
                        .test_id("studio-editor-scroll")
                        .child(lines.margin_top(CODE_TOP))
                        .child(
                            // A text area always wraps, so it gets the room of the longest line
                            // and scrolls sideways under its numbers.
                            row()
                                .grow(1.0)
                                .min_width(0.0)
                                .overflow_x(Overflow::Scroll)
                                .child(
                                    rich_text_area(studio.doc)
                                        .handle(handle)
                                        .rows(1, 400)
                                        .font_family(CODE)
                                        .font_size(12.0)
                                        .line_height(LINE)
                                        .bg(Color::TRANSPARENT)
                                        .border(0.0, Color::TRANSPARENT)
                                        .padding((CODE_TOP, 12.0))
                                        .highlight(move |line| {
                                            syntax(line, theme.with_untracked(|t| t.dark))
                                        })
                                        .grow(1.0)
                                        .shrink(0.0)
                                        .min_width(500.0)
                                        .test_id("studio-editor"),
                                ),
                        ),
                )
                .child(minimap(studio, handle)),
        )
}

fn syntax(line: &str, dark: bool) -> Vec<Span> {
    let [keyword, literal, comment] = if dark {
        [0xc5a9ed, 0x9edec1, 0x93aeb3]
    } else {
        [0x6a438d, 0x0d6649, 0x476669]
    };
    let span = |range, color| Span {
        range,
        style: SpanStyle {
            color: Some(Color::hex(color)),
            ..SpanStyle::default()
        },
    };
    let comment_start = line.find("//").unwrap_or(line.len());
    let prefix = &line[..comment_start];
    let mut spans = Vec::new();
    let mut start = 0;
    for (index, ch) in prefix
        .char_indices()
        .chain(std::iter::once((prefix.len(), ' ')))
    {
        if ch.is_alphanumeric() || ch == '_' {
            continue;
        }
        let token = &prefix[start..index];
        if [
            "use", "pub", "const", "fn", "let", "if", "return", "struct", "impl", "for", "mod",
            "as", "self", "Self", "mut",
        ]
        .contains(&token)
        {
            spans.push(span(start..index, keyword));
        } else if token.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            spans.push(span(start..index, literal));
        }
        start = (index + ch.len_utf8()).min(prefix.len());
    }
    if comment_start < line.len() {
        spans.push(span(comment_start..line.len(), comment));
    }
    spans
}

fn minimap(studio: Studio, handle: TextHandle) -> Element {
    let wash = tone(|p| p.surface);
    let ink = tone(|p| p.accent_text);
    let accent = tone(|p| p.text_muted);
    canvas(move |p, size| {
        p.fill_rect(Rect::new(0.0, 0.0, size.width, size.height), wash());
        studio.doc.with(|d| {
            for (i, line) in d.text().lines().take(200).enumerate() {
                let trim = line.trim_start();
                let x = 7.0 + ((line.len() - trim.len()) as f32 * 0.7).round();
                let y = 12.0 + 3.0 * i as f32;
                let width = (trim.chars().count() as f32 * 0.93)
                    .round()
                    .min(size.width - x - 5.0);
                if width > 0.0 {
                    let color = if trim.starts_with("pub ") {
                        ink()
                    } else {
                        accent().with_alpha(0.55)
                    };
                    p.fill_rect(Rect::new(x, y, width, 1.0), color);
                }
            }
        });
    })
    .width(82.0)
    .shrink(0.0)
    .role(Role::Button)
    .aria_label("Go to line from minimap")
    .cursor(CursorIcon::Pointer)
    .on_click_event(move |e| {
        let row = ((e.local_position().y - 12.0) / 3.0).max(0.0) as usize;
        let byte = studio
            .doc
            .with_untracked(|d| d.text().split_inclusive('\n').take(row).map(str::len).sum());
        handle.focus();
        handle.set_selection(byte..byte);
    })
}
