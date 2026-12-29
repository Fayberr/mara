//! What a key costs in a long rich message. Timing tests are ignored by default; run them with
//! `scripts/cargo test --release -p mara-widgets --test composer_perf -- --ignored --nocapture`.

mod common;

use common::*;
use mara_reactive::Signal;
use mara_scene::host::WindowContent;
use mara_testing::TestApp;
use mara_types::{Key, KeyCode, KeyEvent, KeyState, Modifiers, WindowEvent};
use mara_ui::{Styled, column};
use mara_widgets::{Document, Span, SpanStyle, Suggestion, TextObject, rich_text_area};
use std::time::{Duration, Instant};

const WORDS: [&str; 8] = [
    "tide", "harbor", "station", "readings", "lantern", "along", "the", "footpath",
];

/// About `chars` characters with `objects` mentions spread evenly, in paragraphs of
/// about `paragraph` characters.
fn message(chars: usize, objects: usize, paragraph: usize) -> Document {
    let mut document = Document::default();
    let (mut written, mut placed, mut line, mut word) = (0, 0, 0, 0);
    while written < chars {
        if written >= (placed + 1) * chars / (objects + 1) && placed < objects {
            document.push_object(TextObject::new(1, placed as u64, "@Sam"));
            document.push_str(" ");
            placed += 1;
            written += 2;
            line += 2;
        }
        let next = WORDS[word % WORDS.len()];
        word += 1;
        document.push_str(next);
        written += next.len() + 1;
        line += next.len() + 1;
        if line >= paragraph {
            document.push_str("\n");
            line = 0;
        } else {
            document.push_str(" ");
        }
    }
    assert_eq!(document.objects().count(), objects);
    document
}

/// Bold between stars, a slow enough stand-in for a Markdown highlighter.
fn stars(paragraph: &str) -> Vec<Span> {
    let at: Vec<usize> = paragraph.match_indices('t').map(|(i, _)| i).collect();
    at.as_chunks::<8>()
        .0
        .iter()
        .map(|c| Span {
            range: c[0]..c[1] + 1,
            style: SpanStyle {
                weight: Some(700),
                ..SpanStyle::default()
            },
        })
        .collect()
}

/// With `hooks`, what a messenger switches on: highlighting, completion and spelling.
fn composer(document: Document, hooks: bool) -> Mounted<Signal<Document>> {
    // Without the second, full render that tests compare damage with.
    let builder = TestApp::builder().size(640.0, 420.0).verify_damage(false);
    mount_with(builder, move |cx| {
        let draft = cx.signal(document.clone());
        let mut area = rich_text_area(draft).rows(1, 8).submit_on_enter(true);
        if hooks {
            area = area
                .highlight(stars)
                .completion('@', |_| vec![Suggestion::new("Sam")])
                .spell_check(|paragraph: &str| {
                    let typos = paragraph.match_indices("tide");
                    typos.map(|(at, w)| at..at + w.len()).collect::<Vec<_>>()
                });
        }
        (draft, column().width(560.0).child(area))
    })
}

fn median(mut all: Vec<Duration>) -> Duration {
    all.sort_unstable();
    all[all.len() / 2]
}

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg").unwrap_or_default()
}

fn key(app: &mut TestApp, letter: char) {
    let text = mara_types::SharedStr::from(letter.to_string());
    let mut press = KeyEvent::new(
        Key::Character(text.clone()),
        KeyCode::KeyA,
        KeyState::Pressed,
        Modifiers::default(),
    );
    press.text = Some(text);
    app.ui_mut().handle(WindowEvent::Key(press));
}

/// The UI's part of a key: the edit, layout, and building the scene.
fn ui_cost(app: &mut TestApp, keys: usize) -> Duration {
    let mut all = Vec::new();
    let mut now = app.now();
    for n in 0..keys {
        now += Duration::from_millis(16);
        let start = Instant::now();
        key(app, if n % 6 == 5 { ' ' } else { 'e' });
        let frame = app.ui_mut().frame(now);
        std::hint::black_box(frame.scene.size);
        all.push(start.elapsed());
    }
    median(all)
}

fn report(name: &str, paragraph: usize, at_start: bool, hooks: bool) {
    let mut m = composer(message(4000, 50, paragraph), hooks);
    let b = m
        .app
        .ui()
        .bounds(
            m.app
                .find_all(mara_testing::role(mara_testing::Role::TextInput))[0],
        )
        .expect("laid out");
    m.app.click_at(b.right() - 4.0, b.bottom() - 4.0);
    if at_start {
        m.app.key("Ctrl+Home");
    }
    let ui = ui_cost(&mut m.app, 60);
    let mut whole = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        m.app.type_text("a");
        whole.push(start.elapsed());
    }
    println!(
        "{name}: ui {ui:?}, with CPU raster {:?}, load {}",
        median(whole),
        load().trim()
    );
    assert!(ui < Duration::from_millis(2), "{name}: {ui:?} per key");
}

#[test]
#[ignore = "timing, release only"]
fn typing_in_a_long_message() {
    for hooks in [false, true] {
        let with = if hooks { ", with all hooks" } else { "" };
        let end = |name: &str| format!("{name}, typing at the end{with}");
        report(&end("paragraphs of 250"), 250, false, hooks);
        let start = format!("paragraphs of 250, typing at the start{with}");
        report(&start, 250, true, hooks);
        report(&end("paragraphs of 1000"), 1000, false, hooks);
        report(&end("one paragraph"), 100_000, false, hooks);
    }
}
