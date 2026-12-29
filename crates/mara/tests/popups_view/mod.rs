//! The window both popup tests drive: small, with a menu at the top, a button
//! with a long tooltip below it, and places to drag from and to.

use mara::prelude::*;

pub const TITLE: &str = "mara popups test";

pub fn view(_cx: Scope) -> Element {
    let window = use_window();
    let pick = move |name: &'static str| {
        let window = window.clone();
        // The title is the one thing another process can read back.
        move || window.set_title(format!("{TITLE}: {name}"))
    };
    let file = menu(button("File"))
        .item(menu_item("New").on_select(pick("new")))
        .item(menu_item("Open").on_select(pick("open")))
        .item(menu_item("Save").on_select(pick("save")))
        .item(menu_item("Duplicate").on_select(pick("duplicate")))
        .item(
            menu_item("Share").submenu(
                menu_items()
                    .item(menu_item("Copy link").on_select(pick("link")))
                    .item(menu_item("Email").on_select(pick("email"))),
            ),
        )
        .separator()
        .item(menu_item("Delete").danger().on_select(pick("delete")));
    column()
        .padding(20.0)
        .gap(16.0)
        .child(row().child(file))
        .child(row().child(button("Info").tooltip(tooltip(
            "Says a great deal about this very small window, far more than fits \
             above or below the button it belongs to, so it has to leave the \
             window to be read in full.",
        ))))
}

/// The shared view with places to drag from and to, in the window and in a
/// popover that reaches below it.
pub fn with_drags(cx: Scope) -> Element {
    let window = use_window();
    let open = cx.signal(false);
    let carry = |text: &'static str| {
        button(text).on_pointer_down(move |e| e.start_drag(DragRequest::text(text)))
    };
    let land = move |place: &'static str| {
        let window = window.clone();
        let files = window.clone();
        column()
            .width(90.0)
            .height(30.0)
            .bg(Color::rgb8(200, 210, 220))
            .on_file_drop(move |e| {
                let names: Vec<_> = e
                    .file_paths()
                    .iter()
                    .filter_map(|p| p.file_name()?.to_str())
                    .collect();
                files.set_title(format!("{TITLE}: {place} got {}", names.join(" ")));
            })
            .on_data_drop(move |e| {
                if let Some(DragData::Text(text)) = e.drag_data() {
                    window.set_title(format!("{TITLE}: {place} got {text}"));
                }
            })
    };
    let popover = Overlay::at(Point::new(40.0, 120.0)).dismiss_on_outside_press(false);
    column()
        .child(view(cx))
        .child(
            button("Drag")
                .absolute()
                .left(150.0)
                .top(20.0)
                .on_click(move || open.set(true)),
        )
        .child(carry("window").absolute().left(150.0).top(64.0))
        .child(land("window").absolute().left(150.0).top(104.0))
        .child(overlay(open, popover, {
            let land = land.clone();
            move |_| {
                column()
                    .width(160.0)
                    .padding(10.0)
                    .gap(20.0)
                    .bg(Color::WHITE)
                    // Needs more than the default font.
                    .child(column().height(30.0).child("Grüße 漢字 مرحبا"))
                    .child(carry("popup"))
                    .child(land("popup"))
            }
        }))
}
