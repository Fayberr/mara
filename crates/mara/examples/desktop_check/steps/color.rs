//! Picking a color from the screen, with known colors to pick.

use crate::session::*;
use mara::prelude::*;

const KNOWN: [(&str, u32); 6] = [
    ("Red", 0xd03a2b),
    ("Orange", 0xee9b16),
    ("Green", 0x2f9d62),
    ("Blue", 0x2a6fd6),
    ("Violet", 0x7c4bc4),
    ("Gray", 0x80858c),
];

struct Way {
    key: &'static str,
    button: &'static str,
    label: &'static str,
    /// Ends without a color.
    cancels: bool,
    /// Only with a second screen.
    other: bool,
}

const WAYS: [Way; 5] = [
    Way {
        key: "mouse",
        button: "Pick with a click",
        label: "A click takes the color under the pointer",
        cancels: false,
        other: false,
    },
    Way {
        key: "keys",
        button: "Pick with arrow keys and Enter",
        label: "The arrow keys move the pointer, and Enter takes the color",
        cancels: false,
        other: false,
    },
    Way {
        key: "escape",
        button: "Cancel with Esc",
        label: "Esc ends it without a color",
        cancels: true,
        other: false,
    },
    Way {
        key: "right",
        button: "Cancel with the right button",
        label: "The right mouse button ends it without a color",
        cancels: true,
        other: false,
    },
    Way {
        key: "other",
        button: "Pick on the second screen",
        label: "On the second screen too (pull this window there first)",
        cancels: false,
        other: true,
    },
];

fn rgb(color: Color) -> [i32; 3] {
    [color.r, color.g, color.b].map(|v| (v * 255.0).round() as i32)
}

fn hex(color: Color) -> String {
    let [r, g, b] = rgb(color);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The known color nearest to this one, and how far away it is in its worst part.
pub fn nearest(color: Color) -> (&'static str, i32) {
    let far = |known: u32| {
        let parts = rgb(Color::hex(known)).into_iter().zip(rgb(color));
        parts.map(|(a, b)| (a - b).abs()).max().unwrap_or(255)
    };
    let all = KNOWN.iter().map(|&(name, known)| (name, far(known)));
    all.min_by_key(|(_, far)| *far).unwrap_or(("none", 255))
}

pub fn page(cx: Scope, probe: Probe) -> Element {
    let several = move || probe.session.screens.with(|s| s.len() > 1);
    let busy = cx.signal(false);
    let taken = cx.signal(None::<Color>);
    let away = std::rc::Rc::new(std::cell::RefCell::new(super::window::other_screen()));
    let start = move |way: &'static Way| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        let away = away.clone();
        cx.spawn(async move {
            let picked = mara::pick_screen_color().await;
            busy.set(false);
            if way.other && away.borrow_mut()().is_none() {
                probe.event("the second screen was asked for, but the window had not moved");
            }
            let scale = here().map_or(String::new(), |p| format!(" at {:.0} %", p.scale * 100.0));
            match (picked, way.cancels) {
                (None, true) => probe.ok(way.key, "no color"),
                (Some(color), true) => {
                    probe.differs(way.key, format!("it still took {}", hex(color)));
                }
                (Some(color), false) => {
                    taken.set(Some(color));
                    let (name, far) = nearest(color);
                    let text = format!("{}{scale}", hex(color));
                    match far {
                        0 => probe.ok(way.key, format!("{text}, {name}")),
                        _ => probe.differs(
                            way.key,
                            format!("{text}, the nearest field {name} is {far} of 255 away"),
                        ),
                    }
                }
                // Changed his mind, or it did not start: the event tells them apart.
                (None, false) => probe.event(format!("{}: no color came back", way.key)),
            }
        });
    };
    for way in WAYS.iter().filter(|w| !w.other) {
        probe.expect(way.key, way.label);
    }
    cx.effect(move || {
        if several() {
            let other = &WAYS[4];
            untrack(|| probe.expect(other.key, other.label));
        }
    });
    let buttons = WAYS.iter().map(|way| {
        let start = start.clone();
        show(
            move || !way.other || several(),
            move |_| {
                let start = start.clone();
                button(way.button)
                    .disabled_rx(busy)
                    .on_click(move || start(way))
            },
        )
    });
    let field = |(name, color): (&'static str, u32)| {
        column()
            .gap(6.0)
            .align(Align::Center)
            .child(row().width(92.0).height(64.0).bg(Color::hex(color)))
            .child(hint(name))
    };
    let edge = tone(|p| p.border_control);
    column().gap(14.0).child(line().children(buttons)).child(
        panel()
            .child(line().gap(14.0).children(KNOWN.into_iter().map(field)))
            .child(
                line()
                    .child(
                        row()
                            .size(32.0)
                            .radius(6.0)
                            .border_rx(move || (1.0, edge()))
                            .bg_rx(move || taken.get().unwrap_or(Color::TRANSPARENT)),
                    )
                    .child(hint_rx(move || match taken.get() {
                        Some(color) => format!("You picked {}", hex(color)),
                        None => "Nothing picked yet".into(),
                    })),
            ),
    )
}
