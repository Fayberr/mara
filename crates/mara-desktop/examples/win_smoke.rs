//! Short, self-cleaning OS smoke test for `mara-desktop`.
//!
//! Safety limits:
//! - Toasts are silent and removed immediately.
//! - Registry checks touch only `HKCU\MaraTest`, deleted before exit.
//! - Global shortcut uses `Ctrl+Alt+Shift+F19` and is unregistered right away.

use mara_desktop::{
    GlobalShortcuts, MenuItem, Notification, Notifier, PlatformSupport, RgbaIcon, Shortcut,
    SingleInstance, TrayConfig, TrayIcon, WindowPlacement, clamp_to_monitors, event_channel,
    list_monitors, prevent_display_sleep, system_idle_time,
};
use mara_reactive::{Runtime, Scope};
use mara_types::Color;
use std::time::Duration;

fn main() {
    let support = PlatformSupport::current();
    println!("backend: {}", support.backend);

    let cx = Scope::new_root();

    // 1. Idle time
    match system_idle_time() {
        Ok(d) => println!("idle_time: OK ({} ms)", d.as_millis()),
        Err(e) => println!("idle_time: ERR ({e})"),
    }

    // 2. Display sleep guard
    match prevent_display_sleep("MaraTest", "smoke test") {
        Ok(guard) => {
            std::thread::sleep(Duration::from_millis(100));
            drop(guard);
            println!("prevent_display_sleep: OK");
        }
        Err(e) => println!("prevent_display_sleep: ERR ({e})"),
    }

    // 3. Monitors + clamping
    match list_monitors() {
        Ok(monitors) => {
            let lost = WindowPlacement {
                x: 99999,
                y: 99999,
                width: 800,
                height: 600,
                maximized: false,
            };
            let clamped = clamp_to_monitors(lost, &monitors, 400, 300);
            println!(
                "monitors: OK (count={}, clamped=({}, {}) {}x{})",
                monitors.len(),
                clamped.x,
                clamped.y,
                clamped.width,
                clamped.height
            );
        }
        Err(e) => println!("monitors: ERR ({e})"),
    }

    // 4. Single instance + argument forwarding
    let (arg_tx, arg_rx) = event_channel::<Vec<String>>(cx);
    let id = format!("win-smoke-{}", std::process::id());
    match SingleInstance::acquire(&id, &[], arg_tx.clone()) {
        Ok(Some(first)) => {
            let second = SingleInstance::acquire(&id, &["mara://smoke/ok".into()], arg_tx);
            let mut got = None;
            for _ in 0..40 {
                Runtime::flush();
                if let Some(args) = arg_rx.try_recv() {
                    got = Some(args);
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            println!(
                "single_instance: {} (second_is_none={}, forwarded={got:?})",
                if got.is_some() { "OK" } else { "ERR" },
                matches!(second, Ok(None))
            );
            drop(first);
        }
        other => println!("single_instance: ERR ({other:?})"),
    }

    // 5. Registry checks strictly under HKCU\MaraTest
    #[cfg(windows)]
    {
        use mara_desktop::{autostart, deeplink};
        let exe = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("mara.exe"));
        let dl_ok =
            deeplink::register_scheme_at(r"MaraTest\Classes", "mara-smoke", "MaraTest", &exe);
        let as_set = autostart::set_autostart_at(r"MaraTest\Run", "MaraSmoke", &exe, &[], true);
        let as_get = autostart::is_autostart_enabled_at(r"MaraTest\Run", "MaraSmoke");
        let as_del = autostart::set_autostart_at(r"MaraTest\Run", "MaraSmoke", &exe, &[], false);
        println!(
            "registry_maratest: dl={dl_ok:?} as_set={as_set:?} as_get={as_get:?} as_del={as_del:?}"
        );
    }

    // 6. Tray icon (removed on drop)
    let (tray_tx, _tray_rx) = event_channel(cx);
    match TrayIcon::new(
        TrayConfig {
            id: "mara-smoke".into(),
            title: "MaraTest".into(),
            tooltip: "MaraTest smoke".into(),
            icon: RgbaIcon::solid(16, Color::hex(0x2563eb)),
            overlay_icon: None,
            badge: Some(1),
            menu: vec![
                MenuItem::action("a", "Open"),
                MenuItem::check("c", "Muted", false),
                MenuItem::Separator,
            ],
        },
        tray_tx,
    ) {
        Ok(tray) => {
            let _ = tray.set_tooltip("MaraTest updated");
            std::thread::sleep(Duration::from_millis(200));
            drop(tray);
            println!("tray: OK");
        }
        Err(e) => println!("tray: ERR ({e})"),
    }

    // 7. Global shortcut (obscure combo, unregistered right away; no key pressed so no hook installed)
    let (key_tx, _key_rx) = event_channel(cx);
    match GlobalShortcuts::new(key_tx) {
        Ok(sc) => {
            if let Ok(combo) = Shortcut::parse("Ctrl+Alt+Shift+F19") {
                let reg = sc.register(99, combo, true);
                let unreg = sc.unregister(99);
                println!("global_shortcut: reg={reg:?} unreg={unreg:?}");
            }
        }
        Err(e) => println!("global_shortcut: ERR ({e})"),
    }

    // 8. Silent toast notification, removed immediately
    let (ntx, _nrx) = event_channel(cx);
    match Notifier::new("MaraTest.Smoke", "MaraTest", ntx) {
        Ok(notifier) => {
            let shown = notifier.show(&Notification {
                id: Some("smoke-1".into()),
                group: Some("mara-test".into()),
                title: "MaraTest".into(),
                body: "Silent smoke notification".into(),
                silent: true,
                ..Notification::default()
            });
            match shown {
                Ok(nid) => {
                    let closed = notifier.close(nid);
                    println!("toast: OK (id={nid}, closed={closed:?})");
                }
                Err(e) => println!("toast: ERR ({e})"),
            }
        }
        Err(e) => println!("toast: ERR ({e})"),
    }

    cx.dispose();
}
