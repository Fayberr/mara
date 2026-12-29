//! A test load for the framework, not what Mara is for (see `docs/VISION.md`).
//!
//! Fieldnote, a local desktop workspace for a coastal survey team.

mod art;
mod bench;
mod composer;
mod messages;
mod model;
mod style;
mod view;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod budget;

use mara::prelude::*;
use mara::scene::host::{EventResult, Frame, HostRequest, PopupContent, Wakeup, WindowContent};
use mara::types::WindowEvent;
use model::Chat;
use std::cell::RefCell;
use std::sync::Arc;
use std::time::Instant;

fn fonts() -> Vec<Vec<u8>> {
    [
        include_bytes!("../../../../assets/test-fonts/InterVariable.ttf").as_slice(),
        include_bytes!("../../../../assets/test-fonts/JetBrainsMono-Regular.ttf").as_slice(),
        include_bytes!("../../../../assets/test-fonts/NotoColorEmoji-COLRv1.ttf").as_slice(),
    ]
    .into_iter()
    .map(<[u8]>::to_vec)
    .collect()
}

struct Desktop {
    ui: Ui,
    chat: Chat,
    bench: Option<bench::Bench>,
}

impl WindowContent for Desktop {
    fn handle(&mut self, event: WindowEvent) -> EventResult {
        if let WindowEvent::Resized(size) = event {
            self.chat.apply_width(size.width);
        }
        self.ui.handle(event)
    }

    fn frame(&mut self, now: Instant) -> Frame<'_> {
        if let Some(bench) = &mut self.bench {
            bench.frame(&mut self.ui, &self.chat, now)
        } else {
            self.ui.frame(now)
        }
    }

    fn next_wakeup(&self) -> Wakeup {
        if let Some(bench) = &self.bench {
            bench.wakeup()
        } else {
            self.ui.next_wakeup()
        }
    }

    fn take_requests(&mut self) -> Vec<HostRequest> {
        self.ui.take_requests()
    }
    fn set_waker(&mut self, waker: Arc<dyn Fn() + Send + Sync>) {
        self.ui.set_waker(waker);
    }
    fn popup_content(&mut self) -> Option<&mut dyn PopupContent> {
        self.ui.popup_content()
    }
}

fn main() -> mara::Result<()> {
    let started = Instant::now();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let dark = args.iter().any(|arg| arg == "--dark");
    let benchmark = args.iter().any(|arg| arg == "--bench");
    let live = !benchmark && !args.iter().any(|arg| arg == "--quiet");
    let narrow = args.iter().any(|arg| arg == "--narrow");
    let size = if narrow {
        Size::new(900.0, 640.0)
    } else {
        Size::new(1280.0, 820.0)
    };
    let options = Window::new("Fieldnote")
        .size(size.width, size.height)
        .min_size(560.0, 450.0);
    if !benchmark {
        let mut window = options.system_fonts(false);
        for font in fonts() {
            window = window.font(font);
        }
        return App::new()
            .window(window, move |cx| {
                let chat = Chat::new(cx, dark, size.width, live);
                view::chat_view(cx, chat)
            })
            .run();
    }
    mara::platform::run(options.options().clone(), move |id, handle| {
        let state = RefCell::new(None);
        let ui = Ui::new(
            |cx| {
                let chat = Chat::new(cx, dark, size.width, live);
                state.replace(Some(chat.clone()));
                view::chat_view(cx, chat)
            },
            UiConfig {
                size,
                fonts: fonts(),
                system_fonts: false,
                reduced_motion: true,
                ..UiConfig::default()
            },
        );
        let chat = state.into_inner().expect("UI mounted its root");
        Box::new(Desktop {
            ui,
            chat,
            bench: Some(bench::Bench::new(started, id, handle)),
        })
    })
}
