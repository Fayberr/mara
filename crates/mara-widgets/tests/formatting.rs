//! Highlighting while typing, checked on pixels.

mod common;

use common::*;
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role};
use mara_ui::{Color, Styled, column};
use mara_widgets::{Span, SpanStyle, text_area};

const TINT: Color = Color::hex(0x00c000);
const LOUD: Color = Color::hex(0xc00000);

/// Text between backticks gets a tint, text between stars turns red.
fn marks(paragraph: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    for (sign, style) in [
        (
            '`',
            SpanStyle {
                background: Some(TINT),
                ..SpanStyle::default()
            },
        ),
        (
            '*',
            SpanStyle {
                color: Some(LOUD),
                ..SpanStyle::default()
            },
        ),
    ] {
        let at: Vec<usize> = paragraph.match_indices(sign).map(|(i, _)| i).collect();
        for pair in at.as_chunks::<2>().0 {
            spans.push(Span {
                range: pair[0]..pair[1] + 1,
                style: style.clone(),
            });
        }
    }
    spans
}

fn composer() -> Mounted<Signal<String>> {
    mount(|cx| {
        let draft = cx.signal(String::new());
        let view = column()
            .width(260.0)
            .child(text_area(draft).rows(2, 4).highlight(marks));
        (draft, view)
    })
}

fn focus(app: &mut TestApp) {
    let id = app.find(role(Role::TextInput)).expect("field");
    let b = app.ui().bounds(id).expect("laid out");
    app.click_at(b.right() - 4.0, b.bottom() - 4.0);
}

/// Pixels of the field that are mostly of `color`.
fn count(app: &TestApp, color: [u8; 3]) -> usize {
    let pixels = app.pixels();
    (0..pixels.height)
        .flat_map(|y| (0..pixels.width).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let [r, g, b] = pixels.rgb_at(x, y);
            let near = |a: u8, b: u8| a.abs_diff(b) < 40;
            near(r, color[0]) && near(g, color[1]) && near(b, color[2])
        })
        .count()
}

#[test]
fn signs_stay_and_their_text_is_styled_as_soon_as_it_is_closed() {
    let mut m = composer();
    focus(&mut m.app);
    m.app.type_text("see `code");
    assert_eq!(count(&m.app, [0, 192, 0]), 0, "not closed yet");
    m.app.type_text("` and *loud*");
    assert_eq!(m.state.get_untracked(), "see `code` and *loud*");
    assert!(count(&m.app, [0, 192, 0]) > 300, "a tint behind the code");
    assert!(count(&m.app, [192, 0, 0]) > 10, "red glyphs");
    // Undone, the styles go with the sign.
    for _ in 0..8 {
        m.app.key("Backspace");
    }
    assert_eq!(count(&m.app, [192, 0, 0]), 0);
    assert!(count(&m.app, [0, 192, 0]) > 300);
}

#[test]
fn the_selection_shows_over_a_tint() {
    let mut m = composer();
    focus(&mut m.app);
    m.app.type_text("`code words`");
    let tinted = count(&m.app, [0, 192, 0]);
    m.app.key("Ctrl+A");
    assert!(
        count(&m.app, [0, 192, 0]) < tinted / 4,
        "the selection covers the tint"
    );
}

#[test]
fn a_composition_keeps_its_underline_over_highlighted_text() {
    let mut m = composer();
    focus(&mut m.app);
    m.app.type_text("``");
    m.app.key("Left");
    m.app.ime_preedit("abc", Some(3..3));
    assert!(count(&m.app, [0, 192, 0]) > 100, "composed text is styled");
    assert_eq!(m.state.get_untracked(), "``");
    m.app.ime_commit("abc");
    assert_eq!(m.state.get_untracked(), "`abc`");
}
