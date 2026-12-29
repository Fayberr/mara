//! What floats above the window: the profile card, the pickers, the delete
//! question, pictures and messages that pop up.

use super::Shell;
use super::common::{avatar_with_status, small_caps, status_name};
use super::emoji;
use crate::markup::PERSON;
use crate::server::{ROLES, Seq, UserId};
use crate::store::{Feed, Place};
use crate::theme::Tint;
use mara::prelude::*;
use std::sync::Arc;

/// An emoji or sticker picker asked for from a composer.
#[derive(Clone, Copy, PartialEq)]
pub struct Picker {
    pub feed: Feed,
    /// The button that opened it, which also closes it again.
    pub button: NodeRef,
    /// The composer, which the picker stands above.
    pub card: NodeRef,
}

/// Above its composer, in line with the button that opened it.
fn above_composer(picker: Picker) -> Overlay {
    Overlay::popover()
        .anchor(picker.button)
        .vertical_anchor(picker.card)
        .placement(Placement::TopEnd)
        .gap(6.0)
}

/// What is open above the window.
#[derive(Clone, Copy)]
pub struct Layers {
    /// Whose profile card is open, and where it was asked for.
    pub profile: Signal<Option<(UserId, Point)>>,
    /// The message a reaction is being picked for.
    pub react: Signal<Option<(u32, Seq)>>,
    pub emoji: Signal<Option<Picker>>,
    pub stickers: Signal<Option<Picker>>,
    pub delete: Signal<Option<(u32, Seq)>>,
    pub toasts: Toasts,
    pub viewer: Signal<ImageViewer>,
    /// Where the pointer last went down, for popups asked for without a point.
    pub pointer: Signal<Point>,
}

impl Layers {
    pub fn new(cx: Scope) -> Layers {
        Layers {
            profile: cx.signal(None),
            react: cx.signal(None),
            emoji: cx.signal(None),
            stickers: cx.signal(None),
            delete: cx.signal(None),
            toasts: Toasts::new(cx),
            viewer: cx.signal(ImageViewer::new(cx)),
            pointer: cx.signal(Point::new(200.0, 200.0)),
        }
    }
}

/// An `open` flag for an overlay that shows while `state` holds something.
fn open_while<T: Clone + PartialEq + 'static>(state: Signal<Option<T>>) -> Signal<bool> {
    let open = signal(false);
    effect(move || open.set(state.with(Option::is_some)));
    // Closing by Escape or a press outside clears the state too.
    effect(move || {
        if !open.get() && state.with_untracked(Option::is_some) {
            state.set(None);
        }
    });
    open
}

fn panel(shell: Shell) -> Element {
    let look = shell.look;
    column()
        .padding(8.0)
        .radius(14.0)
        .smoothing(0.8)
        .outline(look, |p| p.line)
        .fill_with(look, |p| p.raised)
        .fg(look, |p| p.ink)
        .shadow(Shadow::new(0.0, 10.0, 30.0, Color::rgba8(0, 0, 0, 60)))
        .font_family("Inter Variable, Noto Color Emoji, sans-serif")
        .enter(|s| s.opacity(0.0).scale(0.97))
        .exit(|s| s.opacity(0.0))
        .transition(Transition::new(
            [Prop::Opacity, Prop::Transform],
            ms(120),
            Ease::OUT,
        ))
}

/// Shows what the user should hear about as a small card with a way there.
pub fn in_app_notices(shell: Shell) {
    let client = shell.client;
    effect(move || {
        let Some(notice) = client.notice.get() else {
            return;
        };
        if !client.settings.in_app_notices.get_untracked() || !client.window_focused.get_untracked()
        {
            return;
        }
        let (channel, seq) = (notice.channel, notice.seq);
        shell.layers.toasts.show(
            toast(notice.title.to_string())
                .description(notice.body.to_string())
                .action("Open", move || {
                    client.open(client.main, channel);
                    if seq > 0 {
                        client.main.reveal(client, seq);
                    }
                }),
        );
    });
}

pub fn layers(shell: Shell) -> Element {
    column()
        .child(profile_card(shell))
        .child(reaction_picker(shell))
        .child(composer_pickers(shell))
        .child(delete_question(shell))
        .child(image_viewer(shell.layers.viewer.get_untracked()))
        .child(toaster(shell.layers.toasts))
}

fn profile_card(shell: Shell) -> Element {
    let state = shell.layers.profile;
    let open = open_while(state);
    dynamic(move |_| {
        let Some((id, at)) = state.get() else {
            return column();
        };
        column().child(overlay(open, Overlay::at(at), move |_| profile(shell, id)))
    })
}

fn profile(shell: Shell, id: UserId) -> Element {
    let client = shell.client;
    let look = shell.look;
    let Some(user) = client.user(id) else {
        return panel(shell).child(text("Unknown person"));
    };
    let role = client
        .roster
        .with_untracked(|r| {
            r.as_ref()
                .and_then(|r| r.members.iter().find(|m| m.user.id == id).map(|m| m.role))
        })
        .map(|role| ROLES[usize::from(role).min(ROLES.len() - 1)]);
    let direct = client.channels.with_untracked(|c| {
        c.values()
            .find(|c| c.kind == crate::server::ChannelKind::Direct && c.people == [id])
            .map(|c| c.id)
    });
    let status = client.status(id);
    panel(shell)
        .width(260.0)
        .padding(16.0)
        .gap(10.0)
        .role(Role::Dialog)
        .aria_label(format!("Profile of {}", user.name))
        .test_id("profile")
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(avatar_with_status(client, look, id, 52.0, |p| p.raised))
                .child(
                    column()
                        .gap(2.0)
                        .min_width(0.0)
                        .child(text(user.name.to_string()).font_size(16.0).font_weight(700))
                        .child(
                            text(format!("@{}", user.handle))
                                .font_size(12.0)
                                .fg(look, |p| p.muted),
                        ),
                ),
        )
        .child(
            text(status_name(status))
                .font_size(12.0)
                .fg(look, |p| p.soft),
        )
        .child(small_caps(look, "ROLE"))
        .child(text(role.unwrap_or("Member of the community")).font_size(13.0))
        .child(
            (Some(id) != client.me.get_untracked().map(|m| m.id)).then(|| {
                let mention = format!("@{}", user.name);
                row()
                    .gap(8.0)
                    .child(direct.map(|channel| {
                        button("Send message").primary().on_click(move || {
                            shell.layers.profile.set(None);
                            client.go_to(Place::Directs);
                            client.open(client.main, channel);
                        })
                    }))
                    .child(button("Mention").on_click(move || {
                        shell.layers.profile.set(None);
                        let field = client.main.field;
                        field.insert_object(TextObject::new(
                            PERSON,
                            u64::from(id),
                            mention.clone(),
                        ));
                        field.insert(" ");
                        field.focus();
                    }))
            }),
        )
}

fn reaction_picker(shell: Shell) -> Element {
    let state = shell.layers.react;
    let open = open_while(state);
    dynamic(move |_| {
        let Some((channel, seq)) = state.get() else {
            return column();
        };
        let at = shell.layers.pointer.get_untracked();
        column().child(overlay(open, Overlay::at(at), move |_| {
            panel(shell)
                .role(Role::Dialog)
                .aria_label("Add a reaction")
                .child(emoji::picker(shell, move |glyph| {
                    shell.client.react(channel, seq, glyph, true);
                    state.set(None);
                }))
        }))
    })
}

fn composer_pickers(shell: Shell) -> Element {
    let emoji_state = shell.layers.emoji;
    let sticker_state = shell.layers.stickers;
    let emoji_open = open_while(emoji_state);
    let sticker_open = open_while(sticker_state);
    column()
        .child(dynamic(move |_| {
            let Some(picker) = emoji_state.get() else {
                return column();
            };
            let feed = picker.feed;
            column().child(overlay(emoji_open, above_composer(picker), move |_| {
                panel(shell)
                    .role(Role::Dialog)
                    .aria_label("Emoji")
                    .child(emoji::picker(shell, move |glyph| {
                        emoji::insert(feed, glyph);
                        emoji_state.set(None);
                    }))
            }))
        }))
        .child(dynamic(move |_| {
            let Some(picker) = sticker_state.get() else {
                return column();
            };
            let feed = picker.feed;
            column().child(overlay(sticker_open, above_composer(picker), move |_| {
                panel(shell)
                    .role(Role::Dialog)
                    .aria_label("Stickers")
                    .child(emoji::stickers(shell, move |at| {
                        let channel = feed.channel.get_untracked();
                        shell
                            .client
                            .post(channel, None, "".into(), None, Vec::new(), Some(at));
                        sticker_state.set(None);
                    }))
            }))
        }))
}

fn delete_question(shell: Shell) -> Element {
    let state = shell.layers.delete;
    let open = open_while(state);
    column().child(
        confirm(open, "Delete message")
            .description("This removes it for everyone and cannot be undone.")
            .confirm_label("Delete")
            .destructive()
            .on_confirm(move || {
                if let Some((channel, seq)) = state.get_untracked() {
                    shell.client.delete(channel, seq);
                }
            }),
    )
}

pub fn say(shell: Shell, title: &str, detail: &str) {
    let mut message = toast(title.to_owned());
    if !detail.is_empty() {
        message = message.description(detail.to_owned());
    }
    shell.layers.toasts.show(message);
}

pub fn open_image(shell: Shell, bytes: Arc<[u8]>, thumbnail: Rect) {
    let viewer = shell.layers.viewer.get_untracked();
    viewer.open(bytes, Some(thumbnail));
}

pub fn save_file(shell: Shell, name: String) {
    let chosen = FileDialog::new()
        .title("Save file")
        .file_name(name.clone())
        .save_file();
    shell.client.main.scope.spawn(async move {
        if let Some(path) = chosen.await {
            // The made-up service has no real file behind it.
            match std::fs::write(&path, format!("{name}\n")) {
                Ok(()) => say(shell, "Saved", &path.display().to_string()),
                Err(error) => say(shell, "Could not save", &error.to_string()),
            }
        }
    });
}
