use mara::prelude::*;

use super::{
    art::avatar,
    model::{Chat, Mode, PEOPLE_DATA, room_title},
};
use crate::style::*;

pub(super) fn voice(_cx: Scope, chat: Chat) -> Element {
    let (server, room) = untrack(|| chat.thread());
    let title = if server == 0 {
        room_title(server, room)
    } else {
        room_title(server, 4)
    };
    let pulse = Keyframes::new(ms(1500), [(0.0, 0.92), (0.5, 1.06), (1.0, 0.92)])
        .forever()
        .play();
    let muted_state = chat.muted;
    let leave = chat.clone();
    column()
        .grow(1.0)
        .min_height(0.0)
        .padding(24.0)
        .gap(16.0)
        .child(page_title(title, "Voice room"))
        .child(
            row()
                .grow(1.0)
                .center()
                .gap(12.0)
                .children([0, 1, 5].into_iter().map(|person| {
                    surface(column())
                        .grow(1.0)
                        .min_width(0.0)
                        .max_width(232.0)
                        .height(184.0)
                        .gap(12.0)
                        .center()
                        .child(
                            stack()
                                .size(76.0)
                                .center()
                                .children((person == 0).then(|| {
                                    row().size(76.0).rounded_full().scale_rx(pulse).border_rx({
                                        let c = tone(|p| p.accent_text);
                                        move || (2.0, c())
                                    })
                                }))
                                .child(avatar(person, 61.0, false)),
                        )
                        .child(
                            text(PEOPLE_DATA[person].name)
                                .font_weight(650)
                                .ellipsis(true),
                        )
                        .child(
                            text_rx(move || {
                                if person == 0 {
                                    "Speaking"
                                } else if person == 5 && muted_state.get() {
                                    "Muted"
                                } else {
                                    "Listening"
                                }
                            })
                            .color_rx(tone(|p| p.text_secondary))
                            .font_size(11.0),
                        )
                })),
        )
        .child(
            row()
                .center()
                .gap(8.0)
                .child(switch(muted_state).label("Mute microphone"))
                .child(button("Leave call").danger().on_click(move || {
                    let (server, room) = untrack(|| leave.thread());
                    leave.select(server, if server > 0 { room.min(3) } else { room });
                })),
        )
}

pub(super) fn server_settings(cx: Scope, chat: Chat, toasts: Toasts) -> Element {
    let server = chat.server.get_untracked();
    let (saved_name, saved_alerts, saved_discovery) =
        chat.workspaces.with_untracked(|all| all[server].clone());
    let name = cx.signal(saved_name);
    let alerts = cx.signal(saved_alerts);
    let discovery = cx.signal(saved_discovery);
    let workspaces = chat.workspaces;
    let close = chat.mode;
    column()
        .grow(1.0)
        .min_height(0.0)
        .overflow_y(Overflow::Scroll)
        .padding(24.0)
        .gap(20.0)
        .child(
            row()
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .child(page_title("Workspace settings", "General preferences"))
                .child(action("Back to messages", CLOSE, move || {
                    close.set(Mode::Messages)
                })),
        )
        .child(
            surface(column())
                .max_width(600.0)
                .gap(12.0)
                .padding(18.0)
                .child(text("General").font_weight(670))
                .child(text("Workspace name"))
                .child(text_input(name).aria_label("Workspace name"))
                .child(switch(alerts).label("Notify me about mentions"))
                .child(switch(discovery).label("Show in workspace discovery"))
                .child(
                    button("Save preferences")
                        .primary()
                        .align_self(Align::Start)
                        .on_click(move || {
                            if name.with_untracked(|s| s.trim().is_empty()) {
                                toasts.show(toast("Enter a workspace name").danger());
                            } else {
                                workspaces.update(|all| {
                                    all[server] = (
                                        name.get_untracked().trim().to_owned(),
                                        alerts.get_untracked(),
                                        discovery.get_untracked(),
                                    )
                                });
                                toasts.show(toast("Workspace preferences saved").success());
                            }
                        }),
                ),
        )
}
