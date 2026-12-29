//! Text fields through real events: keys, pointer, input method and clipboard.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_scene::host::WindowContent;
use mara_testing::{HostRequest, Point, Rect, Role, TestApp, Wakeup, role};
use mara_types::{
    Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, WindowEvent,
};
use mara_ui::{AccessRole, Interactive, Styled, column, text};
use mara_widgets::{button, text_area, text_input};

#[derive(Clone, Copy)]
struct State {
    value: Signal<String>,
    changes: Signal<u32>,
    submitted: Signal<Vec<String>>,
}

fn state(cx: Scope, initial: &str) -> State {
    State {
        value: cx.signal(initial.to_owned()),
        changes: cx.signal(0),
        submitted: cx.signal(Vec::new()),
    }
}

fn line(initial: &'static str) -> Mounted<State> {
    mount(move |cx| {
        let s = state(cx, initial);
        let view = column().width(240.0).child(
            text_input(s.value)
                .placeholder("Search")
                .on_change(move |_| s.changes.update(|n| *n += 1))
                .on_submit(move |v| s.submitted.update(|all| all.push(v.to_owned()))),
        );
        (s, view)
    })
}

fn area(initial: &'static str) -> Mounted<State> {
    mount(move |cx| {
        let s = state(cx, initial);
        let view = column().width(200.0).child(
            text_area(s.value)
                .rows(2, 4)
                .on_submit(move |v| s.submitted.update(|all| all.push(v.to_owned()))),
        );
        (s, view)
    })
}

fn bounds(app: &TestApp) -> Rect {
    let id = app.find(role(Role::TextInput)).expect("a field");
    app.ui().bounds(id).expect("laid out")
}

/// Clicks into the field, past the end of its text.
fn focus(app: &mut TestApp) {
    let b = bounds(app);
    app.click_at(b.right() - 6.0, b.bottom() - 10.0);
}

/// The x of the caret: the leftmost column inside the field with a run of the
/// caret's blue.
fn caret_x(app: &TestApp) -> Option<f32> {
    let b = bounds(app);
    (b.x as u32 + 2..b.right() as u32 - 1)
        .find(|&x| {
            let blue = (b.y as u32 + 2..b.bottom() as u32 - 2)
                .filter(|&y| {
                    let [r, _, blue] = app.pixels().rgb_at(x, y);
                    i32::from(blue) - i32::from(r) > 90
                })
                .count();
            blue >= 12
        })
        .map(|x| x as f32)
}

/// How many pixels inside the field are dark enough to be text.
fn ink(app: &TestApp) -> usize {
    let b = bounds(app);
    (b.x as u32 + 3..b.right() as u32 - 3)
        .flat_map(|x| (b.y as u32 + 3..b.bottom() as u32 - 3).map(move |y| (x, y)))
        .filter(|&(x, y)| app.pixels().rgb_at(x, y)[0] < 90)
        .count()
}

fn pointer(app: &mut TestApp, kind: PointerEventKind, at: Point, modifiers: Modifiers) {
    app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        kind,
        PointerType::Mouse,
        at,
        modifiers,
    )));
}

/// Where byte `index` of single line ASCII text starts on screen.
fn at_byte(app: &mut TestApp, index: usize) -> Point {
    // Walk there with the keyboard and look at where the caret is.
    app.key("Home");
    for _ in 0..index {
        app.key("Right");
    }
    let b = bounds(app);
    Point::new(caret_x(app).expect("a caret") + 0.6, b.center().y)
}

#[test]
fn typing_updates_the_signal_and_enter_submits() {
    let mut m = line("");
    let s = m.state;
    focus(&mut m.app);
    m.app.type_text("hi there");
    assert_eq!(s.value.get_untracked(), "hi there");
    assert_eq!(s.changes.get_untracked(), 8);
    m.app.key("Backspace");
    assert_eq!(s.value.get_untracked(), "hi ther");
    m.app.key("Enter");
    assert_eq!(s.submitted.get_untracked(), ["hi ther"]);
    assert_eq!(s.value.get_untracked(), "hi ther", "Enter adds nothing");
}

#[test]
fn a_value_set_by_the_app_shows_and_is_not_reported_back() {
    let mut m = line("first");
    let s = m.state;
    let id = m.app.find(role(Role::TextInput)).expect("field");
    assert_eq!(value(&m.app, id), "first");
    let before = ink(&m.app);
    s.value.set("a much longer value".into());
    m.app.render();
    assert_eq!(value(&m.app, id), "a much longer value");
    assert!(ink(&m.app) > before);
    assert_eq!(s.changes.get_untracked(), 0);
    focus(&mut m.app);
    m.app.type_text("!");
    assert_eq!(s.value.get_untracked(), "a much longer value!");
}

#[test]
fn caret_movement_and_word_deletion() {
    let mut m = line("alpha beta gamma");
    let s = m.state;
    focus(&mut m.app);
    m.app.key("Home");
    m.app.type_text("<");
    m.app.key("End");
    m.app.type_text(">");
    m.app.key("Ctrl+Left");
    m.app.key("Ctrl+Backspace");
    assert_eq!(s.value.get_untracked(), "<alpha gamma>");
    m.app.key("Left");
    m.app.key("Delete");
    assert_eq!(s.value.get_untracked(), "<alphagamma>");
}

#[test]
fn selection_copy_cut_paste_and_undo() {
    let mut m = line("hello world");
    let s = m.state;
    focus(&mut m.app);
    for _ in 0..5 {
        m.app.key("Shift+Left");
    }
    m.app.key("Ctrl+C");
    assert_eq!(m.app.clipboard(), Some("world"));
    m.app.key("Ctrl+X");
    assert_eq!(s.value.get_untracked(), "hello ");

    m.app.clear_requests();
    m.app.key("Ctrl+V");
    assert!(
        m.app.requests().contains(&HostRequest::ReadClipboard),
        "asks the host"
    );
    // The host answers.
    m.app.paste("there\nfriend");
    assert_eq!(s.value.get_untracked(), "hello there friend");

    m.app.key("Ctrl+Z");
    assert_eq!(s.value.get_untracked(), "hello ");
    m.app.key("Ctrl+Z");
    assert_eq!(s.value.get_untracked(), "hello world");
    m.app.key("Ctrl+Shift+Z");
    assert_eq!(s.value.get_untracked(), "hello ");
    m.app.key("Ctrl+A");
    m.app.type_text("new");
    assert_eq!(s.value.get_untracked(), "new");
}

#[test]
fn the_pointer_places_the_caret_and_selects() {
    let mut m = line("one two three");
    let s = m.state;
    focus(&mut m.app);
    let in_two = at_byte(&mut m.app, 5);
    let after_one = at_byte(&mut m.app, 3);

    m.app.click_at(in_two.x, in_two.y);
    m.app.type_text("_");
    assert_eq!(s.value.get_untracked(), "one t_wo three");
    m.app.key("Ctrl+Z");

    // A double press selects the word. The click elsewhere first keeps the
    // earlier click from counting.
    m.app.click_at(after_one.x, after_one.y);
    for _ in 0..2 {
        pointer(
            &mut m.app,
            PointerEventKind::Down(PointerButton::Primary),
            in_two,
            Modifiers::NONE,
        );
        pointer(
            &mut m.app,
            PointerEventKind::Up(PointerButton::Primary),
            in_two,
            Modifiers::NONE,
        );
    }
    m.app.render();
    m.app.key("Ctrl+C");
    assert_eq!(m.app.clipboard(), Some("two"));

    // A third press takes the whole line.
    pointer(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        in_two,
        Modifiers::NONE,
    );
    pointer(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        in_two,
        Modifiers::NONE,
    );
    m.app.key("Ctrl+C");
    assert_eq!(m.app.clipboard(), Some("one two three"));

    // Dragging selects what was passed over.
    m.app.drag(after_one, in_two);
    m.app.key("Ctrl+C");
    assert_eq!(m.app.clipboard(), Some(" t"));

    // Shift and a press extend from the caret.
    m.app.click_at(after_one.x, after_one.y);
    let b = bounds(&m.app);
    let end = Point::new(b.right() - 6.0, after_one.y);
    pointer(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        end,
        Modifiers::SHIFT,
    );
    pointer(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        end,
        Modifiers::SHIFT,
    );
    m.app.render();
    m.app.key("Ctrl+C");
    assert_eq!(m.app.clipboard(), Some(" two three"));
}

#[test]
fn composition_shows_underlined_and_commits() {
    let mut m = line("ab");
    let s = m.state;
    m.app.clear_requests();
    focus(&mut m.app);
    let area = |app: &TestApp| {
        app.requests()
            .iter()
            .rev()
            .find_map(|r| match r {
                HostRequest::SetImeArea(area) => Some(*area),
                _ => None,
            })
            .expect("an input method area")
    };
    let start = area(&m.app).expect("on while focused");
    let b = bounds(&m.app);
    assert!(b.contains(start.center()), "{start:?} in {b:?}");

    m.app.ime_preedit("nihon", Some(5..5));
    assert_eq!(s.value.get_untracked(), "ab", "not committed");
    let moved = area(&m.app).expect("still on");
    assert!(moved.x > start.x + 20.0, "follows the caret: {moved:?}");
    // The underline: dark pixels in one row below the baseline.
    let underlined = (b.y as u32 + 20..b.bottom() as u32 - 2).any(|y| {
        (start.x as u32 + 2..moved.x as u32 - 2).all(|x| m.app.pixels().rgb_at(x, y)[0] < 160)
    });
    assert!(underlined);

    // Enter belongs to the input method now.
    m.app.key("Enter");
    assert!(s.submitted.get_untracked().is_empty());

    m.app.ime_preedit("", None);
    m.app.ime_commit("\u{65E5}\u{672C}");
    assert_eq!(s.value.get_untracked(), "ab\u{65E5}\u{672C}");
    m.app.key("Ctrl+Z");
    assert_eq!(s.value.get_untracked(), "ab");

    m.app.click_at(330.0, 250.0);
    assert_eq!(area(&m.app), None, "off without focus");
}

#[test]
fn leaving_the_field_keeps_the_composition() {
    let mut m = line("x");
    let s = m.state;
    focus(&mut m.app);
    m.app.ime_preedit("yz", None);
    m.app.click_at(330.0, 250.0);
    assert_eq!(s.value.get_untracked(), "xyz");
}

#[test]
fn cancelled_composition_does_not_publish_a_deletion() {
    let mut m = line("abc");
    focus(&mut m.app);
    m.app.key("Ctrl+A");
    m.app.ime_preedit("xy", None);
    m.app.ime_preedit("", None);
    assert_eq!(m.state.value.get_untracked(), "abc");
    assert_eq!(m.state.changes.get_untracked(), 0);
    m.app.ime_preedit("xy", None);
    m.app.ime_commit("XY");
    assert_eq!(m.state.value.get_untracked(), "XY");
    assert_eq!(m.state.changes.get_untracked(), 1);
}

#[test]
fn a_password_stays_out_of_the_accessibility_tree() {
    const SECRET: &str = "hunter2 sesame";
    let m = mount(|cx| {
        let s = state(cx, SECRET);
        let view = column()
            .width(240.0)
            .child(text_input(s.value).password().placeholder("Password"));
        (s, view)
    });
    let tree = m.app.ui().access_tree();
    let field = tree
        .iter()
        .find(|n| n.role == AccessRole::Widget(Role::TextInput))
        .expect("a field");
    assert!(field.state.protected);
    assert_eq!(field.value, None);
    assert!(!format!("{tree:?}").contains(SECRET));
    assert!(!m.app.tree().contains(SECRET), "{}", m.app.tree());
}

#[test]
fn a_password_shows_bullets_and_never_leaks() {
    const SECRET: &str = "hunter2 sesame";
    let mut m = mount(|cx| {
        let s = state(cx, "");
        let view = column()
            .width(240.0)
            .child(text_input(s.value).password().placeholder("Password"));
        (s, view)
    });
    let s = m.state;
    m.app.clear_requests();
    focus(&mut m.app);
    m.app.type_text(SECRET);
    assert_eq!(s.value.get_untracked(), SECRET);

    m.app.key("Ctrl+A");
    m.app.key("Ctrl+C");
    m.app.key("Ctrl+X");
    assert_eq!(m.app.clipboard(), None);
    assert_eq!(s.value.get_untracked(), SECRET, "not cut either");
    let id = m.app.find(role(Role::TextInput)).expect("field");
    assert_eq!(value(&m.app, id), "");
    assert!(!m.app.tree().contains("hunter"), "{}", m.app.tree());
    assert!(
        !format!("{:?}", m.app.ui()).contains("hunter"),
        "debug output"
    );
    let ime = m
        .app
        .requests()
        .iter()
        .any(|r| matches!(r, HostRequest::SetImeArea(Some(_))));
    assert!(!ime, "no input method for passwords");
    m.app.ime_preedit("abc", None);
    assert_eq!(s.value.get_untracked(), SECRET);

    // Bullets: identical glyphs, so the ink repeats at a fixed pitch.
    m.app.key("Right");
    let dots = ink(&m.app);
    s.value.set("WWWWWWWWWWWWWW".into());
    m.app.render();
    assert_eq!(ink(&m.app), dots, "only the length shows");

    // Editing works by grapheme and by word as one.
    focus(&mut m.app);
    m.app.key("Home");
    m.app.key("Right");
    m.app.key("Delete");
    assert_eq!(s.value.get_untracked().len(), 13);
    m.app.key("Ctrl+Backspace");
    assert_eq!(s.value.get_untracked().len(), 12);
    m.app.key("Ctrl+Z");
    m.app.key("Ctrl+Z");
    assert_eq!(s.value.get_untracked(), "WWWWWWWWWWWWWW");
    m.app.double_click(role(Role::TextInput));
    m.app.type_text("z");
    assert_eq!(s.value.get_untracked(), "z", "a double click takes it all");

    s.value.set(String::new());
    m.app.render();
    m.app.key("Ctrl+Z");
    assert!(
        s.value.get_untracked().is_empty(),
        "the previous password was cleared"
    );
}

#[test]
fn max_length_limits_typing_and_pasting() {
    let mut m = mount(|cx| {
        let s = state(cx, "");
        let view = column()
            .width(240.0)
            .child(text_input(s.value).max_length(5));
        (s, view)
    });
    let s = m.state;
    focus(&mut m.app);
    m.app.type_text("abcdefg");
    assert_eq!(s.value.get_untracked(), "abcde");
    m.app.key("Shift+Left");
    m.app.key("Shift+Left");
    m.app.paste("XYZ");
    assert_eq!(s.value.get_untracked(), "abcXY");
    m.app.ime_commit("Q");
    assert_eq!(s.value.get_untracked(), "abcXY");
}

#[test]
fn a_long_line_scrolls_with_the_caret() {
    let mut m = line("");
    focus(&mut m.app);
    m.app
        .type_text("a line of text that is much longer than the field is wide, truly");
    let b = bounds(&m.app);
    let end = caret_x(&m.app).expect("caret visible at the end");
    assert!(end > b.right() - 16.0 && end < b.right(), "{end} {b:?}");
    m.app.key("Home");
    let start = caret_x(&m.app).expect("caret visible at the start");
    assert!(start < b.x + 16.0, "{start} {b:?}");
    m.app.key("End");
    assert!((caret_x(&m.app).expect("caret") - end).abs() <= 1.0);
    // Nothing is painted outside the field.
    let outside = pixel(&m.app, b.right() + 3.0, b.center().y);
    assert_eq!(outside, pixel(&m.app, b.right() + 40.0, b.center().y));
}

#[test]
fn the_caret_blinks_by_wakeup_and_rests_after_a_while() {
    let mut m = line("abc");
    m.app.assert_idle();
    focus(&mut m.app);
    settle(&mut m.app);
    // Restart the blink on the frame clock.
    m.app.key("End");
    m.app.advance(20);
    assert!(
        matches!(m.app.wakeup(), Wakeup::At(_)),
        "sleeps between blinks: {:?}",
        m.app.wakeup()
    );
    let seen: Vec<bool> = (0..4)
        .map(|_| {
            let on = caret_x(&m.app).is_some();
            m.app.advance(530);
            on
        })
        .collect();
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    m.app.advance(11_000);
    assert_eq!(m.app.wakeup(), Wakeup::Idle);
    assert!(caret_x(&m.app).is_some(), "rests visible");

    // Without the window's focus there is no caret and no timer.
    m.app.key("End");
    m.app.ui_mut().handle(WindowEvent::Focused(false));
    m.app.render();
    settle(&mut m.app);
    assert_eq!(m.app.wakeup(), Wakeup::Idle);
    assert!(caret_x(&m.app).is_none());
}

#[test]
fn placeholder_and_invalid_and_disabled() {
    let mut m = mount(|cx| {
        let s = state(cx, "");
        let bad = cx.signal(false);
        let view = column()
            .width(240.0)
            .gap(10.0)
            .child(text_input(s.value).placeholder("Email").invalid(bad))
            .child(text_input(s.value).disabled(true).test_id("off"));
        ((s, bad), view)
    });
    let (s, bad) = m.state;
    let first = m.app.find_all(role(Role::TextInput))[0];
    let b = m.app.ui().bounds(first).expect("laid out");
    let muted = |app: &TestApp| {
        (b.x as u32 + 8..b.x as u32 + 60).any(|x| {
            (b.y as u32 + 8..b.bottom() as u32 - 8).any(|y| {
                let [r, _, blue] = app.pixels().rgb_at(x, y);
                (90..190).contains(&r) && blue.abs_diff(r) < 30
            })
        })
    };
    assert!(muted(&m.app), "placeholder in a muted color");
    let edge = pixel(&m.app, b.x + 0.5, b.center().y);
    bad.set(true);
    m.app.render();
    settle(&mut m.app);
    let red = pixel(&m.app, b.x + 0.5, b.center().y);
    assert!(differs(edge, red) && red[0] > red[2] + 60, "{red:?}");

    m.app.click_at(b.center().x, b.center().y);
    m.app.type_text("q");
    assert!(!muted(&m.app), "gone once there is text");
    let off = m.app.find(mara_testing::test_id("off")).expect("second");
    let off = m.app.ui().bounds(off).expect("laid out");
    m.app.click_at(off.center().x, off.center().y);
    m.app.type_text("nope");
    assert_eq!(s.value.get_untracked(), "q");
}

#[test]
fn prefix_and_suffix_sit_beside_the_text() {
    let mut m = mount(|cx| {
        let s = state(cx, "");
        let view = column().width(240.0).child(
            text_input(s.value)
                .prefix(text("https://"))
                .suffix(button("Go").small().on_click(move || s.changes.set(99))),
        );
        (s, view)
    });
    let b = bounds(&m.app);
    let prefix = m.app.find("https://").expect("prefix");
    let prefix = m.app.ui().bounds(prefix).expect("laid out");
    assert!(prefix.x >= b.x && prefix.right() < b.center().x);
    m.app.click("Go");
    assert_eq!(m.state.changes.get_untracked(), 99);
}

#[test]
fn a_text_area_grows_to_its_limit_and_then_scrolls() {
    let mut m = area("");
    let s = m.state;
    let two = bounds(&m.app).height;
    focus(&mut m.app);
    m.app.type_text("one");
    m.app.key("Enter");
    m.app.type_text("two");
    assert_eq!(bounds(&m.app).height, two, "within the minimum");
    m.app.key("Enter");
    m.app.type_text("three");
    let three = bounds(&m.app).height;
    assert!(three > two + 10.0);
    m.app.key("Enter");
    m.app.type_text("four");
    let four = bounds(&m.app).height;
    for line in ["five", "six", "seven"] {
        m.app.key("Enter");
        m.app.type_text(line);
    }
    assert_eq!(bounds(&m.app).height, four, "no taller than four lines");
    assert_eq!(
        s.value.get_untracked(),
        "one\ntwo\nthree\nfour\nfive\nsix\nseven"
    );
    assert!(s.submitted.get_untracked().is_empty());
    m.app.key("Ctrl+Enter");
    assert_eq!(s.submitted.get_untracked().len(), 1);

    // The wheel scrolls back to the start.
    let bottom: Vec<_> = m.app.pixels().raw().to_vec();
    let b = bounds(&m.app);
    m.app
        .ui_mut()
        .handle(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            PointerEventKind::Wheel(mara_types::WheelDelta::Pixels(0.0, 500.0)),
            PointerType::Mouse,
            b.center(),
            Modifiers::NONE,
        )));
    m.app.render();
    assert_ne!(m.app.pixels().raw(), bottom);
    // And typing brings the caret back into view.
    m.app.type_text("!");
    assert!(s.value.get_untracked().ends_with("seven!"));
}

#[test]
fn up_and_down_move_between_lines_of_a_text_area() {
    let mut m = area("abcdef\nxy\nlonger line");
    let s = m.state;
    focus(&mut m.app);
    m.app.key("Ctrl+Home");
    for _ in 0..4 {
        m.app.key("Right");
    }
    m.app.key("Down");
    m.app.key("Down");
    m.app.type_text("|");
    let text = s.value.get_untracked();
    let column = text.lines().nth(2).expect("third line").find('|');
    assert!(matches!(column, Some(3..=6)), "{text:?}");
    m.app.key("Up");
    m.app.type_text("^");
    assert_eq!(s.value.get_untracked().lines().nth(1), Some("xy^"));
}

#[test]
fn a_field_disabled_while_focused_drops_its_caret_and_sleeps() {
    let mut m = mount(|cx| {
        let s = state(cx, "abc");
        let off = cx.signal(false);
        let view = column()
            .width(240.0)
            .gap(10.0)
            .child(text_input(s.value).disabled_rx(off))
            .child(button("Next"));
        ((s, off), view)
    });
    let (s, off) = m.state;
    let first = m.app.find_all(role(Role::TextInput))[0];
    let b = m.app.ui().bounds(first).expect("laid out");
    m.app.click_at(b.right() - 6.0, b.center().y);
    settle(&mut m.app);
    off.set(true);
    m.app.render();
    settle(&mut m.app);
    assert_eq!(m.app.wakeup(), Wakeup::Idle, "no blink timer");
    let caret = |app: &TestApp| {
        (b.x as u32 + 2..b.right() as u32 - 2).any(|x| {
            (b.y as u32 + 10..b.bottom() as u32 - 10).all(|y| {
                let [r, _, blue] = app.pixels().rgb_at(x, y);
                i32::from(blue) - i32::from(r) > 40
            })
        })
    };
    assert!(!caret(&m.app), "no caret in a disabled field");
    m.app.type_text("x");
    assert_eq!(s.value.get_untracked(), "abc");

    // Leaving it must be noticed, so that enabling it later shows no caret.
    m.app.key("Tab");
    off.set(false);
    m.app.render();
    settle(&mut m.app);
    assert_eq!(m.app.wakeup(), Wakeup::Idle);
    assert!(!caret(&m.app));
}

#[test]
fn an_app_value_with_newlines_does_not_turn_into_a_user_edit_on_focus() {
    let mut m = line("before");
    m.state.value.set("two\nlines".into());
    m.app.render();

    focus(&mut m.app);
    assert_eq!(m.state.changes.get_untracked(), 0);
    assert_eq!(m.state.value.get_untracked(), "two\nlines");

    m.app.key("End");
    m.app.type_text("!");
    assert_eq!(m.state.changes.get_untracked(), 1);
    assert_eq!(m.state.value.get_untracked(), "two lines!");
}

#[test]
fn submit_on_enter_sends_and_shift_enter_breaks_the_line() {
    let mut m = mount(|cx| {
        let s = state(cx, "");
        let view = column().width(240.0).child(
            text_area(s.value)
                .submit_on_enter(true)
                .on_submit(move |v| s.submitted.update(|all| all.push(v.to_owned()))),
        );
        (s, view)
    });
    let s = m.state;
    focus(&mut m.app);
    m.app.type_text("one");
    m.app.key("Shift+Enter");
    m.app.type_text("two");
    assert_eq!(s.value.get_untracked(), "one\ntwo");
    assert!(s.submitted.get_untracked().is_empty());
    m.app.key("Enter");
    assert_eq!(s.submitted.get_untracked(), ["one\ntwo"]);
    assert_eq!(s.value.get_untracked(), "one\ntwo", "Enter added nothing");

    // Enter belongs to the input method while it composes.
    m.app.ime_preedit("にほ", Some(0..6));
    m.app.key("Enter");
    assert_eq!(s.submitted.get_untracked().len(), 1);
    m.app.ime_commit("日本");
    assert_eq!(s.value.get_untracked(), "one\ntwo日本");
    m.app.key("Enter");
    assert_eq!(s.submitted.get_untracked()[1], "one\ntwo日本");
    m.app.key("Control+Enter");
    assert_eq!(s.submitted.get_untracked().len(), 3);
}
