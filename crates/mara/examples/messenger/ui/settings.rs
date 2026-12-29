//! Settings, as pages beside a list of their names.

use super::Shell;
use super::common::{avatar_with_status, icon_action, small_caps};
use crate::icons;
use crate::server::Request;
use crate::theme::{Accent, Density, Tint};
use mara::prelude::*;

pub const PAGES: [&str; 7] = [
    "Profile",
    "Appearance",
    "Chat",
    "Notifications",
    "Keyboard",
    "Connection",
    "About",
];

pub const SHORTCUTS: [(&str, &str); 16] = [
    ("Ctrl K", "Go to a channel or person"),
    ("Ctrl F", "Search messages"),
    ("Ctrl ,", "Open settings"),
    ("Alt Up, Alt Down", "Previous or next channel"),
    ("Alt Shift Up, Down", "Previous or next unread channel"),
    ("Ctrl Alt Up, Down", "Move the focused channel or category"),
    (
        "Ctrl Shift Space",
        "Pick a channel up: arrows, Enter or Escape",
    ),
    ("Escape", "Close what is open, or mark the channel read"),
    ("Up", "Edit your last message (in an empty composer)"),
    ("Enter", "Send"),
    ("Shift Enter", "New line"),
    ("Tab, then Up and Down", "Move through messages"),
    (
        "R, E, T, Delete",
        "Reply, edit, thread or delete the chosen message",
    ),
    ("Shift F10", "Message or channel menu"),
    ("Ctrl C", "Copy the selected text"),
    ("Ctrl Shift M", "Mute your microphone in a call"),
];

pub fn settings(shell: Shell) -> Element {
    let open = shell.settings_open;
    overlay(
        open,
        Overlay::dialog().scrim(Color::rgba8(0, 0, 0, 120)),
        move |_| window(shell),
    )
}

fn window(shell: Shell) -> Element {
    let look = shell.look;
    let page = shell.page;
    let compact = memo(move || shell.width.get() < 640.0);
    let height = memo(move || (shell.height.get() - 32.0).clamp(240.0, 600.0));
    row()
        .width_rx(move || (shell.width.get() - 24.0).min(840.0))
        .height_rx(height)
        .radius(16.0)
        .smoothing(0.8)
        .overflow(Overflow::Hidden)
        .fill_with(look, |p| p.paper)
        .fg(look, |p| p.ink)
        .outline(look, |p| p.line)
        .shadow(Shadow::new(0.0, 24.0, 60.0, Color::rgba8(0, 0, 0, 90)))
        .font_family("Inter Variable, Noto Color Emoji, sans-serif")
        .role(Role::Dialog)
        .aria_label("Settings")
        .test_id("settings")
        .enter(|s| s.opacity(0.0).scale(0.98))
        .exit(|s| s.opacity(0.0))
        .transition(Transition::new(
            [Prop::Opacity, Prop::Transform],
            ms(140),
            Ease::OUT,
        ))
        .child(nav(shell, compact))
        .child(
            column()
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .min_height(0.0)
                .child(
                    row()
                        .padding((14.0, 14.0, 6.0, 24.0))
                        .shrink(0.0)
                        .align(Align::Center)
                        .child(
                            text_rx(move || PAGES[page.get().min(PAGES.len() - 1)])
                                .grow(1.0)
                                .font_size(18.0)
                                .font_weight(700)
                                .letter_spacing(-0.3)
                                .role(Role::Heading),
                        )
                        .child(icon_action(
                            look,
                            icons::CLOSE,
                            "Close settings",
                            move || {
                                shell.settings_open.set(false);
                            },
                        )),
                )
                .child(
                    column()
                        .grow(1.0)
                        .basis(0.0)
                        .min_height(0.0)
                        .overflow_y(Overflow::Scroll)
                        .padding((6.0, 24.0, 24.0, 24.0))
                        .child(dynamic(move |_| match page.get() {
                            0 => profile(shell),
                            1 => appearance(shell),
                            2 => chat(shell),
                            3 => notifications(shell),
                            4 => keyboard(shell),
                            5 => connection(shell),
                            _ => about(shell),
                        })),
                ),
        )
}

fn nav(shell: Shell, compact: Memo<bool>) -> Element {
    let look = shell.look;
    let page = shell.page;
    column()
        .width_rx(move || if compact.get() { 132.0 } else { 188.0 })
        .shrink(0.0)
        .padding((14.0, 8.0))
        .gap(2.0)
        .min_height(0.0)
        .overflow_y(Overflow::Scroll)
        .fill_with(look, |p| p.side)
        .border_right_rx(move || (1.0, look.get().line))
        .role(Role::TabList)
        .child(small_caps(look, "SETTINGS").padding((2.0, 10.0, 8.0, 10.0)))
        .children(PAGES.iter().enumerate().map(move |(i, name)| {
            row()
                .height(32.0)
                .shrink(0.0)
                .padding_x(10.0)
                .align(Align::Center)
                .radius(8.0)
                .smoothing(1.0)
                .role(Role::Tab)
                .aria_selected_rx(move || page.get() == i)
                .test_id(format!("settings-{name}"))
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .bg_rx(move || {
                    if page.get() == i {
                        look.get().wash
                    } else {
                        Color::TRANSPARENT
                    }
                })
                .hover(move |s| s.bg_rx(move || look.get().hover))
                .focus_visible(move |s| s.border(2.0, look.0.with_untracked(|p| p.accent)))
                .on_click(move || page.set(i))
                .map_autofocus(page.get_untracked() == i)
                .child(
                    text(*name)
                        .font_size(13.0)
                        .font_weight_rx(move || if page.get() == i { 650 } else { 500 }),
                )
        }))
}

/// Gives the dialog's first focus to the page that is open.
trait MapAutofocus: Interactive {
    fn map_autofocus(self, on: bool) -> Self {
        if on { self.autofocus() } else { self }
    }
}

impl<T: Interactive> MapAutofocus for T {}

/// A titled row with the control on the right.
fn setting(
    shell: Shell,
    title: &'static str,
    detail: &'static str,
    control: impl IntoElement,
) -> Element {
    let look = shell.look;
    row()
        .padding((10.0, 0.0))
        .gap(16.0)
        .align(Align::Center)
        .border_bottom_rx(move || (1.0, look.get().line))
        .child(
            column()
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .gap(2.0)
                .child(text(title).font_size(13.5).font_weight(600))
                .child(
                    text(detail)
                        .font_size(12.0)
                        .line_height(1.4)
                        .fg(look, |p| p.muted),
                ),
        )
        .child(row().shrink(0.0).child(control))
}

fn profile(shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    let Some(me) = client.me.get_untracked() else {
        return column().child(spinner());
    };
    column()
        .gap(14.0)
        .child(
            row()
                .gap(16.0)
                .align(Align::Center)
                .child(avatar_with_status(client, look, me.id, 64.0, |p| p.paper))
                .child(
                    column()
                        .gap(2.0)
                        .child(text(me.name.to_string()).font_size(18.0).font_weight(700))
                        .child(
                            text(format!("@{}", me.handle))
                                .font_size(12.5)
                                .fg(look, |p| p.muted),
                        ),
                ),
        )
        .child(
            text("Your profile is kept by the community service. This example does not change it.")
                .font_size(12.5)
                .line_height(1.45)
                .fg(look, |p| p.soft),
        )
}

fn appearance(shell: Shell) -> Element {
    let s = shell.client.settings;
    let look = shell.look;
    let theme = signal(usize::from(s.dark.get_untracked()));
    effect(move || s.dark.set(theme.get() == 1));
    let density = signal(usize::from(s.density.get_untracked() == Density::Compact));
    effect(move || {
        s.density.set(if density.get() == 1 {
            Density::Compact
        } else {
            Density::Cozy
        });
    });
    const MOTION: [Option<bool>; 3] = [None, Some(true), Some(false)];
    let motion = signal(
        MOTION
            .iter()
            .position(|&m| m == s.reduce_motion.get_untracked())
            .unwrap_or(0),
    );
    effect(move || {
        s.reduce_motion
            .set(MOTION[motion.get().min(MOTION.len() - 1)]);
    });
    const ZOOMS: [f32; 5] = [0.9, 1.0, 1.1, 1.25, 1.5];
    let zoom = signal(
        ZOOMS
            .iter()
            .position(|&z| z == s.zoom.get_untracked())
            .unwrap_or(1),
    );
    effect(move || s.zoom.set(ZOOMS[zoom.get().min(ZOOMS.len() - 1)]));
    column()
        .child(setting(
            shell,
            "Theme",
            "Warm paper by day, warm charcoal by night.",
            segmented(theme, ["Light", "Dark"]),
        ))
        .child(setting(
            shell,
            "Accent color",
            "Used for links, mentions, buttons and the marker of where you are.",
            row()
                .gap(8.0)
                .role(Role::RadioGroup)
                .children(Accent::ALL.iter().map(move |&accent| swatch(shell, accent))),
        ))
        .child(setting(
            shell,
            "Message density",
            "Compact fits more on screen with smaller avatars and text.",
            segmented(density, ["Cozy", "Compact"]),
        ))
        .child(setting(
            shell,
            "Zoom",
            "Makes everything larger or smaller, text included.",
            segmented(zoom, ["90%", "100%", "110%", "125%", "150%"]),
        ))
        .child(setting(
            shell,
            "Reduce motion",
            "Stops moving effects. System follows your computer's setting.",
            segmented(motion, ["System", "On", "Off"]),
        ))
        .child(
            text("Changes apply at once, in every window.")
                .padding_top(12.0)
                .font_size(12.0)
                .fg(look, |p| p.muted),
        )
}

fn swatch(shell: Shell, accent: Accent) -> Element {
    let s = shell.client.settings;
    let look = shell.look;
    row()
        .size(28.0)
        .radius(14.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .role(Role::Radio)
        .aria_label(accent.name())
        .aria_selected_rx(move || s.accent.get() == accent)
        .test_id(format!("accent-{}", accent.name()))
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .border_width(2.0)
        .border_color_rx(move || {
            if s.accent.get() == accent {
                look.get().ink
            } else {
                Color::TRANSPARENT
            }
        })
        .ring()
        .on_click(move || s.accent.set(accent))
        .child(row().size(20.0).radius(10.0).bg_rx(move || {
            let (light, dark) = accent.colors();
            if look.get().dark { dark } else { light }
        }))
}

fn chat(shell: Shell) -> Element {
    let s = shell.client.settings;
    column()
        .child(setting(
            shell,
            "24 hour clock",
            "Show 17:30 instead of 5:30 PM.",
            switch(s.use_24h),
        ))
        .child(setting(
            shell,
            "Member list",
            "Keep the list of people open beside the conversation.",
            switch(s.show_members),
        ))
}

fn notifications(shell: Shell) -> Element {
    let s = shell.client.settings;
    let client = shell.client;
    let level = signal(usize::from(!s.mention_only.get_untracked()));
    effect(move || s.mention_only.set(level.get() == 0));
    column()
        .child(setting(
            shell,
            "Desktop notifications",
            "Shown by your system while the window is in the background.",
            switch(s.desktop_notices),
        ))
        .child(setting(
            shell,
            "Messages inside the app",
            "A small card in the corner for new mentions elsewhere.",
            switch(s.in_app_notices),
        ))
        .child(setting(
            shell,
            "Notify me about",
            "Direct messages always count.",
            segmented(level, ["Mentions", "Everything"]),
        ))
        .child(
            row()
                .padding_top(14.0)
                .child(button("Send a test notification").on_click(move || {
                    client.notice.set(Some(crate::store::Notice {
                        channel: client.main.channel.get_untracked(),
                        seq: 0,
                        title: "Test notification".into(),
                        body: "Notifications are working.".into(),
                    }));
                })),
        )
}

fn keyboard(shell: Shell) -> Element {
    let look = shell.look;
    column().children(SHORTCUTS.iter().map(move |(keys, what)| {
        row()
            .padding((7.0, 0.0))
            .gap(16.0)
            .align(Align::Center)
            .border_bottom_rx(move || (1.0, look.get().line))
            .child(
                text(*what)
                    .grow(1.0)
                    .basis(0.0)
                    .min_width(0.0)
                    .font_size(13.0),
            )
            .child(kbd(*keys))
    }))
}

fn connection(shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    let unplugged = signal(!client.connected.get_untracked());
    column()
        .child(setting(
            shell,
            "Work offline",
            "Pretends the network is gone, to see how messages wait and retry.",
            switch(unplugged).on_change(move |on| client.send(Request::Unplug(on))),
        ))
        .child(
            text_rx(move || {
                if client.connected.get() {
                    "Connected to the community service."
                } else {
                    "Not connected."
                }
            })
            .padding_top(12.0)
            .font_size(12.5)
            .fg(look, |p| p.soft),
        )
}

fn about(shell: Shell) -> Element {
    let look = shell.look;
    column()
        .gap(8.0)
        .child(text("Alder").font_size(15.0).font_weight(700))
        .child(
            text("An example messenger for the Mara GUI framework. The community service is made up and runs inside the app.")
                .font_size(12.5)
                .line_height(1.5)
                .fg(look, |p| p.soft),
        )
        .child(
            text("Fonts: Inter, JetBrains Mono and Noto Color Emoji, under the SIL Open Font License.")
                .font_size(12.0)
                .line_height(1.5)
                .fg(look, |p| p.muted),
        )
}
