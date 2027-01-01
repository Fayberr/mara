//! A web page inside the window that talks with the app.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let said = cx.signal(String::from("Nothing yet"));
    let shop = Origin::parse("https://shop.example.com").expect("an address");
    let page = webview("https://shop.example.com/cart")
        // Both directions: only this origin may send, and only it gets something.
        .allow_messages_from(shop.clone())
        .navigation_policy(move |to| match Origin::parse(to.url) {
            Ok(origin) if origin == shop => Decision::Allow,
            // A click on a link to elsewhere. What the page does by itself stays away.
            _ if to.user_initiated => Decision::OpenOutside,
            _ => Decision::Deny,
        })
        .permission_policy(|_, wanted| wanted == Permission::Location)
        .document_start("document.documentElement.dataset.inApp = 'yes';")
        .on_event(move |event| match event {
            WebViewEvent::Message { text, .. } => {
                said.set(text);
            }
            WebViewEvent::Failed(error) => eprintln!("page: {error}"),
            _ => {}
        });
    let handle = page.handle();
    let outside = handle.clone();
    column()
        .full()
        .child(
            row()
                .padding(12.0)
                .gap(12.0)
                .align(Align::Center)
                .child(button("Empty the cart").on_click(move || {
                    if let Err(error) = handle.post_message("empty") {
                        eprintln!("not sent: {error}");
                    }
                }))
                .child(button("Open in browser").on_click(move || {
                    if let Err(error) = outside.open_outside() {
                        eprintln!("not opened: {error}");
                    }
                }))
                .child(text_rx(said)),
        )
        .child(page.grow(1.0).min_height(0.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Shop").size(900.0, 640.0), view)
        .run()
}
