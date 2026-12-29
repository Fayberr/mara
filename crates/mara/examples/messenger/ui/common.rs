//! Small pieces used all over: avatars, icon buttons, badges and clocks.

use crate::icons::glyph;
use crate::server::{Status, UserId};
use crate::store::Client;
use crate::theme::{Look, Pal, Tint};
use mara::prelude::*;

pub const TINTS: [(u32, u32); 8] = [
    (0xf0d2c4, 0x5a3b30),
    (0xd3e2c8, 0x3a4a31),
    (0xcbdcef, 0x2f4260),
    (0xe4d3ea, 0x4a3553),
    (0xf0e2b8, 0x514520),
    (0xc7e3de, 0x274a47),
    (0xf1ccd6, 0x573542),
    (0xd9d5cc, 0x45423b),
];

pub fn tint(look: Look, index: u8) -> impl Fn() -> Color + Clone + 'static {
    move || {
        let (light, dark) = TINTS[usize::from(index) % TINTS.len()];
        Color::hex(if look.get().dark { dark } else { light })
    }
}

pub fn initials(name: &str) -> String {
    name.split([' ', ','])
        .filter_map(|w| w.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// A squircle with a person's initials. Every corner in the app is this shape.
pub fn monogram(look: Look, text_value: String, tint_index: u8, size: f32) -> Element {
    let color = tint(look, tint_index);
    row()
        .size(size)
        .shrink(0.0)
        .radius(size * 0.36)
        .smoothing(1.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .unselectable()
        .bg_rx(color)
        .child(
            text(text_value)
                .font_size((size * 0.36).max(9.0))
                .font_weight(650)
                .line_height(1.0)
                .fg(look, |p| p.ink),
        )
}

/// A person's avatar.
pub fn avatar(client: Client, look: Look, id: UserId, size: f32) -> Element {
    let (name, tint_index) = client
        .user(id)
        .map_or_else(|| ("?".into(), 7), |u| (u.name.clone(), u.tint));
    monogram(look, initials(&name), tint_index, size).aria_label(name.to_string())
}

pub fn status_color(p: &Pal, status: Status) -> Color {
    match status {
        Status::Online => p.ok,
        Status::Away => p.warn,
        Status::Busy => p.danger,
        Status::Offline => p.edge,
    }
}

pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Online => "Online",
        Status::Away => "Away",
        Status::Busy => "Do not disturb",
        Status::Offline => "Offline",
    }
}

/// An avatar with the person's presence in the corner.
pub fn avatar_with_status(
    client: Client,
    look: Look,
    id: UserId,
    size: f32,
    behind: fn(&Pal) -> Color,
) -> Element {
    let dot = (size * 0.3).round().max(9.0);
    stack()
        .size(size)
        .shrink(0.0)
        .child(avatar(client, look, id, size))
        .child(
            row()
                .absolute()
                .right(-2.0)
                .bottom(-2.0)
                .size(dot + 2.0)
                .radius((dot + 2.0) / 2.0)
                .border_width(2.0)
                .border_color_rx({
                    let color = look.c(behind);
                    move || color()
                })
                .bg_rx(move || {
                    let status = client.status(id);
                    status_color(&look.get(), status)
                }),
        )
}

/// A square button with an icon and a name for people who cannot see it.
pub fn icon_action(
    look: Look,
    data: &'static str,
    name: &'static str,
    run: impl FnMut() + 'static,
) -> Element {
    row()
        .size(32.0)
        .shrink(0.0)
        .radius(9.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .role(Role::Button)
        .aria_label(name)
        .test_id(name)
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .fg(look, |p| p.soft)
        .highlights(look)
        .on_click(run)
        .tooltip(mara::widgets::tooltip(name))
        .child(glyph(data, 18.0))
}

/// The red count next to a channel or community.
pub fn count_badge(look: Look, count: impl Fn() -> u32 + 'static) -> Element {
    row()
        .height(18.0)
        .min_width(18.0)
        .padding_x(5.0)
        .shrink(0.0)
        .radius(9.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .fill_with(look, |p| p.accent)
        .fg(look, |p| p.on_accent)
        .unselectable()
        .child(
            text_rx(move || {
                let n = count();
                if n > 99 {
                    "99+".to_owned()
                } else {
                    n.to_string()
                }
            })
            .font_size(10.5)
            .font_weight(700)
            .line_height(1.0)
            .tabular_nums(true),
        )
}

pub fn small_caps(look: Look, label: impl Into<SharedStr>) -> Element {
    text(label)
        .font_size(10.5)
        .font_weight(700)
        .letter_spacing(0.9)
        .fg(look, |p| p.muted)
}

/// `09:41` or `9:41 AM`.
pub fn clock(minute: u32, hours24: bool) -> String {
    let (h, m) = (minute / 60 % 24, minute % 60);
    if hours24 {
        format!("{h:02}:{m:02}")
    } else {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{h12}:{m:02} {}", if h < 12 { "AM" } else { "PM" })
    }
}

/// The calendar day of a day number counted from the world's first day.
pub fn date(day: u32) -> String {
    const MONTHS: [(&str, u32); 12] = [
        ("January", 31),
        ("February", 28),
        ("March", 31),
        ("April", 30),
        ("May", 31),
        ("June", 30),
        ("July", 31),
        ("August", 31),
        ("September", 30),
        ("October", 31),
        ("November", 30),
        ("December", 31),
    ];
    const DAYS: [&str; 7] = [
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
    ];
    let weekday = DAYS[day as usize % 7];
    let year = 2025 + day / 365;
    let mut rest = day % 365;
    for (name, length) in MONTHS {
        if rest < length {
            return format!("{weekday}, {} {name} {year}", rest + 1);
        }
        rest -= length;
    }
    format!("{weekday}, {year}")
}

pub fn file_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
