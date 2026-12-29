//! UI zoom, requests from code outside events, pasted pictures and tab stops.

mod common;

use common::Harness;
use mara_reactive::{Scope, Signal, with_owner};
use mara_scene::host::{HostRequest, Wakeup, WindowContent};
use mara_types::{ClipboardImage, PointerEventKind, WindowEvent};
use mara_ui::prelude::*;
use mara_ui::{
    Key, Modifiers, copy_to_clipboard, focus, reduced_motion, set_reduced_motion, set_zoom,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const RED: Color = Color::hex(0xff0000);

#[test]
fn zoom_grows_what_is_drawn_and_keeps_clicks_on_it() {
    let clicks = Rc::new(Cell::new(0));
    let counted = clicks.clone();
    let mut ui = Harness::sized(
        move |_| {
            column()
                .align(Align::Start)
                .child(
                    row()
                        .size(100.0)
                        .test_id("box")
                        .bg(RED)
                        .on_click(move || counted.set(counted.get() + 1)),
                )
                .child(row().size(40.0).test_id("zoom").on_click(|| set_zoom(2.0)))
        },
        400.0,
        300.0,
    );
    assert_eq!(ui.ui.viewport().0, Size::new(400.0, 300.0));
    ui.click("zoom");
    ui.frame();
    assert_eq!(ui.ui.zoom(), 2.0);
    assert_eq!(ui.ui.viewport(), (Size::new(200.0, 150.0), 2.0));
    // The box covers twice as many pixels and a click on its far corner,
    // given in window coordinates, still lands.
    let pixels = ui.render();
    assert_eq!(pixels.at(190, 190), [255, 0, 0]);
    ui.pointer(
        PointerEventKind::Down(mara_types::PointerButton::Primary),
        190.0,
        190.0,
    );
    ui.pointer(
        PointerEventKind::Up(mara_types::PointerButton::Primary),
        190.0,
        190.0,
    );
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_drop_uses_the_pending_zoom_before_the_next_frame() {
    let owner = Cell::new(None);
    let dropped = Rc::new(Cell::new(None));
    let target = dropped.clone();
    let mut ui = Harness::sized(
        |cx| {
            owner.set(Some(cx));
            row().size(100.0).on_data_drop(move |e| {
                target.set(Some(e.local_position()));
            })
        },
        300.0,
        300.0,
    );

    with_owner(owner.get().expect("mounted"), || set_zoom(2.0));
    let result = ui.ui.handle(WindowEvent::DataDrop(DataDropEvent::Drop {
        position: Point::new(180.0, 180.0),
        data: DragData::Text("note".into()),
    }));

    assert!(result.handled);
    assert_eq!(dropped.get(), Some(Point::new(90.0, 90.0)));
}

#[test]
fn a_timer_can_copy_text_and_move_focus() {
    let mut ui = Harness::new(|cx: Scope| {
        let field = cx.focus_handle();
        cx.timeout(std::time::Duration::from_millis(50), move || {
            copy_to_clipboard("from a timer");
            focus(field);
        });
        column().child(
            row()
                .size(20.0)
                .test_id("target")
                .focusable(true)
                .focus_handle(field),
        )
    });
    ui.advance(100);
    ui.frame();
    let target = ui.ui.find("target").expect("mounted");
    assert_eq!(ui.ui.focused(), Some(target));
    let requests = ui.ui.take_requests();
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, HostRequest::WriteClipboard(t) if t.as_str() == "from a timer")),
        "{requests:?}"
    );
}

#[test]
fn a_pasted_picture_reaches_whoever_asked() {
    let got: Rc<Cell<u32>> = Rc::default();
    let seen = got.clone();
    let mut ui = Harness::new(move |_| {
        row()
            .size(50.0)
            .test_id("paste")
            .focusable(true)
            .on_click_event(|e| e.request_paste_image())
            .on_paste_image(move |e| {
                seen.set(e.pasted_image().map_or(0, |i| i.width));
            })
    });
    ui.click("paste");
    assert!(
        ui.ui
            .take_requests()
            .contains(&HostRequest::ReadClipboardImage)
    );
    ui.send(WindowEvent::ClipboardImage(Some(ClipboardImage {
        width: 3,
        height: 1,
        rgba: vec![0; 12].into(),
    })));
    assert_eq!(got.get(), 3);
}

#[test]
fn tab_skips_what_is_not_a_stop_but_it_can_still_be_focused() {
    let mut ui = Harness::new(|_| {
        column()
            .child(row().size(10.0).test_id("a").focusable(true))
            .child(
                row()
                    .size(10.0)
                    .test_id("b")
                    .focusable(true)
                    .tab_stop(false),
            )
            .child(row().size(10.0).test_id("c").focusable(true))
    });
    let id = |ui: &Harness, name: &str| ui.ui.find(name).expect("mounted");
    ui.key(Key::Tab, Modifiers::NONE);
    assert_eq!(ui.ui.focused(), Some(id(&ui, "a")));
    ui.key(Key::Tab, Modifiers::NONE);
    assert_eq!(ui.ui.focused(), Some(id(&ui, "c")));
    ui.click("b");
    assert_eq!(ui.ui.focused(), Some(id(&ui, "b")));
}

#[test]
fn a_run_can_have_a_background_that_follows_a_signal() {
    let shown: Rc<Cell<Option<Signal<Color>>>> = Rc::default();
    let out = shown.clone();
    let mut ui = Harness::new(move |cx: Scope| {
        let wash = cx.signal(RED);
        out.set(Some(wash));
        column().child(rich_text([span("tinted words").background_rx(wash)]))
    });
    let tint = |ui: &mut Harness| {
        common::rects(ui.frame())
            .into_iter()
            .map(|(_, color)| color)
            .collect::<Vec<_>>()
    };
    assert!(tint(&mut ui).contains(&RED));
    let wash = shown.get().expect("mounted");
    wash.set(Color::hex(0x00ff00));
    assert!(tint(&mut ui).contains(&Color::hex(0x00ff00)));
}

#[test]
fn focus_from_a_timer_reaches_an_element_the_timer_has_just_shown() {
    let mut ui = Harness::new(|cx: Scope| {
        let visible = cx.signal(false);
        let field = cx.focus_handle();
        cx.timeout(std::time::Duration::from_millis(50), move || {
            visible.set(true);
            focus(field);
        });
        column().child(
            row()
                .size(20.0)
                .test_id("target")
                .focusable(true)
                .visible_rx(visible)
                .focus_handle(field),
        )
    });
    ui.advance(100);
    ui.frame();
    ui.frame();
    let target = ui.ui.find("target").expect("mounted");
    assert_eq!(ui.ui.focused(), Some(target));
}

#[test]
fn window_port_commands_wake_an_idle_host() {
    let owner = Cell::new(None);
    let mut ui = Harness::new(|cx| {
        owner.set(Some(cx));
        row().size(100.0)
    });
    let owner = owner.get().expect("mounted");
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = wakes.clone();
    ui.ui.set_waker(Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);

    with_owner(owner, || set_zoom(2.0));
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::NextFrame);
    ui.frame();
    assert_eq!(ui.ui.zoom(), 2.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);

    with_owner(owner, || copy_to_clipboard("from the idle window"));
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::NextFrame);
    ui.frame();
    assert!(
        ui.ui
            .take_requests()
            .contains(&HostRequest::WriteClipboard("from the idle window".into()))
    );
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);

    with_owner(owner, || set_reduced_motion(Some(true)));
    assert_eq!(wakes.load(Ordering::SeqCst), 3);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::NextFrame);
    ui.frame();
    assert!(with_owner(owner, reduced_motion));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}
