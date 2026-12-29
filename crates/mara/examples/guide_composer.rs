//! A message composer: objects, styles while typing, completion and spelling.

use mara::prelude::*;
use mara::reactive::signal;
use mara::ui::{Span, SpanStyle};
use std::ops::Range;

/// The `kind` of a mention in the draft.
const PERSON: u32 = 1;

/// Words between stars are bold; the stars stay.
fn bold_words(paragraph: &str) -> Vec<Span> {
    let at: Vec<usize> = paragraph.match_indices('*').map(|(i, _)| i).collect();
    at.as_chunks::<2>()
        .0
        .iter()
        .map(|&[open, close]| Span {
            range: open..close + 1,
            style: SpanStyle {
                weight: Some(700),
                ..SpanStyle::default()
            },
        })
        .collect()
}

struct Typos;

impl SpellCheck for Typos {
    fn check(&self, paragraph: &str) -> Vec<Range<usize>> {
        paragraph
            .match_indices("teh")
            .map(|(at, word)| at..at + word.len())
            .collect()
    }

    fn suggestions(&self, _word: &str) -> Vec<String> {
        vec!["the".into()]
    }
}

fn people(query: &str) -> Vec<Suggestion> {
    ["Maya", "Sam"]
        .iter()
        .enumerate()
        .filter(|(_, name)| name.to_lowercase().starts_with(&query.to_lowercase()))
        .map(|(id, name)| {
            Suggestion::new(*name).object(TextObject::new(PERSON, id as u64, format!("@{name}")))
        })
        .collect()
}

/// Names that a slow search finds on another thread.
fn files(query: &str) -> Suggestions {
    let query = query.to_owned();
    Suggestions::later(move |reply| {
        std::thread::spawn(move || {
            let found = Suggestion::new(format!("{query}.txt"));
            reply.send(vec![found]);
        });
    })
}

pub fn view(_cx: Scope) -> Element {
    let draft = signal(Document::default());
    let sent = signal(String::new());
    column()
        .padding(24.0)
        .gap(12.0)
        .child(text_rx(move || format!("Sent: {}", sent.get())))
        .child(
            rich_text_area(draft)
                .placeholder("Try @, #, a *bold* word or teh")
                .rows(1, 5)
                .submit_on_enter(true)
                .on_submit(move |plain| {
                    sent.set(plain.to_owned());
                    draft.set(Document::default());
                })
                .highlight(bold_words)
                .completion('@', people)
                .completion('#', files)
                .spell_check(Typos),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Composer").size(460.0, 320.0), view)
        .run()
}
