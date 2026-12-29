//! The narrow column of communities.

use super::common::{count_badge, monogram};
use super::{RAIL, Shell};
use crate::icons::{self, glyph};
use crate::server::Community;
use crate::store::Place;
use crate::theme::Tint;
use mara::prelude::*;
use std::rc::Rc;

pub fn rail(shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    column()
        .width(RAIL)
        .height(pct(100.0))
        // As far from the window as the tiles are from each other.
        .padding_top(4.0)
        .shrink(0.0)
        .align(Align::Stretch)
        .fill_with(look, |p| p.rail)
        .role(Role::Group)
        .aria_label("Communities")
        .child(tile_button(
            shell,
            Place::Directs,
            "Direct messages",
            move |size| {
                row()
                    .size(size)
                    .radius(size * 0.36)
                    .smoothing(1.0)
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .fill_with(look, |p| p.raised)
                    .child(glyph(icons::DIRECT, 20.0))
            },
        ))
        .child(
            row()
                .height(1.0)
                .margin((4.0, 18.0))
                .shrink(0.0)
                // The hairline color is all but the color of the rail.
                .fill_with(look, |p| p.ink.with_alpha(0.16)),
        )
        .child(
            virtual_list(
                client.communities,
                48.0,
                |c: &Rc<Community>| c.id,
                move |_, community| {
                    let c = community.get_untracked();
                    let name = c.name.clone();
                    let (initials, tint) = (c.initials.to_string(), c.tint);
                    tile_button(shell, Place::Community(c.id), &name, move |size| {
                        monogram(look, initials.clone(), tint, size)
                    })
                },
            )
            .grow(1.0)
            .min_height(0.0)
            .scrollbar(false),
        )
}

fn tile_button(
    shell: Shell,
    place: Place,
    name: &str,
    tile: impl Fn(f32) -> Element + 'static,
) -> Element {
    let client = shell.client;
    let look = shell.look;
    let badge = memo(move || client.place_badge(place));
    let here = memo(move || client.place.get() == place);
    let id = match place {
        Place::Directs => "place-directs".to_owned(),
        Place::Community(id) => format!("place-{id}"),
    };
    row()
        .height(48.0)
        .shrink(0.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .role(Role::Button)
        .aria_label_rx({
            let name: SharedStr = name.to_owned().into();
            move || {
                let (unread, mentions) = badge.get();
                match (mentions, unread) {
                    (0, false) => name.to_string(),
                    (0, true) => format!("{name}, unread"),
                    (n, _) => format!("{name}, {n} mentions"),
                }
            }
        })
        .aria_selected_rx(here)
        .test_id(id)
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .fg(look, |p| p.ink)
        .tooltip(mara::widgets::tooltip(name.to_owned()))
        .on_click(move || {
            client.go_to(place);
            if shell.width.get_untracked() < super::NARROW {
                shell.drawer.set(true);
            }
        })
        .focus_visible(move |s| s.bg_rx(look.c(|p| p.hover)))
        .child(
            // A dot for something unread, drawn out into a bar where you are.
            // It stands clear of the window edge, so that neither looks cut off.
            row()
                .absolute()
                .left(3.0)
                .width(6.0)
                .radius(3.0)
                .height_rx(move || {
                    if here.get() {
                        28.0
                    } else if badge.get().0 {
                        6.0
                    } else {
                        0.0
                    }
                })
                .fill_with(look, |p| p.ink)
                .transition(Transition::new([Prop::Height], ms(140), Ease::OUT)),
        )
        .child(tile(40.0))
        .child(show(
            move || badge.get().1 > 0,
            move |_| {
                row()
                    .absolute()
                    .right(6.0)
                    .bottom(1.0)
                    .radius(11.0)
                    .border_width(2.0)
                    .border_color_rx({
                        let c = look.c(|p| p.rail);
                        move || c()
                    })
                    .child(count_badge(look, move || badge.get().1))
            },
        ))
}
