//! Notification text often comes from other people. One test in its own binary:
//! it points the whole process at a private `dbus-daemon`.

#![cfg(all(unix, not(target_os = "macos")))]

use mara_desktop::{Notification, Notifier, event_channel};
use mara_reactive::Scope;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

#[test]
fn a_nul_in_a_message_does_not_cost_the_connection() {
    let Ok(mut bus) = Command::new("dbus-daemon")
        .args(["--session", "--print-address=1", "--nofork"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        eprintln!("dbus-daemon not available; skipping");
        return;
    };
    let mut address = String::new();
    if let Some(out) = bus.stdout.take() {
        let _ = BufReader::new(out).read_line(&mut address);
    }
    // SAFETY: this binary has one test, so nothing else reads the environment now.
    unsafe {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address.trim());
    }

    let (tx, _rx) = event_channel(Scope::new_root());
    let notifier = Notifier::new("mara-test", "Mara Test", tx).expect("connect to the test bus");
    let show = |body: &str| {
        let shown = notifier.show(&Notification {
            title: "Ada".into(),
            body: body.into(),
            ..Notification::default()
        });
        // No notification service runs on this bus, so the answer is an error
        // from the bus itself as long as the connection lives.
        format!("{:?}", shown.expect_err("there is no notification service"))
    };
    let first = show("hello\0there");
    let second = show("still here?");
    let _ = bus.kill();
    let _ = bus.wait();
    assert!(first.contains("ServiceUnknown"), "{first}");
    assert!(second.contains("ServiceUnknown"), "{second}");
}
