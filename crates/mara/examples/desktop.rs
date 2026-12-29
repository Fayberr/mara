//! Desktop integration example showing tray, notifications, shortcuts,
//! single instance, idle time, sleep guard, and monitor-safe window placement.
//!
//! Run with: `scripts/cargo run -p mara --features desktop --example desktop`

use mara::desktop::{
    GlobalShortcuts, MenuItem, Notification, Notifier, PlatformSupport, ProgressState, RgbaIcon,
    Shortcut, SingleInstance, SleepGuard, Taskbar, TrayConfig, TrayEvent, TrayIcon,
    clamp_to_monitors, event_channel, list_monitors, load_placement, prevent_display_sleep,
    save_placement, system_idle_time,
};
use mara::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn app(cx: Scope) -> impl IntoElement {
    let support = PlatformSupport::current();
    let log = cx.signal(String::from("Desktop integration ready."));
    let badge_count = cx.signal(0u32);
    let stay_awake = cx.signal(false);
    let sleep_guard: Rc<RefCell<Option<SleepGuard>>> = Rc::new(RefCell::new(None));

    let (tray_tx, tray_rx) = event_channel::<TrayEvent>(cx);
    let (notify_tx, notify_rx) = event_channel(cx);
    let (key_tx, key_rx) = event_channel(cx);
    let (arg_tx, arg_rx) = event_channel::<Vec<String>>(cx);

    let args: Vec<String> = std::env::args().skip(1).collect();
    let instance = SingleInstance::acquire("dev.mara.desktop-demo", &args, arg_tx)
        .ok()
        .flatten();
    if instance.is_none() {
        log.set("Another instance is running; arguments forwarded.".into());
    }
    let _instance_keep = Rc::new(instance);
    arg_rx.on_event(cx, move |received| {
        log.set(format!("Second instance args: {}", received.join(" ")));
    });

    let tray_icon = Rc::new(
        TrayIcon::new(
            TrayConfig {
                id: "mara-desktop-demo".into(),
                title: "Mara Desktop".into(),
                tooltip: "Mara Desktop Demo".into(),
                icon: RgbaIcon::solid(32, Color::hex(0x2563eb)),
                overlay_icon: None,
                badge: None,
                menu: vec![
                    MenuItem::action("ping", "Send silent notification"),
                    MenuItem::check("awake", "Keep display awake", false),
                    MenuItem::Separator,
                    MenuItem::action("clear", "Clear badge"),
                ],
            },
            tray_tx,
        )
        .ok(),
    );

    let notifier = Rc::new(Notifier::new("dev.mara.DesktopDemo", "Mara Desktop", notify_tx).ok());
    let shortcuts = Rc::new(GlobalShortcuts::new(key_tx).ok());
    if let Some(sc) = shortcuts.as_ref()
        && let Ok(ptt) = Shortcut::parse("Ctrl+Alt+Shift+F19")
    {
        let _ = sc.register(1, ptt, true);
    }

    let notify_ref = notifier.clone();
    tray_rx.on_event(cx, move |ev| match ev {
        TrayEvent::Click => {
            log.set("Tray clicked.".into());
        }
        TrayEvent::DoubleClick => {
            log.set("Tray double-clicked.".into());
        }
        TrayEvent::MenuClick(id) if id == "clear" => {
            badge_count.set(0);
            log.set("Badge cleared from tray menu.".into());
        }
        TrayEvent::MenuClick(id) if id == "ping" => {
            if let Some(n) = notify_ref.as_ref() {
                let _ = n.show(&Notification {
                    id: Some("demo".into()),
                    group: Some("mara-demo".into()),
                    title: "Mara Desktop".into(),
                    body: "Triggered from tray menu.".into(),
                    silent: true,
                    reply_placeholder: Some("Reply...".into()),
                    ..Notification::default()
                });
            }
            log.set("Notification sent from tray.".into());
        }
        TrayEvent::MenuToggle { id, checked } if id == "awake" => {
            stay_awake.set(checked);
            log.set(format!("Keep awake toggled: {checked}"));
        }
        _ => {}
    });

    notify_rx.on_event(cx, move |ev| {
        log.set(format!("Notification event: {ev:?}"));
    });
    key_rx.on_event(cx, move |ev| {
        log.set(format!("Shortcut #{} pressed={}", ev.id, ev.pressed));
    });

    let guard_slot = sleep_guard.clone();
    cx.effect(move || {
        let on = stay_awake.get();
        let mut slot = guard_slot.borrow_mut();
        if on && slot.is_none() {
            match prevent_display_sleep("Mara Desktop", "Demo active") {
                Ok(g) => *slot = Some(g),
                Err(e) => {
                    log.set(format!("Sleep guard failed: {e}"));
                }
            }
        } else if !on {
            slot.take();
        }
    });

    let taskbar = Rc::new(Taskbar::new("mara-desktop-demo.desktop", None).ok());
    let tray_badge = tray_icon.clone();
    let tb_badge = taskbar.clone();
    cx.effect(move || {
        let count = badge_count.get();
        let opt = (count > 0).then_some(count);
        if let Some(t) = tray_badge.as_ref() {
            let _ = t.set_badge(opt);
        }
        if let Some(tb) = tb_badge.as_ref() {
            let _ = tb.set_badge(opt);
            let state = if count > 0 {
                ProgressState::Normal
            } else {
                ProgressState::None
            };
            let _ = tb.set_progress(state, (count as f32 / 10.0).min(1.0));
        }
    });

    let notifier_btn = notifier.clone();
    let placement_path = PathBuf::from("mara-desktop-window.json");
    let theme = cx.signal(Theme::light());
    themed(theme, move |_| {
        let notifier_btn = notifier_btn.clone();
        let placement_path = placement_path.clone();
        column()
            .padding(24.0)
            .gap(12.0)
            .child(text("Mara Desktop Demo").bold().font_size(20.0))
            .child(text(format!("Backend: {}", support.backend)))
            .child(text(format!("Tray: {}", support.tray)))
            .child(text(format!("Notifications: {}", support.notifications)))
            .child(text(format!("Shortcuts: {}", support.global_shortcuts)))
            .child(text_rx(log))
            .child(
                row()
                    .gap(8.0)
                    .child(button("Unread +1").primary().on_click(move || {
                        badge_count.update(|n| *n += 1);
                    }))
                    .child(button("Clear badge").on_click(move || {
                        badge_count.set(0);
                    }))
                    .child(button("Notify (silent)").on_click(move || {
                        if let Some(n) = notifier_btn.as_ref() {
                            match n.show(&Notification {
                                id: Some("demo".into()),
                                group: Some("mara-demo".into()),
                                title: "Mara Desktop".into(),
                                body: "Silent demo notification.".into(),
                                silent: true,
                                ..Notification::default()
                            }) {
                                Ok(id) => {
                                    log.set(format!("Shown notification #{id}"));
                                }
                                Err(e) => {
                                    log.set(format!("Notify failed: {e}"));
                                }
                            }
                        } else {
                            log.set("Notification daemon unavailable.".into());
                        }
                    })),
            )
            .child(
                row()
                    .gap(8.0)
                    .align(Align::Center)
                    .child(switch(stay_awake).label("Prevent display sleep"))
                    .child(
                        button("Check idle time").on_click(move || match system_idle_time() {
                            Ok(d) => log.set(format!("Idle for {:.1}s", d.as_secs_f32())),
                            Err(e) => log.set(format!("Idle check failed: {e}")),
                        }),
                    )
                    .child(button("Save placement").on_click(move || {
                        if let Ok(monitors) = list_monitors() {
                            let loaded = load_placement(&placement_path).ok().flatten();
                            let base = loaded.unwrap_or(mara::desktop::WindowPlacement {
                                x: 100,
                                y: 100,
                                width: 640,
                                height: 480,
                                maximized: false,
                            });
                            let clamped = clamp_to_monitors(base, &monitors, 400, 300);
                            match save_placement(&placement_path, &clamped) {
                                Ok(()) => {
                                    log.set(format!(
                                        "Saved placement ({}, {}) {}x{}",
                                        clamped.x, clamped.y, clamped.width, clamped.height
                                    ));
                                }
                                Err(e) => {
                                    log.set(format!("Save failed: {e}"));
                                }
                            }
                        } else {
                            log.set("Monitor list unavailable.".into());
                        }
                    })),
            )
    })
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Mara Desktop").size(680.0, 420.0), app)
        .run()
}
