use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use mara::desktop::{
    EventTx, MenuItem, Notification, NotificationEvent, Notifier, RgbaIcon, TrayConfig, TrayEvent,
    TrayIcon, event_channel,
};
use mara::prelude::*;

#[derive(Clone)]
pub(super) struct Integration {
    tray: Rc<RefCell<Option<TrayIcon>>>,
    notifier: Rc<RefCell<Option<Notifier>>>,
    tray_events: EventTx<TrayEvent>,
    notify_events: EventTx<NotificationEvent>,
    tray_visible: Signal<bool>,
    notice: Rc<Cell<Option<u32>>>,
    notice_visible: Signal<bool>,
    toasts: Toasts,
}

impl Integration {
    pub(super) fn new(cx: Scope, toasts: Toasts) -> Self {
        let (tray_events, tray_rx) = event_channel(cx);
        let (notify_events, notify_rx) = event_channel(cx);
        let this = Self {
            tray: Rc::new(RefCell::new(None)),
            notifier: Rc::new(RefCell::new(None)),
            tray_events,
            notify_events,
            tray_visible: cx.signal(false),
            notice: Rc::new(Cell::new(None)),
            notice_visible: cx.signal(false),
            toasts,
        };
        let tray = this.clone();
        tray_rx.on_event(cx, move |event| match event {
            TrayEvent::MenuClick(id) if id == "remove" => tray.remove_tray(),
            TrayEvent::Click | TrayEvent::DoubleClick => {
                toasts.show(toast("Workshop tray icon"));
            }
            _ => {}
        });
        let active = this.notice.clone();
        let notice_visible = this.notice_visible;
        notify_rx.on_event(cx, move |event| {
            if let NotificationEvent::Closed { id, .. } = event
                && active.get() == Some(id)
            {
                active.set(None);
                notice_visible.set(false);
            }
        });
        let cleanup = this.clone();
        cx.on_cleanup(move || {
            cleanup.remove_tray();
            cleanup.dismiss();
        });
        this
    }

    fn remove_tray(&self) {
        self.tray.borrow_mut().take();
        self.tray_visible.set(false);
    }

    fn toggle_tray(&self) {
        if mara::try_use_window().is_none() {
            self.toasts.show(toast("Desktop window required"));
            return;
        }
        if self.tray_visible.get_untracked() {
            self.remove_tray();
            return;
        }
        let config = TrayConfig {
            id: "mara-workshop".into(),
            title: "Mara Workshop".into(),
            tooltip: "Mara Workshop".into(),
            icon: RgbaIcon::solid(32, Color::hex(0x278265)),
            overlay_icon: None,
            badge: None,
            menu: vec![MenuItem::action("remove", "Remove Workshop icon")],
        };
        match TrayIcon::new(config, self.tray_events.clone()) {
            Ok(icon) => {
                self.tray.replace(Some(icon));
                self.tray_visible.set(true);
            }
            Err(error) => {
                self.error("Tray unavailable", error);
            }
        }
    }

    fn send(&self) {
        if mara::try_use_window().is_none() {
            self.toasts.show(toast("Desktop window required"));
            return;
        }
        if self.notifier.borrow().is_none() {
            match Notifier::new(
                "dev.mara.Workshop",
                "Mara Workshop",
                self.notify_events.clone(),
            ) {
                Ok(notifier) => {
                    self.notifier.replace(Some(notifier));
                }
                Err(error) => {
                    self.error("Notifications unavailable", error);
                    return;
                }
            }
        }
        let notice = Notification {
            id: Some("station-check".into()),
            title: "Station check complete".into(),
            body: "All four stations are reporting.".into(),
            silent: true,
            ..Notification::default()
        };
        if let Some(notifier) = self.notifier.borrow().as_ref() {
            match notifier.show(&notice) {
                Ok(id) => {
                    self.notice.set(Some(id));
                    self.notice_visible.set(true);
                }
                Err(error) => {
                    self.error("Notification unavailable", error);
                }
            }
        }
    }

    fn dismiss(&self) {
        if let Some(id) = self.notice.get()
            && let Some(notifier) = self.notifier.borrow().as_ref()
        {
            if let Err(error) = notifier.close(id) {
                self.error("Could not dismiss notification", error);
            }
            self.notice.set(None);
            self.notice_visible.set(false);
        }
    }

    fn error(&self, title: &'static str, error: impl std::fmt::Display) {
        self.toasts
            .show(toast(title).description(error.to_string()).danger());
    }

    pub(super) fn tray_button(&self) -> Element {
        let app = self.clone();
        dynamic(move |_| {
            let app = app.clone();
            button(if app.tray_visible.get() {
                "Remove tray icon"
            } else {
                "Show tray icon"
            })
            .align_self(Align::Start)
            .on_click(move || app.toggle_tray())
        })
    }

    pub(super) fn notification_buttons(&self) -> Element {
        let send = self.clone();
        let dismiss = self.clone();
        let notice_visible = self.notice_visible;
        row()
            .gap(6.0)
            .wrap(true)
            .child(button("Send").on_click(move || send.send()))
            .child(
                button("Dismiss")
                    .ghost()
                    .disabled_rx(move || !notice_visible.get())
                    .on_click(move || dismiss.dismiss()),
            )
    }
}
