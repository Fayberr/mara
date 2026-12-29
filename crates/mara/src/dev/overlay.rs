//! The build error shown over the running window.

use super::{Problem, dev};
use mara_reactive::{Scope, untrack, use_context};
use mara_ui::prelude::*;
use mara_ui::{OverlayExt, OverlayHandle};
use std::cell::Cell;

/// Shows the current problem, if any, over the window that `cx` belongs to.
pub(crate) fn attach(cx: Scope) {
    let problem = dev().problem;
    let open: Cell<Option<OverlayHandle>> = Cell::new(None);
    cx.effect(move || {
        let problem = problem.get();
        untrack(|| {
            if let Some(handle) = open.take() {
                handle.close();
            }
            if let Some(problem) = problem {
                let options = Overlay::at(Point::new(12.0, 12.0))
                    .dismiss_on_outside_press(false)
                    .take_focus(false);
                open.set(Some(cx.overlay(options, move |_| panel(&problem))));
            }
        });
    });
}

fn panel(problem: &Problem) -> Element {
    let close = use_context::<OverlayHandle>();
    let window_size = crate::try_use_window().map(|w| w.size());
    let dismiss = row()
        .test_id("mara-dev-dismiss")
        .role(Role::Button)
        .aria_label("Dismiss error overlay")
        .focusable(true)
        .shrink(0.0)
        .padding((4.0, 10.0))
        .radius(6.0)
        .bg(Color::hex(0x3d1d21))
        .hover(|s| s.bg(Color::hex(0x57262c)))
        .focus_visible(|s| s.border(2.0, Color::hex(0xff9592)))
        .cursor(CursorIcon::Pointer)
        .on_click(move || {
            if let Some(handle) = close {
                handle.close();
            }
        })
        .child(text("Dismiss").font_size(13.0).color(Color::hex(0xffd7d9)));
    let body = column()
        .grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .overflow(Overflow::Scroll)
        .child(
            text(problem.body.clone())
                .font_family("monospace")
                .font_size(13.0)
                .color(Color::hex(0xf5e6e7)),
        );
    let card = column()
        .test_id("mara-dev-error")
        .padding(16.0)
        .gap(10.0)
        .radius(10.0)
        .bg(Color::hex(0x1c1214))
        .border(1.0, Color::hex(0xe5484d))
        .shadow(Shadow::new(0.0, 12.0, 32.0, Color::rgba8(0, 0, 0, 115)))
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(
                    text(problem.title.clone())
                        .grow(1.0)
                        .min_width(0.0)
                        .font_size(15.0)
                        .bold()
                        .color(Color::hex(0xff9592)),
                )
                .child(dismiss),
        )
        .child(body);
    match window_size {
        Some(size) => card
            .width_rx(move || (size.get().width - 24.0).clamp(240.0, 720.0))
            .max_height_rx(move || (size.get().height - 24.0).max(120.0)),
        None => card
            .width(720.0)
            .max_width(pct(100.0))
            .max_height(pct(90.0)),
    }
}
