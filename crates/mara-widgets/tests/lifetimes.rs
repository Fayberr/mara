//! A long-running check that reopening widgets leaves only their owner's state.

use mara_reactive::{Runtime, Scope};
use mara_scene::host::{Wakeup, WindowContent};
use mara_ui::{Element, Interactive, Size, Styled, Ui, UiConfig, column, row, show};
use mara_widgets::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

struct LiveBytes;

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
}

fn account(bytes: isize) {
    let _ = LIVE.try_with(|live| live.set(live.get() + bytes));
}

// SAFETY: all pointers and layouts are passed through to the system allocator.
unsafe impl GlobalAlloc for LiveBytes {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the allocator caller supplied a valid layout.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            account(layout.size() as isize);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        account(-(layout.size() as isize));
        // SAFETY: the pointer and layout match the allocation by System.
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: LiveBytes = LiveBytes;

fn widgets(cx: Scope) -> Element {
    let text = cx.signal(String::from("Mara"));
    let rich = cx.signal(Document::default());
    let checked = cx.signal(false);
    let selected = cx.signal(0);
    let level = cx.signal(0.5);
    let open = cx.signal(true);
    let toasts = Toasts::new(cx);
    toasts.show(toast("Saved").persistent());
    column()
        .exit(|s| s.opacity(0.0))
        .child(
            card()
                .child(button("Save"))
                .child(icon_button(icons::PLUS, "Add").tooltip(tooltip("Add")))
                .child(checkbox(checked))
                .child(switch(checked))
                .child(radio_group(selected, ["A", "B"]))
                .child(text_input(text))
                .child(text_area(text))
                .child(rich_text_area(rich))
                .child(slider(level))
                .child(progress(level))
                .child(spinner()),
        )
        .child(
            row()
                .child(avatar("Mara"))
                .child(badge("New"))
                .child(kbd("Ctrl A"))
                .child(label("Status"))
                .child(link("Open"))
                .child(list_item("First"))
                .child(sidebar_item(icons::PLUS, "Add"))
                .child(empty_state(icons::PLUS, "Empty")),
        )
        .child(divider())
        .child(tabs(selected).tab("Main", |_| label("Content")))
        .child(segmented(selected, ["A", "B"]))
        .child(menu(button("Menu")).open(open).item(menu_item("First")))
        .child(context_menu(label("Actions")).item(menu_item("First")))
        .child(select(selected, ["A", "B"]).open(open))
        .child(combobox(text, ["A", "B"]))
        .child(popover(open, |_| label("Details")))
        .child(dialog(open, "Details").body(|cx| text_input(cx.signal(String::new()))))
        .child(confirm(open, "Confirm"))
        .child(toaster(toasts))
}

#[test]
#[ignore = "10,000 open and close cycles"]
fn widget_lifetimes_stabilize_after_ten_thousand_cycles() {
    let now = Rc::new(Cell::new(Instant::now()));
    let clock = now.clone();
    let toggle = Cell::new(None);
    let config = UiConfig {
        size: Size::new(720.0, 900.0),
        clock: Some(Rc::new(move || clock.get())),
        system_fonts: false,
        fonts: vec![include_bytes!("../../../assets/test-fonts/InterVariable.ttf").to_vec()],
        ..UiConfig::default()
    };
    let mut ui = Ui::new(
        |cx| {
            let open = cx.signal(false);
            toggle.set(Some(open));
            themed(cx.signal(Theme::light()), move |_| show(open, widgets))
        },
        config,
    );
    let open = toggle.get().expect("mounted");
    ui.frame(now.get());
    let idle = (Runtime::stats(), ui.stats().nodes);
    let mut warm = 0;
    for cycle in 1..=10_000 {
        open.set(true);
        ui.frame(now.get());
        assert!(ui.stats().nodes > idle.1);
        open.set(false);
        ui.frame(now.get());
        now.set(now.get() + Duration::from_secs(2));
        ui.frame(now.get());
        assert_eq!((Runtime::stats(), ui.stats().nodes), idle, "cycle {cycle}");
        assert_eq!(ui.next_wakeup(), Wakeup::Idle, "cycle {cycle}");
        if cycle == 1000 {
            warm = LIVE.get();
        }
    }
    let end = LIVE.get();
    println!("live allocation bytes at 1,000 cycles: {warm}, at 10,000: {end}");
    assert!(
        end <= warm + 64 * 1024,
        "live allocations grew by {} bytes",
        end - warm
    );
}
