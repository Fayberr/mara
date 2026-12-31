//! Make a transparent picture from a view and save the current window as PNG.

use mara::export::{self, Options};
use mara::prelude::*;
use mara::ui::UiConfig;

pub fn thumbnail() -> Result<Image, export::Error> {
    export::element(
        |_| {
            column()
                .padding(8.0)
                .child(row().size(40.0).radius(10.0).bg(Color::hex(0x155e75)))
        },
        UiConfig {
            size: Size::new(56.0, 56.0),
            scale: 1.25,
            clear: Color::TRANSPARENT,
            ..UiConfig::default()
        },
    )
}

pub fn view(cx: Scope) -> Element {
    let status = cx.signal(String::new());
    let window = mara::try_use_window();
    let preview = match thumbnail() {
        Ok(picture) => image(picture).size(56.0),
        Err(error) => text(error.to_string()),
    };
    column()
        .padding(16.0)
        .gap(12.0)
        .child(preview)
        .child(button("Save window picture").on_click(move || {
            if let Some(window) = &window {
                window.export_picture(
                    Options {
                        scale: 1.25,
                        clear: Some(Color::TRANSPARENT),
                    },
                    move |picture| {
                        let outcome = picture
                            .and_then(|picture| export::png(&picture))
                            .map_err(|error| error.to_string())
                            .and_then(|png| {
                                std::fs::write("window.png", png).map_err(|error| error.to_string())
                            });
                        status.set(match outcome {
                            Ok(()) => "Saved window.png".into(),
                            Err(error) => error,
                        });
                    },
                );
            }
        }))
        .child(text_rx(status))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Export a picture").size(240.0, 152.0), view)
        .run()
}
