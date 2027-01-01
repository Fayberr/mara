//! A window with its own bar: title, search field, three buttons, full screen, a second window.

use mara::prelude::*;

/// One of the three buttons. `wash` is its color under the pointer.
fn bar_button(
    name: &'static str,
    icon: &'static str,
    wash: Color,
    run: fn(&WindowHandle),
) -> Element {
    // `None` in a test without a window, where the button then does nothing.
    let window = try_use_window();
    row()
        .width(46.0)
        .height(40.0)
        .center()
        .role(Role::Button)
        .aria_label(name)
        .hover(move |s| s.bg(wash).color(Color::WHITE))
        .active(move |s| s.bg(wash.mix(Color::BLACK, 0.2)).color(Color::WHITE))
        .on_click(move || {
            if let Some(window) = &window {
                run(window);
            }
        })
        // Filled, so that the icon takes the text color.
        .child(svg_path(icon).view_box(0.0, 0.0, 12.0, 12.0).size(12.0))
}

fn bar(search: Signal<String>, full: Signal<bool>) -> Element {
    const MINIMIZE: &str = "M1 6H11V7H1Z";
    const MAXIMIZE: &str = "M1 1H11V11H1Z M2 2V10H10V2Z";
    const CLOSE: &str = "M1.35 .65 6 5.3 10.65 .65 11.35 1.35 6.7 6 11.35 10.65 10.65 11.35 \
                         6 6.7 1.35 11.35 .65 10.65 5.3 6 .65 1.35Z";
    let gray = Color::hex(0x475569);
    let red = Color::hex(0xc42b1c);

    titlebar_drag(
        row()
            // Not taken away in full screen, but flat and hidden: see below.
            .height_rx(move || if full.get() { 0.0 } else { 40.0 })
            .visible_rx(move || !full.get())
            .shrink(0.0)
            .align(Align::Center)
            .bg(Color::hex(0xe2e8f0))
            .child(
                row()
                    .grow(1.0)
                    .basis(0.0)
                    .padding_left(14.0)
                    .child(text("Notes").font_weight(weight::SEMIBOLD)),
            )
            // Without the mark, a press in the field would move the window.
            .child(titlebar_interactive(
                row().width(220.0).child(
                    text_input(search)
                        .placeholder("Search")
                        .aria_label("Search")
                        .height(28.0)
                        .width(pct(100.0)),
                ),
            ))
            .child(
                row()
                    .grow(1.0)
                    .basis(0.0)
                    .justify(Justify::End)
                    .child(titlebar_interactive(bar_button(
                        "Minimize",
                        MINIMIZE,
                        gray,
                        WindowHandle::minimize,
                    )))
                    .child(titlebar_maximize(bar_button(
                        "Maximize or restore",
                        MAXIMIZE,
                        gray,
                        WindowHandle::toggle_maximize,
                    )))
                    .child(titlebar_interactive(bar_button(
                        "Close",
                        CLOSE,
                        red,
                        WindowHandle::close,
                    ))),
            ),
    )
}

pub fn view(cx: Scope) -> Element {
    let search = cx.signal(String::new());
    // The window does not report full screen, so the program remembers it.
    let full = cx.signal(false);
    let window = try_use_window();
    let set_full = move |on: bool| {
        full.set(on);
        if let Some(window) = &window {
            window.set_fullscreen(on);
        }
    };
    column()
        .full()
        .on_key_down(move |e| {
            let Some(key) = e.key() else { return };
            let on = full.get_untracked();
            match key.code {
                KeyCode::Function(11) if !key.repeat => set_full(!on),
                KeyCode::Escape if on => set_full(false),
                _ => return,
            }
            e.prevent_default();
        })
        .child(bar(search, full))
        .child(
            column()
                .grow(1.0)
                .padding(24.0)
                .gap(12.0)
                .child(text_rx(move || match search.get().as_str() {
                    "" => "All notes".to_owned(),
                    words => format!("Notes with \"{words}\""),
                }))
                .child(text("F11 fills the screen, Esc goes back."))
                .child(row().child(second_window(cx, search))),
        )
}

/// A button that opens one more window, or closes it again.
fn second_window(cx: Scope, search: Signal<String>) -> Element {
    let opened = cx.signal(None);
    button("Show the search in a window")
        .on_click(move || {
            if let Some(id) = opened.get_untracked() {
                let _ = mara::close_window(id);
                return;
            }
            let window = Window::new("Search")
                .size(280.0, 120.0)
                .max_size(560.0, 240.0);
            // The signal is the same one: typing in one window shows in the other.
            match open_window(window, move |cx| {
                // Runs when the window closes, whoever closed it.
                cx.on_cleanup(move || {
                    opened.set(None);
                });
                column()
                    .padding(24.0)
                    .child(text_rx(move || format!("Searching: {}", search.get())))
            }) {
                Ok(id) => {
                    opened.set(Some(id));
                }
                Err(error) => eprintln!("no second window: {error}"),
            }
        })
        .into_element()
}

#[allow(dead_code)]
fn main() -> mara::Result<()> {
    App::new()
        .window(
            Window::new("Notes")
                .size(760.0, 420.0)
                .min_size(480.0, 240.0)
                .frameless(true),
            view,
        )
        .run()
}
