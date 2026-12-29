//! Shortcuts that work wherever the focus is.

use super::Shell;
use crate::server::{ChannelId, ChannelKind};
use crate::store::Place;
use mara::prelude::*;
use mara::types::Key;

/// The channels of the open place in the order they are listed.
fn listed(shell: Shell) -> Vec<ChannelId> {
    let client = shell.client;
    match client.place.get_untracked() {
        Place::Community(id) => client.community(id).map_or_else(Vec::new, |c| {
            c.categories
                .iter()
                .flat_map(|k| k.channels.iter().copied())
                .filter(|&ch| {
                    client
                        .channel(ch)
                        .is_some_and(|c| c.kind != ChannelKind::Voice)
                })
                .collect()
        }),
        Place::Directs => {
            let mut ids: Vec<ChannelId> = client.channels.with_untracked(|c| {
                c.values()
                    .filter(|c| c.community.is_none())
                    .map(|c| c.id)
                    .collect()
            });
            ids.sort_unstable();
            ids
        }
    }
}

fn step(shell: Shell, down: bool, unread_only: bool) {
    let client = shell.client;
    let list = listed(shell);
    if list.is_empty() {
        return;
    }
    let now = client.main.channel.get_untracked();
    let at = list.iter().position(|&c| c == now).unwrap_or(0);
    let n = list.len();
    for i in 1..=n {
        let next = list[if down { (at + i) % n } else { (at + n - i) % n }];
        if !unread_only || client.badge(next).unread() > 0 {
            client.open(client.main, next);
            return;
        }
    }
}

pub fn handle(shell: Shell, e: &mut Event) {
    let Some(k) = e.key() else {
        return;
    };
    let (ctrl, alt, shift) = (k.modifiers.control, k.modifiers.alt, k.modifiers.shift);
    let letter = match &k.key {
        Key::Character(c) => c.to_lowercase(),
        _ => String::new(),
    };
    let key = k.key.clone();
    let used = if ctrl && !alt && letter == "k" {
        shell.switcher_open.set(true);
        true
    } else if ctrl && !alt && letter == "f" {
        shell.search_open.set(true);
        true
    } else if ctrl && letter == "," {
        shell.settings_open.set(true);
        true
    } else if ctrl && letter == "/" {
        shell.page.set(4);
        shell.settings_open.set(true);
        true
    } else if ctrl && shift && letter == "m" {
        shell.client.mic_muted.update(|m| *m = !*m);
        true
    } else if alt && !ctrl && matches!(key, Key::ArrowUp | Key::ArrowDown) {
        step(shell, key == Key::ArrowDown, shift);
        true
    } else if key == Key::Escape && shell.search_open.get_untracked() {
        shell.search_open.set(false);
        true
    } else if key == Key::Escape && shell.client.thread.get_untracked().is_some() {
        shell.client.thread.set(None);
        true
    } else if key == Key::Escape {
        shell.client.mark_read(shell.client.main);
        false
    } else {
        false
    };
    if used {
        e.prevent_default();
        e.stop_propagation();
    }
}
