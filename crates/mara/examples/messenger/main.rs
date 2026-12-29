//! A test load for the framework, not what Mara is for (see `docs/VISION.md`).
//!
//! Alder, a calm messenger for a federation of makers' communities: a whole
//! app built with Mara's public API.
//!
//! A simulated service (`server/`) runs in the same process on its own thread:
//! 40 communities, 600 channels, 20,000 members, a channel with 200,000
//! messages, direct messages and groups, traffic, delays and dropped
//! connections. The app only talks to it through requests and events.
//!
//! ```text
//! scripts/cargo run --release -p mara --example messenger --features desktop,clipboard-image
//! ```
//!
//! Options: `--dark`, `--quiet` (no made-up traffic), `--steady` (the line
//! never drops), `--seed <n>`, `--register-links` (registers `alder://` links
//! for this user), and a link such as `alder://message/2/199990`.

// The app's own types are never printed.
#![allow(missing_debug_implementations)]

mod art;
mod desktop;
mod icons;
mod markup;
mod server;
mod store;
mod theme;
mod ui;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod budget;

use mara::prelude::*;
use server::{Config, Event, ThreadLink};
use std::rc::Rc;
use store::Client;

const INTER: &[u8] = include_bytes!("../../../../assets/test-fonts/InterVariable.ttf");
const MONO: &[u8] = include_bytes!("../../../../assets/test-fonts/JetBrainsMono-Regular.ttf");

/// The text fonts the app ships, so it looks the same everywhere. Emoji come
/// from the system: a shipped subset under the same family name would hide the
/// system's full font.
pub fn with_fonts(window: Window) -> Window {
    [INTER, MONO]
        .into_iter()
        .fold(window, |window, font| window.font(font.to_vec()))
}

/// For tests, which must not depend on the machine: the text fonts and a few
/// emoji.
#[cfg(test)]
pub fn fonts() -> Vec<Vec<u8>> {
    const EMOJI: &[u8] = include_bytes!("../../../../assets/test-fonts/NotoColorEmoji-COLRv1.ttf");
    [INTER, MONO, EMOJI]
        .into_iter()
        .map(<[u8]>::to_vec)
        .collect()
}

struct Options {
    dark: bool,
    config: Config,
}

fn options(args: &[String]) -> Options {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let mut config = Config {
        traffic: !has("--quiet"),
        drops: !has("--steady") && !has("--quiet"),
        ..Config::default()
    };
    if let Some(seed) = args
        .iter()
        .position(|a| a == "--seed")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
    {
        config.seed = seed;
    }
    Options {
        dark: has("--dark"),
        config,
    }
}

/// Starts the service on its thread and a client that listens to it.
pub fn connect(cx: Scope, config: Config, dark: bool) -> Client {
    let (events, mut inbox) = mara::reactive::channel::<Vec<Event>>();
    let link = ThreadLink::spawn(config, events);
    let client = Client::new(cx, Rc::new(link), dark);
    cx.spawn(async move {
        while let Some(events) = inbox.recv().await {
            client.apply(events);
        }
    });
    client
}

fn main() -> mara::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = options(&args);
    // The app's state belongs to no window: every window shares it.
    let root = Scope::new_root();

    #[cfg(feature = "desktop")]
    let mut guard = {
        if args.iter().any(|a| a == "--register-links")
            && let Ok(exe) = std::env::current_exe()
            && let Err(error) =
                mara::desktop::deeplink::register_scheme(desktop::SCHEME, "Alder", &exe)
        {
            eprintln!("messenger: links not registered: {error}");
        }
        // A second launch hands its link to the first and ends here.
        let Some(guard) = desktop::native::claim(root, &args) else {
            return Ok(());
        };
        guard
    };

    let client = connect(root, options.config, options.dark);
    if let Some(target) = args.iter().find_map(|a| desktop::parse_link(a)) {
        desktop::follow(root, client, target);
    }

    #[allow(unused_mut)]
    let mut window = Window::new("Alder")
        .size(1280.0, 820.0)
        .min_size(480.0, 420.0);
    #[cfg(feature = "desktop")]
    let launches = {
        window = desktop::native::restore(window);
        guard.launches()
    };
    App::new()
        .window(with_fonts(window), move |cx| {
            #[cfg(feature = "desktop")]
            {
                desktop::native::remember(cx);
                desktop::native::attach(cx, client, launches);
            }
            ui::root(cx, client, 1280.0)
        })
        .run()
}
