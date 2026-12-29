//! Regression reproducers for the UI changes still open in the review.
//!
//! Run with `scripts/cargo test -p mara-ui --test audit -- --ignored`.
//! The layout test counts allocations when sibling fragments all refresh the
//! same parent. The input tests cover mismatched mouse buttons and a clipboard
//! response that arrives after the requesting node has gone away, as well as a
//! focused element becoming invisible. The animation test asks for the next
//! wakeup during an exceptionally long delay.

mod common;

use common::Harness;
use mara_scene::host::{HostRequest, WindowContent};
use mara_types::{
    Key, Modifiers, Point, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType,
    SharedStr, WindowEvent,
};
use mara_ui::prelude::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

struct AllocationCounter;

thread_local! {
    static ALLOCATED: Cell<Option<usize>> = const { Cell::new(None) };
}

fn record(bytes: usize) {
    let _ = ALLOCATED.try_with(|count| {
        if let Some(total) = count.get() {
            count.set(Some(total.saturating_add(bytes)));
        }
    });
}

// SAFETY: all allocations are forwarded to System with the original layouts and pointers.
unsafe impl GlobalAlloc for AllocationCounter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        // SAFETY: same arguments and preconditions as this allocator method.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: System originally allocated this pointer with this layout.
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static COUNTER: AllocationCounter = AllocationCounter;

#[test]
fn mismatched_mouse_buttons_do_not_activate_a_click_handler() {
    let clicks = Rc::new(Cell::new(0));
    let seen = clicks.clone();
    let mut ui =
        Harness::new(move |_| row().size(100.0).on_click(move || seen.set(seen.get() + 1)));
    for kind in [
        PointerEventKind::Down(PointerButton::Secondary),
        PointerEventKind::Up(PointerButton::Primary),
    ] {
        ui.ui.handle(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            Point::new(10.0, 10.0),
            Modifiers::NONE,
        )));
    }
    assert_eq!(clicks.get(), 0);
}

/// Every changed fragment has the same layout parent. Its flattened child list
/// should be rebuilt once. Counting byte traffic isolates growth from host timing.
#[test]
fn changing_sibling_fragments_has_linear_allocation_traffic() {
    fn traffic(count: usize) -> usize {
        let handle = Cell::new(None);
        let mut ui = Harness::new(|cx| {
            let visible = cx.signal(false);
            handle.set(Some(visible));
            column().children((0..count).map(|_| show(visible, |_| row().height(1.0))))
        });
        let visible = handle.get().expect("mounted signal");
        ALLOCATED.set(Some(0));
        visible.set(true);
        ui.frame();
        ALLOCATED.replace(None).expect("measurement enabled")
    }

    let small = traffic(512);
    let large = traffic(4096);
    assert!(
        large < small * 16,
        "8x fragments allocate {small} vs {large} bytes"
    );
}

#[test]
fn clipboard_reply_to_an_unmounted_requester_is_discarded() {
    let handle = Cell::new(None);
    let received = Rc::new(Cell::new(false));
    let other = received.clone();
    let mut ui = Harness::new(|cx| {
        let visible = cx.signal(true);
        handle.set(Some(visible));
        column()
            .child(show(visible, |_| {
                row()
                    .size(40.0)
                    .focusable(true)
                    .test_id("requester")
                    .on_key_down(|e| e.request_paste())
            }))
            .child(
                row()
                    .size(40.0)
                    .focusable(true)
                    .test_id("other")
                    .on_paste(move |_| other.set(true)),
            )
    });
    ui.click("requester");
    ui.key(Key::Character(SharedStr::from("v")), Modifiers::CONTROL);
    assert!(ui.ui.take_requests().contains(&HostRequest::ReadClipboard));

    handle.get().expect("mounted signal").set(false);
    ui.frame();
    ui.click("other");
    ui.ui
        .handle(WindowEvent::ClipboardText(Some(SharedStr::from(
            "clipboard",
        ))));
    assert!(!received.get());
}

#[test]
fn hiding_the_focused_button_prevents_keyboard_activation() {
    let handle = Cell::new(None);
    let clicks = Rc::new(Cell::new(0));
    let seen = clicks.clone();
    let mut ui = Harness::new(|cx| {
        let visible = cx.signal(true);
        handle.set(Some(visible));
        row()
            .size(40.0)
            .bg(Color::BLACK)
            .visible_rx(visible)
            .test_id("button")
            .on_click(move || seen.set(seen.get() + 1))
    });
    ui.click("button");
    assert_eq!(clicks.get(), 1);
    handle.get().expect("mounted signal").set(false);
    assert!(common::rects(ui.frame()).is_empty());

    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn very_long_animation_delay_keeps_the_initial_state() {
    let handle = Cell::new(None);
    let mut ui = Harness::new(|cx| {
        let on = cx.signal(false);
        handle.set(Some(on));
        row()
            .width_rx(move || if on.get() { 100.0 } else { 20.0 })
            .height(20.0)
            .transition(Transition::new([Prop::Width], ms(100), Ease::LINEAR).delay(Duration::MAX))
            .test_id("box")
    });
    handle.get().expect("mounted signal").set(true);
    ui.advance(1);
    ui.frame();
    let _ = ui.ui.next_wakeup();
    assert_eq!(ui.bounds("box").width, 20.0);
}
