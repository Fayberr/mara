//! The programs whose cost is measured, each one window.

use mara::prelude::*;
use mara::scene::Image;
use mara::widgets::{table, table_column};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub const NAMES: [&str; 7] = [
    "small", "form", "pictures", "table", "editor", "motion", "overlays",
];

/// What the measurement changes from outside.
#[derive(Clone, Copy)]
pub struct Handles {
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "only the budget test changes it")
    )]
    pub theme: Signal<Theme>,
    pub scroll: ScrollHandle,
    pub dialog: Signal<bool>,
}

pub fn view(cx: Scope, name: &str) -> (Handles, Element) {
    let theme = cx.signal(Theme::light());
    let handles = Handles {
        theme,
        scroll: cx.scroll_handle(),
        dialog: cx.signal(false),
    };
    let scene: fn(Scope, Handles) -> Element = match name {
        "small" => small,
        "form" => form,
        "pictures" => pictures,
        "table" => data_table,
        "editor" => editor,
        "motion" => motion,
        "overlays" => overlays,
        other => panic!("no scene named {other}"),
    };
    let element = themed(theme, move |cx| {
        let colors = use_theme();
        column()
            .full()
            .bg_rx(move || colors.with(|t| t.colors.canvas))
            .child(scene(cx, handles))
    });
    (handles, element)
}

fn small(cx: Scope, _: Handles) -> Element {
    let count = cx.signal(0);
    column()
        .padding(24.0)
        .gap(12.0)
        .child(text_rx(move || format!("Count: {}", count.get())).test_id("hover"))
        .child(button("Add one").on_click(move || count.update(|n| *n += 1)))
}

fn form(cx: Scope, h: Handles) -> Element {
    let mut page = column()
        .padding(16.0)
        .gap(10.0)
        .overflow_y(Overflow::Scroll)
        .scroll_handle(h.scroll)
        .test_id("scroll")
        .grow(1.0)
        .min_height(0.0);
    for n in 0..30 {
        let name = cx.signal(format!("Value {n}"));
        let on = cx.signal(n % 2 == 0);
        let wide = cx.signal(n % 3 == 0);
        let choice = cx.signal(0_usize);
        let level = cx.signal(0.4_f32);
        let field = text_input(name).placeholder("Name").width(180.0);
        page = page.child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(text(format!("Setting {n}")).width(80.0))
                .child(if n == 0 {
                    field.test_id("type").into_element()
                } else {
                    field.into_element()
                })
                .child(checkbox(on).label("On"))
                .child(switch(wide))
                .child(select(choice, ["First", "Second", "Third"]).width(120.0))
                .child(slider(level).width(120.0))
                .child(button("Apply")),
        );
    }
    page
}

fn picture(seed: u32) -> Image {
    let (w, h) = (320_u32, 200_u32);
    let pixels: Vec<u32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let r = (x + seed * 37) & 0xff;
            let g = (y * 2 + seed * 11) & 0xff;
            let b = (x ^ y).wrapping_add(seed * 5) & 0xff;
            0xff00_0000 | r << 16 | g << 8 | b
        })
        .collect();
    Image::from_premul_bgra8(w, h, pixels.into()).expect("the size fits")
}

/// 2,000 rows that take turns with 40 pictures, decoded when first shown.
fn pictures(cx: Scope, h: Handles) -> Element {
    let rows = cx.signal((0..2000_u32).collect::<Vec<_>>());
    let loaded: Rc<RefCell<HashMap<u32, Image>>> = Rc::default();
    virtual_list(
        rows,
        72.0,
        |&id| id,
        move |_, id| {
            let n = id.get_untracked();
            let shown = loaded
                .borrow_mut()
                .entry(n % 40)
                .or_insert_with(|| picture(n % 40))
                .clone();
            row()
                .height(72.0)
                .padding((6.0, 12.0))
                .gap(12.0)
                .align(Align::Center)
                .child(image(shown).width(96.0).height(60.0).radius(6.0))
                .child(
                    column()
                        .gap(2.0)
                        .child(text(format!("Picture {n}")).bold())
                        .child(text(format!("Taken on day {} of the trip", n % 28 + 1))),
                )
        },
    )
    .grow(1.0)
    .min_height(0.0)
    .scroll_handle(h.scroll)
    .test_id("scroll")
}

fn data_table(cx: Scope, h: Handles) -> Element {
    let _ = h;
    let rows = cx.list_signal((0..10_000_u32).collect());
    let mut view = table(rows, |&id| id);
    for name in ["Name", "Size", "Kind", "Owner", "Changed"] {
        view = view.column(
            table_column(name, move |_, id: Signal<u32>| {
                text_rx(move || format!("{name} {}", id.get()))
            })
            .width(150.0)
            .sortable(true),
        );
    }
    column()
        .padding(12.0)
        .grow(1.0)
        .min_height(0.0)
        .child(view.height(pct(100.0)).test_id("scroll"))
}

fn editor(cx: Scope, _: Handles) -> Element {
    let lines: Vec<String> = (0..5000)
        .map(|n| format!("Line {n}: the quick brown fox jumps over the lazy dog, then rests."))
        .collect();
    let content = cx.signal(lines.join("\n"));
    column()
        .padding(12.0)
        .grow(1.0)
        .min_height(0.0)
        .child(text_area(content).rows(20, 20).test_id("type"))
}

fn motion(_: Scope, _: Handles) -> Element {
    let mut page = column().padding(24.0).gap(16.0);
    for n in 0..4 {
        let turn = Keyframes::new(ms(1200), [(0.0, 0.0), (1.0, 360.0)])
            .forever()
            .play();
        let slide = Keyframes::new(ms(900 + 100 * n), [(0.0, 0.0), (1.0, 200.0)])
            .forever()
            .alternate()
            .play();
        let fade = Keyframes::new(ms(700), [(0.0, 0.3), (1.0, 1.0)])
            .forever()
            .alternate()
            .play();
        page = page.child(
            row()
                .gap(20.0)
                .align(Align::Center)
                .child(spinner().size(24.0))
                .child(
                    column()
                        .size(40.0)
                        .radius(8.0)
                        .bg(Color::hex(0x6366f1))
                        .rotate_rx(turn),
                )
                .child(
                    column()
                        .size(40.0)
                        .radius(20.0)
                        .bg(Color::hex(0x16a34a))
                        .shadow(Shadow::new(0.0, 4.0, 12.0, Color::BLACK.with_alpha(0.3)))
                        .translate_rx(move || (slide.get(), 0.0)),
                )
                .child(text("Working on it").opacity_rx(fade).margin_left(220.0)),
        );
    }
    page
}

fn overlays(cx: Scope, h: Handles) -> Element {
    let open = h.dialog;
    let _ = cx;
    column()
        .padding(24.0)
        .gap(12.0)
        .child(
            menu(button("Actions"))
                .item(menu_item("Rename").shortcut("F2"))
                .item(menu_item("Duplicate"))
                .separator()
                .item(menu_item("Delete")),
        )
        .child(button("Ask").on_click(move || open.set(true)))
        .child(
            dialog(open, "Delete this file?")
                .description("It is moved to the trash, where it stays for 30 days.")
                .actions(move |_| {
                    row()
                        .gap(8.0)
                        .child(button("Cancel").on_click(move || open.set(false)))
                        .child(button("Delete").danger())
                }),
        )
}
