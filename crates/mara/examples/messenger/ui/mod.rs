//! The window: rail, sidebar, conversation and the panel beside it, and what
//! floats above them.

pub mod common;
mod composer;
mod content;
mod dialogs;
pub mod emoji;
mod header;
mod keys;
mod message;
mod overlays;
mod panel;
mod rail;
mod search;
mod settings;
mod sidebar;
mod switcher;
mod timeline;

pub use composer::composer;
use overlays::Picker;
pub use overlays::{Layers, open_image, save_file, say};
pub use timeline::timeline;

use crate::icons;
use crate::server::UserId;
use crate::store::{Client, Feed};
use crate::theme::{Look, Pal, Tint};
use mara::prelude::*;
use mara::ui::{high_contrast, set_reduced_motion};

/// State that belongs to one window rather than to the whole app.
#[derive(Clone, Copy)]
pub struct Shell {
    pub client: Client,
    pub look: Look,
    /// Logical width of the window.
    pub width: Signal<f32>,
    /// The sidebar, when the window is too narrow to keep it.
    pub drawer: Signal<bool>,
    /// The panel on the right: members or a thread.
    pub panel: Signal<bool>,
    pub layers: Layers,
    pub settings_open: Signal<bool>,
    /// The page of the settings.
    pub page: Signal<usize>,
    pub switcher_open: Signal<bool>,
    pub search_open: Signal<bool>,
    pub asking: Signal<Option<dialogs::Ask>>,
    /// Height of the window, for things that must fit inside it.
    pub height: Signal<f32>,
}

pub const RAIL: f32 = 64.0;
pub const SIDEBAR: f32 = 232.0;
/// Below this width the sidebar turns into a drawer.
pub const NARROW: f32 = 720.0;
/// Below this width the right panel covers the conversation.
pub const WIDE: f32 = 1040.0;

impl Shell {
    /// Keeps the size signals in step with the window, when there is one.
    fn follow_window(self, cx: Scope) {
        if let Some(window) = try_use_window() {
            let size = window.size();
            cx.effect(move || {
                let size = size.get();
                self.width.set(size.width);
                self.height.set(size.height);
            });
        }
    }

    fn new(cx: Scope, client: Client, look: Look, width: f32, panel: Signal<bool>) -> Shell {
        let shell = Shell {
            client,
            look,
            width: cx.signal(width),
            drawer: cx.signal(false),
            panel,
            layers: Layers::new(cx),
            settings_open: cx.signal(false),
            page: cx.signal(1),
            switcher_open: cx.signal(false),
            search_open: cx.signal(false),
            asking: cx.signal(None),
            height: cx.signal(820.0),
        };
        shell.follow_window(cx);
        shell
    }

    /// The state of a window that shows one conversation.
    pub fn popped(cx: Scope, client: Client, look: Look, width: f32) -> Shell {
        Shell::new(cx, client, look, width, cx.signal(false))
    }
}

pub fn popped_view(shell: Shell, feed: Feed) -> Element {
    let never = memo(|| false);
    page(shell.look)
        .on_pointer_down_capture(move |e| shell.layers.pointer.set(e.position()))
        .child(conversation(shell, feed, never))
        .child(overlays::layers(shell))
}

/// The palette signal of a window, following the settings.
pub fn provide_look(cx: Scope, client: Client) -> Look {
    let s = client.settings;
    let pal = move || {
        Pal::new(
            s.dark.get(),
            high_contrast(),
            s.accent.get(),
            s.density.get(),
        )
    };
    let look = Look(cx.signal(pal()));
    let theme = provide_theme(look.0.get_untracked().theme());
    cx.effect(move || {
        let next = pal();
        look.0.set(next);
        theme.set(next.theme());
    });
    // Each window is told for itself.
    cx.effect(move || set_reduced_motion(s.reduce_motion.get()));
    look
}

/// The root of a window that is colored and typed for the app.
pub fn page(look: Look) -> Element {
    row()
        .full()
        .align(Align::Stretch)
        .font_family("Inter Variable, Noto Color Emoji, sans-serif")
        .font_size_rx(move || look.get().body_size())
        .fg(look, |p| p.ink)
        .fill_with(look, |p| p.paper)
        .selection_color_rx(move || {
            let p = look.get();
            p.accent.with_alpha(if p.dark { 0.4 } else { 0.28 })
        })
        .selection_text_rx(look.c(|p| p.ink))
}

pub fn root(cx: Scope, client: Client, width: f32) -> Element {
    let look = provide_look(cx, client);
    // The window knows its size before it first reports it.
    let width = try_use_window().map_or(width, |w| w.size().get_untracked().width);
    let shell = Shell::new(cx, client, look, width, cx.signal(false));
    // The member list follows the user's choice where there is room for it.
    let wanted = client.settings.show_members;
    let wide = cx.memo(move || shell.width.get() >= WIDE);
    cx.effect(move || shell.panel.set(wide.get() && wanted.get()));
    if let Some(window) = try_use_window() {
        let focused = window.focused();
        cx.effect(move || {
            client.window_focused.set(focused.get());
            // What came into view while nobody was looking is seen now.
            if focused.get() {
                untrack(|| client.mark_visible(client.main));
            }
        });
    }
    overlays::in_app_notices(shell);
    let zoom = client.settings.zoom;
    cx.effect(move || mara::ui::set_zoom(zoom.get()));
    let narrow = cx.memo(move || shell.width.get() < NARROW);
    page(look)
        .on_pointer_down_capture(move |e| shell.layers.pointer.set(e.position()))
        .on_key_down_capture(move |e| keys::handle(shell, e))
        .child(show(
            move || !narrow.get(),
            move |cx| {
                row()
                    .shrink(0.0)
                    .child(rail::rail(shell))
                    .child(sidebar::sidebar(cx, shell))
            },
        ))
        .child(conversation(shell, client.main, narrow))
        .child(panel::side_panel(shell))
        .child(drawer(shell, narrow))
        .child(overlays::layers(shell))
        .child(settings::settings(shell))
        .child(switcher::switcher(shell))
        .child(dialogs::dialogs(shell))
}

/// The channel column: header, timeline, composer.
pub fn conversation(shell: Shell, feed: Feed, narrow: Memo<bool>) -> Element {
    column()
        .grow(1.0)
        .basis(0.0)
        .min_width(0.0)
        .min_height(0.0)
        .child(header::header(shell, feed, narrow))
        .child(timeline(shell, feed))
        .child(composer(shell, feed))
}

/// The sidebar over the conversation in a narrow window.
fn drawer(shell: Shell, narrow: Memo<bool>) -> Element {
    let drawer = shell.drawer;
    let channel = shell.client.main.channel;
    // Choosing a channel closes it.
    effect(move || {
        channel.get();
        drawer.set(false);
    });
    effect(move || {
        if !narrow.get() {
            drawer.set(false);
        }
    });
    overlay(
        drawer,
        Overlay::dialog().scrim(Color::rgba8(0, 0, 0, 90)),
        move |cx| {
            row()
                .absolute()
                .left(0.0)
                .top(0.0)
                .height(pct(100.0))
                .font_family("Inter Variable, Noto Color Emoji, sans-serif")
                .fg(shell.look, |p| p.ink)
                .enter(|s| s.translate(-24.0, 0.0).opacity(0.0))
                .exit(|s| s.translate(-24.0, 0.0).opacity(0.0))
                .child(rail::rail(shell))
                .child(sidebar::sidebar(cx, shell))
        },
    )
}

pub fn open_profile(shell: Shell, user: UserId) {
    let at = shell.layers.pointer.get_untracked();
    shell.layers.profile.set(Some((user, at)));
}

pub fn open_thread(shell: Shell, channel: u32, seq: u32) {
    shell.client.open_thread(channel, seq);
}

pub fn pick_reaction(shell: Shell, channel: u32, seq: u32) {
    shell.layers.react.set(Some((channel, seq)));
}

pub fn confirm_delete(shell: Shell, channel: u32, seq: u32) {
    shell.layers.delete.set(Some((channel, seq)));
}

/// Opens a picker above its composer, or closes it if it is already open.
pub fn toggle_picker(state: Signal<Option<Picker>>, picker: Picker) {
    let open = state.get_untracked() == Some(picker);
    state.set((!open).then_some(picker));
}

/// Focuses a field once the overlay or bar that was open is gone.
pub fn focus_later(scope: Scope, handle: FocusHandle) {
    scope.timeout(std::time::Duration::ZERO, move || {
        mara::ui::focus(handle);
    });
}

/// The user's own line under the channel list, and the call bar above it.
fn sidebar_footer(shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    let me = memo(move || {
        client
            .me
            .get()
            .map(|m| m.name.to_string())
            .unwrap_or_default()
    });
    column().shrink(0.0).child(call_bar(shell)).child(
        row()
            .height(56.0)
            .padding((0.0, 10.0, 0.0, 12.0))
            .gap(10.0)
            .align(Align::Center)
            .border_top_rx(move || (1.0, look.get().line))
            .child(dynamic(move |_| match client.me.get() {
                Some(m) => common::avatar_with_status(client, look, m.id, 32.0, |p| p.side),
                None => row().size(32.0),
            }))
            .child(
                column()
                    .grow(1.0)
                    .basis(0.0)
                    .min_width(0.0)
                    .gap(1.0)
                    .child(
                        text_rx(me)
                            .font_size(13.0)
                            .font_weight(700)
                            .text_wrap(false)
                            .ellipsis(true),
                    )
                    .child(text("Online").font_size(11.0).fg(look, |p| p.muted)),
            )
            .child(common::icon_action(
                look,
                icons::GEAR,
                "Settings",
                move || {
                    shell.settings_open.set(true);
                },
            )),
    )
}

/// Voice only. Video tiles of a call would take over the conversation column
/// above this bar, once Mara can show video.
fn call_bar(shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    let room = memo(move || client.call.get());
    show(
        move || room.get().is_some(),
        move |_| {
            let name = memo(move || {
                room.get()
                    .and_then(|r| client.channel(r))
                    .map_or_else(String::new, |c| c.name.to_string())
            });
            let people = memo(move || {
                let room = room.get();
                client
                    .voice
                    .with(|v| room.and_then(|r| v.get(&r)).map_or(0, |u| u.len()))
            });
            column()
                .padding((8.0, 10.0, 8.0, 14.0))
                .gap(6.0)
                .border_top_rx(move || (1.0, look.get().line))
                .fill_with(look, |p| p.wash)
                .role(Role::Group)
                .aria_label("Call")
                .test_id("call-bar")
                .child(
                    column()
                        .child(
                            text("In a call")
                                .font_size(12.0)
                                .font_weight(700)
                                .fg(look, |p| p.accent),
                        )
                        .child(
                            text_rx(move || format!("{} · {} here", name.get(), people.get()))
                                .font_size(11.0)
                                .fg(look, |p| p.soft),
                        ),
                )
                .child(
                    row()
                        .gap(4.0)
                        .child(call_toggle(
                            shell,
                            client.mic_muted,
                            icons::MIC,
                            icons::MIC_OFF,
                            "Mute microphone",
                        ))
                        .child(call_toggle(
                            shell,
                            client.deafened,
                            icons::HEADPHONES,
                            icons::HEADPHONES,
                            "Deafen",
                        ))
                        .child(spacer())
                        .child(common::icon_action(
                            look,
                            icons::PHONE_OFF,
                            "Leave call",
                            move || client.join_voice(None),
                        )),
                )
        },
    )
    .into_element()
}

fn call_toggle(
    shell: Shell,
    on: Signal<bool>,
    idle: &'static str,
    active: &'static str,
    name: &'static str,
) -> Element {
    let look = shell.look;
    row()
        .size(32.0)
        .radius(9.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .role(Role::Switch)
        .aria_label(name)
        .aria_selected_rx(on)
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .bg_rx(move || {
            let p = look.get();
            if on.get() { p.accent } else { p.raised }
        })
        .color_rx(move || {
            let p = look.get();
            if on.get() { p.on_accent } else { p.soft }
        })
        .ring()
        .on_click(move || on.update(|v| *v = !*v))
        .child(dynamic(move |_| {
            icons::glyph(if on.get() { active } else { idle }, 17.0)
        }))
}

/// Shows or hides the member list, remembering the choice on wide windows.
pub fn toggle_members(shell: Shell) {
    let show = !shell.panel.get_untracked();
    shell.panel.set(show);
    if shell.width.get_untracked() >= WIDE {
        shell.client.settings.show_members.set(show);
    }
}
