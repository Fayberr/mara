//! Popovers anchored to a NodeRef, modal dialogs, and tooltips.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let anchor = cx.node_ref();
    let menu_open = cx.signal(false);
    let dialog_open = cx.signal(false);
    let chosen = cx.signal(String::from("none"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .child(
                    button("Actions")
                        .node_ref(anchor)
                        .on_click(move || menu_open.update(|v| *v = !*v))
                        .tooltip(|_| {
                            row()
                                .padding((4.0, 8.0))
                                .radius(6.0)
                                .bg(Color::hex(0x0f172a))
                                .color(Color::WHITE)
                                .font_size(12.0)
                                .child("Open menu")
                        }),
                )
                .child(
                    button("Delete...")
                        .danger()
                        .on_click(move || dialog_open.set(true)),
                ),
        )
        .child(text_rx(move || format!("Action: {}", chosen.get())))
        .child(overlay(
            menu_open,
            Overlay::popover()
                .anchor(anchor)
                .placement(Placement::BottomStart)
                .match_anchor_width(true),
            move |_| {
                column()
                    .padding(6.0)
                    .gap(2.0)
                    .radius(8.0)
                    .bg(Color::WHITE)
                    .border(1.0, Color::hex(0xcbd5e1))
                    .shadow(Shadow::new(0.0, 6.0, 18.0, Color::rgba8(0, 0, 0, 35)))
                    .child(button("Rename").ghost().on_click(move || {
                        chosen.set("Rename".into());
                        menu_open.set(false);
                    }))
                    .child(button("Duplicate").ghost().on_click(move || {
                        chosen.set("Duplicate".into());
                        menu_open.set(false);
                    }))
            },
        ))
        .child(overlay(dialog_open, Overlay::dialog(), move |_| {
            column()
                .width(320.0)
                .padding(20.0)
                .gap(12.0)
                .radius(12.0)
                .bg(Color::WHITE)
                .shadow(Shadow::new(0.0, 12.0, 32.0, Color::rgba8(0, 0, 0, 60)))
                .child(text("Confirm delete").bold().font_size(16.0))
                .child(text("This removes the item permanently."))
                .child(
                    row()
                        .gap(8.0)
                        .justify(Justify::End)
                        .child(button("Cancel").on_click(move || dialog_open.set(false)))
                        .child(button("Confirm").danger().on_click(move || {
                            chosen.set("Deleted".into());
                            dialog_open.set(false);
                        })),
                )
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Overlays").size(480.0, 320.0), view)
        .run()
}
