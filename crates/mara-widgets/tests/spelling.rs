//! Spell checking through real events and a real checking thread.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_scene::host::WindowContent;
use mara_testing::{Rect, Role, TestApp, role, role_name};
use mara_types::{
    Modifiers, Point, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType,
    WindowEvent,
};
use mara_ui::{Color, Styled, column};
use mara_widgets::{SpellCheck, text_area};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Flags "teh" and "wrold", and remembers what it was asked.
#[derive(Clone, Default)]
struct Typos(Arc<Mutex<Vec<String>>>);

impl SpellCheck for Typos {
    fn check(&self, paragraph: &str) -> Vec<Range<usize>> {
        self.0.lock().expect("asked").push(paragraph.to_owned());
        let mut found: Vec<Range<usize>> = ["teh", "wrold"]
            .iter()
            .flat_map(|typo| paragraph.match_indices(typo))
            .map(|(at, word)| at..at + word.len())
            .collect();
        found.sort_by_key(|r| r.start);
        found
    }

    fn suggestions(&self, word: &str) -> Vec<String> {
        match word {
            "teh" => vec!["the".into(), "tea".into()],
            _ => Vec::new(),
        }
    }
}

impl Typos {
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().expect("asked"))
    }
}

fn composer(checker: Typos) -> Mounted<Signal<String>> {
    let mut m = mount(move |cx: Scope| {
        let draft = cx.signal(String::new());
        let view = column()
            .width(260.0)
            .child(text_area(draft).rows(3, 5).spell_check(checker.clone()));
        (draft, view)
    });
    // A color no glyph's antialiasing comes near.
    m.theme.update(|t| t.colors.danger = Color::hex(0xff00ff));
    m.app.render();
    m
}

fn field(app: &TestApp) -> Rect {
    let id = app.find(role(Role::TextInput)).expect("field");
    app.ui().bounds(id).expect("laid out")
}

fn focus(app: &mut TestApp) {
    let b = field(app);
    app.click_at(b.right() - 4.0, b.bottom() - 4.0);
}

/// Pixels of the danger color inside the field, by column.
fn underlined(m: &Mounted<Signal<String>>) -> Vec<u32> {
    let danger = m.theme.with_untracked(|t| t.colors.danger);
    let want = [danger.r, danger.g, danger.b].map(|c| (c * 255.0).round() as u8);
    let b = field(&m.app);
    let pixels = m.app.pixels();
    (b.x as u32 + 2..b.right() as u32 - 2)
        .flat_map(|x| (b.y as u32 + 2..b.bottom() as u32 - 2).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            let got = pixels.rgb_at(x, y);
            got.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 70)
        })
        .map(|(x, _)| x)
        .collect()
}

/// Lets the pause pass and waits for the checking thread's answer.
fn wait_for(app: &mut TestApp, mut done: impl FnMut(&TestApp) -> bool) {
    let limit = Instant::now() + Duration::from_secs(20);
    app.advance(500);
    while !done(app) {
        assert!(Instant::now() < limit, "the checker never answered");
        std::thread::sleep(Duration::from_millis(5));
        app.advance(20);
    }
}

/// The secondary button at a point of the window.
fn right_click_at(app: &mut TestApp, x: f32, y: f32) {
    for kind in [
        PointerEventKind::Move,
        PointerEventKind::Down(PointerButton::Secondary),
        PointerEventKind::Up(PointerButton::Secondary),
    ] {
        app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            Point::new(x, y),
            Modifiers::default(),
        )));
    }
    app.render();
}

fn check(m: &mut Mounted<Signal<String>>) {
    let checker_ran = |_: &TestApp| true;
    wait_for(&mut m.app, checker_ran);
    std::thread::sleep(Duration::from_millis(50));
    m.app.advance(20);
}

#[test]
fn misspellings_are_underlined_after_a_pause_and_only_changes_are_asked() {
    let checker = Typos::default();
    let mut m = composer(checker.clone());
    focus(&mut m.app);
    m.app.type_text("teh cat");
    assert!(underlined(&m).is_empty(), "not while typing");
    assert!(checker.asked().is_empty(), "nothing before the pause");
    check(&mut m);
    assert!(!underlined(&m).is_empty());
    assert_eq!(checker.asked(), ["teh cat"]);
    let first = underlined(&m);

    m.app.key("Shift+Enter");
    m.app.type_text("a wrold");
    assert!(
        first.iter().all(|x| underlined(&m).contains(x)),
        "the underline stays while another line is typed"
    );
    check(&mut m);
    assert_eq!(checker.asked(), ["a wrold"], "only the new paragraph");
    // The word at the caret is left alone until the caret moves on.
    let before = underlined(&m).len();
    m.app.type_text(" ok");
    check(&mut m);
    assert!(
        underlined(&m).len() > before,
        "{} {before}",
        underlined(&m).len()
    );

    // Fixing the word takes its underline away at once.
    m.state.set("the cat".into());
    check(&mut m);
    assert!(underlined(&m).is_empty());
}

#[test]
fn a_right_click_corrects_and_one_undo_brings_it_back() {
    let checker = Typos::default();
    let mut m = composer(checker.clone());
    m.state.set("teh end".into());
    check(&mut m);
    let columns = underlined(&m);
    let x = (columns.iter().min().copied().expect("underlined") + 4) as f32;
    let y = field(&m.app).y + 14.0;
    right_click_at(&mut m.app, x, y);
    wait_for(&mut m.app, |app| {
        app.find(role_name(Role::MenuItem, "the")).is_some()
    });
    assert!(m.app.find(role_name(Role::MenuItem, "tea")).is_some());
    m.app.click(role_name(Role::MenuItem, "the"));
    settle(&mut m.app);
    assert_eq!(m.state.get_untracked(), "the end");
    m.app.key("Ctrl+Z");
    assert_eq!(m.state.get_untracked(), "teh end");
}

#[test]
fn the_menu_key_works_at_the_caret_and_a_word_can_be_ignored() {
    let checker = Typos::default();
    let mut m = composer(checker.clone());
    focus(&mut m.app);
    m.app.type_text("teh wrold ");
    check(&mut m);
    m.app.key("Home");
    m.app.key("Shift+F10");
    wait_for(&mut m.app, |app| {
        app.find(role_name(Role::MenuItem, "Ignore word")).is_some()
    });
    // The keyboard starts on the first correction.
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(m.state.get_untracked(), "the wrold ");

    m.app.key("End");
    m.app.key("Left");
    m.app.key("Left");
    m.app.key("Shift+F10");
    wait_for(&mut m.app, |app| {
        app.find(role_name(Role::MenuItem, "No suggestions"))
            .is_some()
    });
    m.app.click(role_name(Role::MenuItem, "Ignore word"));
    settle(&mut m.app);
    assert!(underlined(&m).is_empty());
}

#[test]
fn a_right_click_elsewhere_opens_nothing() {
    let mut m = composer(Typos::default());
    m.state.set("fine and teh".into());
    check(&mut m);
    let y = field(&m.app).y + 14.0;
    let beside = field(&m.app).x + 20.0;
    right_click_at(&mut m.app, beside, y);
    std::thread::sleep(Duration::from_millis(50));
    settle(&mut m.app);
    assert!(m.app.find(role(Role::Menu)).is_none());
}

#[test]
fn composing_text_is_not_marked() {
    let mut m = composer(Typos::default());
    focus(&mut m.app);
    m.app.ime_preedit("teh", Some(3..3));
    check(&mut m);
    assert!(underlined(&m).is_empty());
    m.app.ime_commit("teh ");
    check(&mut m);
    assert!(!underlined(&m).is_empty());
}

#[test]
fn spelling_marks_are_exposed_as_invalid_ranges() {
    let mut m = composer(Typos::default());
    m.state.set("hi teh wrold".into());
    check(&mut m);
    let tree = m.app.ui().access_tree();
    let input = tree
        .iter()
        .find(|n| n.role == mara_ui::AccessRole::Widget(Role::TextInput))
        .expect("field");
    assert_eq!(input.value.as_deref(), Some("hi teh wrold"));
    assert_eq!(input.invalid_ranges, vec![(3, 6), (7, 12)]);
}
