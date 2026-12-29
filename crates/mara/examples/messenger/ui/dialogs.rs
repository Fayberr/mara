//! Making channels and communities, and inviting people.

use super::Shell;
use crate::server::Request;
use crate::store::Place;
use crate::theme::Tint;
use mara::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Channel,
    Community,
    Invite,
}

pub fn dialogs(shell: Shell) -> Element {
    column()
        .child(new_channel(shell))
        .child(new_community(shell))
        .child(invite(shell))
}

fn open_flag(shell: Shell, which: Ask) -> Signal<bool> {
    let open = signal(false);
    effect(move || open.set(shell.asking.get() == Some(which)));
    effect(move || {
        if !open.get() && shell.asking.get_untracked() == Some(which) {
            shell.asking.set(None);
        }
    });
    open
}

fn here(shell: Shell) -> Option<u16> {
    match shell.client.place.get_untracked() {
        Place::Community(id) => Some(id),
        Place::Directs => None,
    }
}

fn new_channel(shell: Shell) -> Element {
    let open = open_flag(shell, Ask::Channel);
    let name = signal(String::new());
    let category = signal(0usize);
    let voice = signal(false);
    effect(move || {
        if open.get() {
            name.set(String::new());
            category.set(0);
            voice.set(false);
        }
    });
    let create = move || {
        let chosen = name.get_untracked().trim().to_lowercase().replace(' ', "-");
        let Some(community) = here(shell) else {
            return;
        };
        let id = shell
            .client
            .community(community)
            .and_then(|c| c.categories.get(category.get_untracked()).map(|k| k.id));
        if let (false, Some(id)) = (chosen.is_empty(), id) {
            shell.client.send(Request::CreateChannel {
                community,
                category: id,
                name: chosen,
                voice: voice.get_untracked(),
            });
            open.set(false);
        }
    };
    let empty = memo(move || name.with(|n| n.trim().is_empty()));
    column().child(
        dialog(open, "Create a channel")
            .width(400.0)
            .body(move |_| {
                let names: Vec<String> = here(shell)
                    .and_then(|c| shell.client.community(c))
                    .map(|c| c.categories.iter().map(|k| k.name.to_string()).collect())
                    .unwrap_or_default();
                column()
                    .gap(12.0)
                    .child(label("Name"))
                    .child(
                        text_input(name)
                            .placeholder("e.g. lino-printing")
                            .test_id("channel-name")
                            .aria_label("Channel name")
                            .autofocus()
                            .on_submit(move |_| create()),
                    )
                    .child(label("Category"))
                    .child(select(category, names))
                    .child(switch(voice).label("Voice channel"))
            })
            .actions(move |_| {
                row()
                    .gap(8.0)
                    .child(button("Cancel").on_click(move || open.set(false)))
                    .child(
                        button("Create channel")
                            .primary()
                            .disabled_rx(empty)
                            .test_id("create-channel")
                            .on_click(create),
                    )
            }),
    )
}

fn new_community(shell: Shell) -> Element {
    let open = open_flag(shell, Ask::Community);
    let name = signal(String::new());
    effect(move || {
        if open.get() {
            name.set(String::new());
        }
    });
    let create = move || {
        let chosen = name.get_untracked().trim().to_owned();
        if !chosen.is_empty() {
            shell.client.send(Request::CreateCommunity(chosen));
            open.set(false);
        }
    };
    let empty = memo(move || name.with(|n| n.trim().is_empty()));
    column().child(
        dialog(open, "Start a community")
            .description("A place for one group, with its own channels.")
            .width(400.0)
            .body(move |_| {
                column().gap(8.0).child(label("Name")).child(
                    text_input(name)
                        .placeholder("e.g. Harbour Printers")
                        .test_id("community-name")
                        .aria_label("Community name")
                        .autofocus()
                        .on_submit(move |_| create()),
                )
            })
            .actions(move |_| {
                row()
                    .gap(8.0)
                    .child(button("Cancel").on_click(move || open.set(false)))
                    .child(
                        button("Create")
                            .primary()
                            .disabled_rx(empty)
                            .test_id("create-community")
                            .on_click(create),
                    )
            }),
    )
}

fn invite(shell: Shell) -> Element {
    let open = open_flag(shell, Ask::Invite);
    effect(move || {
        if open.get()
            && let Some(community) = here(shell)
        {
            shell.client.invite.set(None);
            shell.client.send(Request::CreateInvite(community));
        }
    });
    let look = shell.look;
    column().child(
        dialog(open, "Invite people")
            .description("Anyone with the link can join. It stops working after a week.")
            .width(420.0)
            .body(move |_| {
                let code = shell.client.invite;
                row()
                    .gap(8.0)
                    .align(Align::Center)
                    .child(
                        text_rx(move || {
                            code.get()
                                .map_or_else(|| "Making a link…".to_owned(), |c| c.to_string())
                        })
                        .grow(1.0)
                        .padding((8.0, 10.0))
                        .radius(9.0)
                        .fill_with(look, |p| p.code)
                        .font_family(super::content::MONO)
                        .font_size(12.5)
                        .test_id("invite-code"),
                    )
                    .child(button("Copy").on_click(move || {
                        if let Some(code) = code.get_untracked() {
                            mara::ui::copy_to_clipboard(code.to_string());
                            super::say(shell, "Invite link copied", "");
                        }
                    }))
            })
            .actions(move |_| button("Done").primary().on_click(move || open.set(false))),
    )
}
