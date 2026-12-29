//! What a desktop app does beyond its main window: windows for single
//! channels, links that open a message, and with the `desktop` feature a tray
//! icon, system notifications, one running instance and a remembered size.

#[cfg(feature = "desktop")]
pub mod native;

use crate::server::{ChannelId, Seq};
use crate::store::{Client, Feed};
use crate::ui;
use mara::prelude::*;

/// The scheme of links into the app.
pub const SCHEME: &str = "alder";

/// A place a link points to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub channel: ChannelId,
    pub message: Option<Seq>,
}

/// `alder://channel/12` or `alder://message/2/1999`.
pub fn parse_link(link: &str) -> Option<Target> {
    let rest = link.strip_prefix(SCHEME)?.strip_prefix("://")?;
    let mut parts = rest.trim_end_matches('/').split('/');
    let kind = parts.next()?;
    let channel = parts.next()?.parse().ok()?;
    let message = match kind {
        "channel" => None,
        "message" => Some(parts.next()?.parse().ok()?),
        _ => return None,
    };
    parts
        .next()
        .is_none()
        .then_some(Target { channel, message })
}

/// Goes where a link points, now or as soon as the app knows the channels.
pub fn follow(cx: Scope, client: Client, target: Target) {
    let pending = cx.signal(Some(target));
    cx.effect(move || {
        if !client.ready.get() {
            return;
        }
        let Some(target) = pending.get() else {
            return;
        };
        untrack(|| {
            pending.set(None);
            if client.channel(target.channel).is_none() {
                return;
            }
            client.open(client.main, target.channel);
            if let Some(seq) = target.message {
                client.main.reveal(client, seq);
            }
        });
    });
}

/// Opens a channel in a window of its own. It has its own scroll position and
/// draft, and goes away with the window.
pub fn pop_out(client: Client, channel: ChannelId) {
    let Some(name) = client.channel(channel).map(|c| c.name.to_string()) else {
        return;
    };
    let window = Window::new(format!("{name} · Alder"))
        .size(560.0, 720.0)
        .min_size(400.0, 420.0);
    let window = crate::with_fonts(window);
    let opened = open_window(window, move |cx| popped(cx, client, channel, 560.0));
    if let Err(error) = opened {
        eprintln!("messenger: could not open a window: {error}");
    }
}

/// The content of a popped out window.
pub fn popped(cx: Scope, client: Client, channel: ChannelId, width: f32) -> Element {
    let look = ui::provide_look(cx, client);
    let zoom = client.settings.zoom;
    cx.effect(move || mara::ui::set_zoom(zoom.get()));
    let feed = Feed::new(client.cx, ChannelId::MAX);
    client.feeds.update(|f| f.push(feed));
    cx.on_cleanup(move || {
        client.feeds.update(|f| f.retain(|f| f.scope != feed.scope));
        feed.scope.dispose();
    });
    client.open(feed, channel);
    let shell = ui::Shell::popped(cx, client, look, width);
    ui::popped_view(shell, feed)
}
