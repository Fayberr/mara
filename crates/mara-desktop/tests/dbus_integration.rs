//! Integration tests running against an isolated temporary `dbus-daemon`.

#![cfg(all(unix, not(target_os = "macos")))]

use mara_desktop::{
    MenuItem, Notification, Notifier, RgbaIcon, TrayConfig, TrayIcon, event_channel,
};
use mara_reactive::Scope;
use mara_types::Color;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct TestBus {
    child: Child,
    address: String,
}

impl TestBus {
    fn start() -> Option<Self> {
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--print-address=1", "--nofork"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdout = child.stdout.take()?;
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line).ok()?;
        let address = line.trim().to_owned();
        if address.is_empty() {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        Some(Self { child, address })
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn tray_exports_status_notifier_and_menu_on_real_dbus() {
    let Some(bus) = TestBus::start() else {
        eprintln!("dbus-daemon not available; skipping");
        return;
    };
    // SAFETY: unit test binary runs single-threaded for this isolated env test.
    unsafe {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &bus.address);
    }

    let cx = Scope::new_root();
    let (tx, _rx) = event_channel(cx);
    let tray = TrayIcon::new(
        TrayConfig {
            id: "mara-test".into(),
            title: "Mara Test".into(),
            tooltip: "Idle".into(),
            icon: RgbaIcon::solid(16, Color::hex(0x2563eb)),
            overlay_icon: None,
            badge: Some(3),
            menu: vec![
                MenuItem::action("open", "Open"),
                MenuItem::check("mute", "Mute", false),
                MenuItem::Separator,
            ],
        },
        tx,
    )
    .expect("create tray on test dbus");

    // Verify bus name is registered and responds to GetLayout and ToolTip updates.
    tray.set_tooltip("Updated").expect("set_tooltip");
    tray.set_badge(Some(5)).expect("set_badge");

    let service = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let out = Command::new("dbus-send")
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .args([
            "--session",
            "--print-reply",
            &format!("--dest={service}"),
            "/StatusNotifierItem",
            "org.freedesktop.DBus.Properties.Get",
            "string:org.kde.StatusNotifierItem",
            "string:Title",
        ])
        .output()
        .expect("dbus-send Properties.Get");
    assert!(
        out.status.success(),
        "Properties.Get failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Mara Test"), "unexpected reply: {stdout}");

    let menu_out = Command::new("dbus-send")
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .args([
            "--session",
            "--print-reply",
            &format!("--dest={service}"),
            "/MenuBar",
            "com.canonical.dbusmenu.GetLayout",
            "int32:0",
            "int32:-1",
            "array:string:",
        ])
        .output()
        .expect("dbus-send GetLayout");
    assert!(
        menu_out.status.success(),
        "GetLayout failed: {}",
        String::from_utf8_lossy(&menu_out.stderr)
    );
    let menu_stdout = String::from_utf8_lossy(&menu_out.stdout);
    assert!(
        menu_stdout.contains("Open"),
        "missing menu item: {menu_stdout}"
    );
    assert!(
        menu_stdout.contains("separator"),
        "missing separator: {menu_stdout}"
    );

    // Smoke-test notifier connection without a daemon (must fail cleanly, never panic).
    let (ntx, _nrx) = event_channel(cx);
    let notifier = Notifier::new("dev.mara.Test", "Mara Test", ntx).expect("connect notifier");
    assert!(!notifier.supports_inline_reply());
    let res = notifier.show(&Notification {
        title: "Hi".into(),
        silent: true,
        ..Notification::default()
    });
    assert!(res.is_err());

    std::thread::sleep(Duration::from_millis(20));
    drop(tray);
    cx.dispose();
}
