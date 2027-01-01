//! A notification of the system, and the badge on the icon in the taskbar.

use crate::session::*;
use crate::win;
use mara::desktop::{
    Notification, NotificationEvent, Notifier, NotifyAction, ProgressState, Taskbar, event_channel,
};
use mara::prelude::*;
use std::rc::Rc;

pub fn page(cx: Scope, probe: Probe) -> Element {
    for (key, label) in [
        ("show", "Windows accepts the notification"),
        ("click", "The click on the notification arrives here"),
        ("button", "The click on its button arrives here"),
        (
            "badge",
            "Badge and bar on the icon in the taskbar are switched on",
        ),
        ("clear", "Badge and bar are taken away again"),
    ] {
        probe.expect(key, label);
    }
    let window = try_use_window();
    let (tx, rx) = event_channel(cx);
    let ready = match &window {
        Some(_) => win::register_app().and_then(|()| {
            Notifier::new(win::APP_ID, TITLE, tx).map_err(|error| error.to_string())
        }),
        None => Err("no window".into()),
    };
    cx.on_cleanup(win::unregister_app);
    let front = window.clone();
    rx.on_event(cx, move |event| match event {
        NotificationEvent::Clicked { .. } => {
            probe.ok("click", "");
            if let Some(window) = &front {
                window.bring_to_front();
            }
        }
        NotificationEvent::Action { action, .. } => {
            probe.judge("button", action == "hello", format!("button \"{action}\""));
        }
        NotificationEvent::Closed { reason, .. } => probe.event(format!("closed: {reason:?}")),
        other => probe.event(format!("{other:?}")),
    });
    let ready = Rc::new(ready);
    let send = move || {
        let shown = ready.as_ref().as_ref().map_err(Clone::clone).and_then(|n| {
            n.show(&Notification {
                id: Some("check".into()),
                title: "Hello from Mara".into(),
                body: "Please click here, or the button below.".into(),
                actions: vec![NotifyAction::new("hello", "Say hello")],
                silent: true,
                ..Notification::default()
            })
            .map_err(|error| error.to_string())
        });
        match shown {
            Ok(id) => probe.ok("show", format!("number {id}")),
            Err(error) => probe.differs("show", error),
        }
    };
    let badge = move |on: bool| {
        let bar = Taskbar::new("mara-desktop-check.desktop", win::window(TITLE));
        let state = if on {
            ProgressState::Normal
        } else {
            ProgressState::None
        };
        bar.and_then(|bar| {
            bar.set_badge(on.then_some(3))?;
            bar.set_progress(state, if on { 0.5 } else { 0.0 })
        })
    };
    // Nothing stays on the icon.
    cx.on_cleanup(move || {
        let _ = badge(false);
    });
    let set_badge = move |on: bool| {
        let key = if on { "badge" } else { "clear" };
        match badge(on) {
            Ok(()) => probe.ok(key, ""),
            Err(error) => probe.differs(key, error.to_string()),
        }
    };
    line()
        .child(button("Show the notification").primary().on_click(send))
        .child(button("Badge on").on_click(move || set_badge(true)))
        .child(button("Badge off").on_click(move || set_badge(false)))
}
