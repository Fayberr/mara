//! Input that was aimed at a node earlier, or at whatever has focus, and must
//! not arrive once that node is hidden, disabled, leaving, behind a dialog or
//! gone.

mod common;

use common::Harness;
use mara_scene::host::{HostRequest, Wakeup, WindowContent};
use mara_types::{
    ImeEvent, Key, Modifiers, Point, PointerButton, PointerEvent, PointerEventKind, PointerId,
    PointerType, SharedStr, WindowEvent,
};
use mara_ui::FocusExt;
use mara_ui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

type Log = Rc<RefCell<Vec<String>>>;

fn note(log: &Log, what: impl Into<String>) {
    log.borrow_mut().push(what.into());
}

fn entries(log: &Log) -> Vec<String> {
    log.borrow().clone()
}

/// A 40 by 40 focusable row that writes down what reaches it.
fn probe(name: &'static str, log: &Log) -> Element {
    let (a, b, c, d) = (log.clone(), log.clone(), log.clone(), log.clone());
    let (e, f, g) = (log.clone(), log.clone(), log.clone());
    row()
        .size(40.0)
        .focusable(true)
        .test_id(name)
        .on_click(move || note(&a, format!("{name} click")))
        .on_key_down(move |_| note(&b, format!("{name} key")))
        .on_blur(move || note(&c, format!("{name} blur")))
        .on_paste(move |e| note(&d, format!("{name} paste {}", e.pasted().unwrap_or(""))))
        .on_ime(move |_| note(&e, format!("{name} ime")))
        .on_pointer_up(move |_| note(&f, format!("{name} up")))
        .on_pointer_cancel(move |_| note(&g, format!("{name} cancel")))
}

fn focused(ui: &Harness) -> Option<SharedStr> {
    ui.ui.focused().and_then(|id| ui.ui.test_id(id))
}

fn send_paste(ui: &mut Harness, text: &str) {
    ui.send(WindowEvent::ClipboardText(Some(SharedStr::from(
        text.to_owned(),
    ))));
}

fn pointer(ui: &mut Harness, id: PointerId, kind: PointerEventKind, x: f32, y: f32) {
    ui.send(WindowEvent::Pointer(PointerEvent::new(
        id,
        kind,
        PointerType::Mouse,
        Point::new(x, y),
        Modifiers::NONE,
    )));
}

#[test]
fn a_focused_element_loses_focus_when_disabled_or_hidden_by_an_ancestor() {
    for hide in [false, true] {
        let log = Log::default();
        let seen = log.clone();
        let handle = Cell::new(None);
        let mut ui = Harness::new(|cx| {
            let off = cx.signal(false);
            handle.set(Some(off));
            let outer = column().child(probe("a", &seen));
            if hide {
                outer.visible_rx(move || !off.get())
            } else {
                outer.disabled_rx(off)
            }
        });
        ui.click("a");
        assert_eq!(focused(&ui).as_deref(), Some("a"));
        log.borrow_mut().clear();

        handle.get().expect("signal").set(true);
        ui.frame();
        assert_eq!(focused(&ui), None, "hide: {hide}");
        assert_eq!(entries(&log), ["a blur"], "hide: {hide}");
        ui.key(Key::Enter, Modifiers::NONE);
        assert_eq!(entries(&log), ["a blur"], "hide: {hide}");
    }
}

#[test]
fn focus_is_not_given_to_what_cannot_take_it() {
    let log = Log::default();
    let seen = log.clone();
    let mut ui = Harness::new(move |cx| {
        let hidden = cx.focus_handle();
        let disabled = cx.focus_handle();
        column()
            .child(
                probe("hidden", &seen)
                    .visible(false)
                    .autofocus()
                    .focus_handle(hidden),
            )
            .child(
                probe("disabled", &seen)
                    .disabled(true)
                    .focus_handle(disabled),
            )
            .child(
                row()
                    .size(40.0)
                    .test_id("ask hidden")
                    .on_click_event(move |e| e.focus(hidden)),
            )
            .child(
                row()
                    .size(40.0)
                    .test_id("ask disabled")
                    .on_click_event(move |e| e.focus(disabled)),
            )
    });
    assert_eq!(focused(&ui), None, "autofocus on a hidden element");
    // The click focuses the row clicked; the request then changes nothing.
    ui.click("ask hidden");
    assert_eq!(focused(&ui).as_deref(), Some("ask hidden"));
    ui.click("ask disabled");
    assert_eq!(focused(&ui).as_deref(), Some("ask disabled"));
}

#[test]
fn an_element_shown_by_the_same_event_can_be_focused() {
    let log = Log::default();
    let seen = log.clone();
    let mut ui = Harness::new(move |cx| {
        let visible = cx.signal(false);
        let handle = cx.focus_handle();
        column()
            .child(row().size(40.0).test_id("open").on_click_event(move |e| {
                visible.set(true);
                e.focus(handle);
            }))
            .child(
                probe("panel", &seen)
                    .visible_rx(visible)
                    .focus_handle(handle),
            )
    });
    ui.click("open");
    assert_eq!(focused(&ui).as_deref(), Some("panel"));
}

#[test]
fn a_captured_pointer_is_cancelled_when_its_element_goes_out_of_use() {
    let log = Log::default();
    let seen = log.clone();
    let handle = Cell::new(None);
    let mut ui = Harness::new(|cx| {
        let off = cx.signal(false);
        handle.set(Some(off));
        probe("knob", &seen)
            .disabled_rx(off)
            .on_pointer_down(|e| e.capture_pointer())
    });
    ui.move_to(10.0, 10.0);
    ui.down(10.0, 10.0);
    log.borrow_mut().clear();
    handle.get().expect("signal").set(true);
    ui.frame();
    assert!(
        entries(&log).contains(&"knob cancel".to_string()),
        "{:?}",
        entries(&log)
    );

    log.borrow_mut().clear();
    handle.get().expect("signal").set(false);
    ui.frame();
    ui.up(10.0, 10.0);
    assert!(
        !entries(&log).contains(&"knob click".to_string()),
        "{:?}",
        entries(&log)
    );
}

#[test]
fn losing_window_focus_or_a_cancelled_gesture_ends_a_capture() {
    for by_focus in [false, true] {
        let log = Log::default();
        let seen = log.clone();
        let mut ui =
            Harness::new(move |_| probe("knob", &seen).on_pointer_down(|e| e.capture_pointer()));
        ui.down(10.0, 10.0);
        if by_focus {
            ui.send(WindowEvent::Focused(false));
        } else {
            ui.pointer(PointerEventKind::Cancel, 10.0, 10.0);
        }
        assert_eq!(
            entries(&log).iter().filter(|e| *e == "knob cancel").count(),
            1,
            "by focus: {by_focus}"
        );
        ui.up(10.0, 10.0);
        assert!(!entries(&log).contains(&"knob click".to_string()));
    }
}

#[test]
fn another_button_does_not_end_a_drag_or_its_click() {
    let log = Log::default();
    let seen = log.clone();
    let mut ui = Harness::new(move |_| {
        let moves = seen.clone();
        probe("knob", &seen)
            .on_pointer_down(|e| e.capture_pointer())
            .on_pointer_move(move |_| note(&moves, "move"))
    });
    ui.down(10.0, 10.0);
    ui.pointer(PointerEventKind::Down(PointerButton::Secondary), 10.0, 10.0);
    ui.pointer(PointerEventKind::Up(PointerButton::Secondary), 10.0, 10.0);
    log.borrow_mut().clear();
    // Still held: moves far outside keep arriving.
    ui.move_to(300.0, 300.0);
    assert_eq!(entries(&log), ["move"]);
    ui.up(10.0, 10.0);
    assert!(
        entries(&log).contains(&"knob click".to_string()),
        "{:?}",
        entries(&log)
    );
}

#[test]
fn another_pointer_does_not_release_the_press() {
    let log = Log::default();
    let seen = log.clone();
    let mut ui = Harness::new(move |_| probe("button", &seen));
    let (first, second) = (PointerId(1), PointerId(2));
    let primary = PointerButton::Primary;
    pointer(&mut ui, first, PointerEventKind::Down(primary), 10.0, 10.0);
    pointer(&mut ui, second, PointerEventKind::Up(primary), 10.0, 10.0);
    pointer(&mut ui, second, PointerEventKind::Cancel, 10.0, 10.0);
    assert!(!entries(&log).contains(&"button click".to_string()));
    pointer(&mut ui, first, PointerEventKind::Up(primary), 10.0, 10.0);
    assert!(
        entries(&log).contains(&"button click".to_string()),
        "{:?}",
        entries(&log)
    );
}

#[test]
fn each_clipboard_request_gets_its_own_answer() {
    let log = Log::default();
    let seen = log.clone();
    let mut ui = Harness::new(move |_| {
        column()
            .child(probe("a", &seen).on_key_down(|e| e.request_paste()))
            .child(probe("b", &seen).on_key_down(|e| e.request_paste()))
    });
    let paste_key = |ui: &mut Harness| {
        ui.key(Key::Character(SharedStr::from("v")), Modifiers::CONTROL);
    };
    ui.click("a");
    paste_key(&mut ui);
    ui.click("b");
    paste_key(&mut ui);
    let requests = ui.ui.take_requests();
    let reads = requests
        .iter()
        .filter(|r| **r == HostRequest::ReadClipboard);
    assert_eq!(reads.count(), 2);
    log.borrow_mut().clear();
    send_paste(&mut ui, "one");
    send_paste(&mut ui, "two");
    // With nothing outstanding, a paste from the system goes to the focus.
    send_paste(&mut ui, "three");
    assert_eq!(
        entries(&log),
        ["a paste one", "b paste two", "b paste three"]
    );
}

#[test]
fn a_clipboard_answer_is_dropped_for_a_disabled_requester_even_if_empty() {
    let log = Log::default();
    let seen = log.clone();
    let handle = Cell::new(None);
    let mut ui = Harness::new(|cx| {
        let off = cx.signal(false);
        handle.set(Some(off));
        column()
            .child(
                probe("a", &seen)
                    .disabled_rx(off)
                    .on_key_down(|e| e.request_paste()),
            )
            .child(probe("b", &seen))
    });
    ui.click("a");
    ui.key(Key::Character(SharedStr::from("v")), Modifiers::CONTROL);
    handle.get().expect("signal").set(true);
    ui.frame();
    ui.click("b");
    log.borrow_mut().clear();
    send_paste(&mut ui, "late");
    assert!(entries(&log).is_empty(), "{:?}", entries(&log));
}

#[test]
fn a_composition_is_not_committed_into_the_next_field() {
    let log = Log::default();
    let seen = log.clone();
    let mut ui = Harness::new(move |_| row().child(probe("a", &seen)).child(probe("b", &seen)));
    let ime = |ui: &mut Harness, event| ui.send(WindowEvent::Ime(event));
    let preedit = |text: &str| ImeEvent::Preedit(SharedStr::from(text.to_owned()), None);
    let commit = |text: &str| ImeEvent::Commit(SharedStr::from(text.to_owned()));

    ui.click("a");
    ime(&mut ui, preedit("ka"));
    ui.click("b");
    log.borrow_mut().clear();
    ime(&mut ui, preedit(""));
    ime(&mut ui, commit("か"));
    assert!(!entries(&log).contains(&"a ime".to_string()));
    assert_eq!(
        entries(&log).iter().filter(|e| *e == "b ime").count(),
        1,
        "only the emptied preedit, not the commit"
    );

    log.borrow_mut().clear();
    ime(&mut ui, preedit("na"));
    ime(&mut ui, preedit(""));
    ime(&mut ui, commit("な"));
    assert_eq!(entries(&log), ["b ime", "b ime", "b ime"]);
}

#[test]
fn a_modal_overlay_keeps_the_keyboard_from_what_is_behind_it() {
    let log = Log::default();
    let seen = log.clone();
    let handle = Cell::new(None);
    let mut ui = Harness::new(|cx| {
        let open = cx.signal(false);
        handle.set(Some(open));
        let log = seen.clone();
        column()
            .child(probe("behind", &seen))
            // Nothing in it can be focused and it does not trap the keyboard.
            .child(overlay(
                open,
                Overlay::popover().anchor(cx.node_ref()).modal(true),
                move |_| {
                    let keys = log.clone();
                    row()
                        .size(20.0)
                        .on_key_down(move |_| note(&keys, "overlay key"))
                },
            ))
    });
    ui.click("behind");
    assert_eq!(focused(&ui).as_deref(), Some("behind"));
    handle.get().expect("signal").set(true);
    ui.frame();
    assert_eq!(focused(&ui), None);
    log.borrow_mut().clear();
    ui.key(Key::Enter, Modifiers::NONE);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(
        entries(&log).iter().all(|e| e == "overlay key"),
        "{:?}",
        entries(&log)
    );

    ui.ui.handle(WindowEvent::Key(mara_types::KeyEvent::new(
        Key::Escape,
        mara_types::KeyCode::Escape,
        mara_types::KeyState::Pressed,
        Modifiers::NONE,
    )));
    ui.frame();
    assert_eq!(focused(&ui).as_deref(), Some("behind"), "focus comes back");
}

#[test]
fn keys_do_not_scroll_a_hidden_container() {
    let mut ui = Harness::sized(
        |_| {
            column()
                .child(
                    column()
                        .test_id("hidden")
                        .height(100.0)
                        .overflow(Overflow::Scroll)
                        .visible(false)
                        .child(row().height(400.0).shrink(0.0)),
                )
                .child(
                    column()
                        .test_id("shown")
                        .height(100.0)
                        .overflow(Overflow::Scroll)
                        .child(row().height(400.0).shrink(0.0)),
                )
        },
        200.0,
        200.0,
    );
    ui.key(Key::PageDown, Modifiers::NONE);
    ui.advance(1000);
    ui.frame();
    let offset = |ui: &Harness, id: &str| {
        let node = ui.ui.find(id).expect("mounted");
        ui.ui.scroll_offset(node).expect("a scroll container").y
    };
    assert_eq!(offset(&ui, "hidden"), 0.0);
    assert!(offset(&ui, "shown") > 0.0);
}

#[test]
fn a_tooltip_does_not_open_for_a_hidden_element() {
    for keyboard in [true, false] {
        let handle = Cell::new(None);
        let mut ui = Harness::new(|cx| {
            let visible = cx.signal(true);
            handle.set(Some(visible));
            row()
                .size(40.0)
                .focusable(true)
                .visible_rx(visible)
                .tooltip(|_| row().size(10.0).test_id("tip"))
        });
        if keyboard {
            ui.key(Key::Tab, Modifiers::NONE);
        } else {
            ui.move_to(10.0, 10.0);
        }
        handle.get().expect("signal").set(false);
        ui.frame();
        ui.advance(2000);
        ui.frame();
        assert_eq!(ui.ui.find("tip"), None, "keyboard: {keyboard}");
    }
}

#[test]
fn delays_too_long_to_add_up_never_end_and_never_panic() {
    let mut ui = Harness::new(|_| {
        let spin = Keyframes::new(ms(100), [(0.0, 0.0), (1.0, 1.0)])
            .delay(Duration::MAX)
            .play();
        row()
            .size(40.0)
            .opacity_rx(spin)
            .tooltip_after(Duration::MAX, |_| row().size(10.0).test_id("tip"))
    });
    ui.move_to(10.0, 10.0);
    ui.advance(5000);
    ui.frame();
    assert_eq!(ui.ui.find("tip"), None);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn rows_leaving_and_coming_back_keep_their_order() {
    let handle = Cell::new(None);
    let mut ui = Harness::new(|cx| {
        let items = cx.signal(vec![1, 2, 3, 4, 5]);
        handle.set(Some(items));
        column().test_id("list").child(each(
            items,
            |i| *i,
            |_, item| {
                row()
                    .height(10.0)
                    .test_id(format!("row {}", item.get()))
                    .transition(Transition::new([Prop::Opacity], ms(100), Ease::LINEAR))
                    .exit(|s| s.opacity(0.0))
            },
        ))
    });
    let order = |ui: &Harness| {
        let mut rows: Vec<(f32, u32)> = (1..=7)
            .filter(|i| ui.ui.find(&format!("row {i}")).is_some())
            .map(|i| (ui.bounds(&format!("row {i}")).y, i))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|r| r.1).collect::<Vec<_>>()
    };
    let items = handle.get().expect("signal");
    // Leaving rows stay behind the row that preceded them.
    items.set(vec![2, 4, 6]);
    ui.frame();
    assert_eq!(order(&ui), [1, 2, 3, 4, 5, 6]);
    // One comes back while leaving; two kept ones go. Those ahead of the first
    // row still listed stay ahead of everything new.
    items.set(vec![3, 6, 7]);
    ui.frame();
    assert_eq!(order(&ui), [1, 2, 4, 5, 3, 6, 7]);
    for _ in 0..20 {
        ui.advance(20);
        ui.frame();
    }
    assert_eq!(order(&ui), [3, 6, 7]);
}
