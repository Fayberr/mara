//! Pictures of the app, for looking at. Run with
//! `MARA_SHOTS=/tmp/mara-messenger scripts/cargo test -p mara --example messenger shots -- --ignored`.

use super::harness::{Alder, quiet};
use mara::prelude::*;
use mara_testing::{role_name, test_id};
use std::path::PathBuf;

fn out() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var("MARA_SHOTS").ok()?);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn save(a: &mut Alder, name: &str) {
    if let Some(dir) = out() {
        let path = dir.join(format!("{name}.png"));
        a.app.render().save(&path).expect("saved a picture");
    }
    for line in a.app.diagnostics() {
        println!("diagnostic in {name}: {line}");
    }
}

#[test]
#[ignore = "writes pictures to look at"]
fn shots() {
    for (dark, scale, tag) in [(false, 1.0, "light"), (true, 1.25, "dark-125")] {
        let mut a = Alder::start(1280.0, 820.0, scale, dark, quiet());
        a.pass(600);
        save(&mut a, &format!("01-main-{tag}"));

        a.app.click(role_name(Role::Button, "Search"));
        a.app.type_text("kiln");
        a.app.key("Enter");
        a.pass(500);
        save(&mut a, &format!("02-search-{tag}"));
        a.app.key("Escape");
        a.pass(400);

        a.app.key("Ctrl+K");
        a.pass(300);
        a.app.type_text("gen");
        a.pass(300);
        save(&mut a, &format!("03-switcher-{tag}"));
        a.app.key("Escape");
        a.pass(400);

        a.app.key("Ctrl+,");
        a.pass(400);
        save(&mut a, &format!("04-settings-{tag}"));
        a.app.click(test_id("settings-Keyboard"));
        a.pass(200);
        save(&mut a, &format!("05-keyboard-{tag}"));
        a.app.key("Escape");
        a.pass(400);

        a.client
            .open_thread(crate::server::BIG_CHANNEL, thread_root(&a));
        a.pass(500);
        save(&mut a, &format!("06-thread-{tag}"));
        a.client.thread.set(None);
        a.pass(300);

        a.app.click(role_name(Role::Button, "Emoji"));
        a.pass(400);
        save(&mut a, &format!("07-emoji-{tag}"));
        a.app.key("Escape");
        a.pass(300);

        a.app.click(mara_testing::text_contains("Ada Falk"));
        a.pass(400);
        save(&mut a, &format!("09-profile-{tag}"));
        a.app.key("Escape");
        a.pass(300);

        a.app
            .window_event(mara::types::WindowEvent::HighContrastChanged(true));
        a.pass(300);
        save(&mut a, &format!("11-contrast-{tag}"));
        a.app.key("Ctrl+,");
        a.pass(400);
        a.app.click(test_id("settings-Appearance"));
        a.pass(200);
        save(&mut a, &format!("12-contrast-appearance-{tag}"));
        a.app.key("Escape");
        a.pass(300);
        a.app
            .window_event(mara::types::WindowEvent::HighContrastChanged(false));
        a.pass(300);

        // Menus: the community's, then one's own message.
        a.app.click_at(150.0, 24.0);
        a.pass(400);
        save(&mut a, &format!("13-community-menu-{tag}"));
        a.app.key("Escape");
        a.pass(300);
        a.app.click(test_id("composer"));
        a.app.type_text("The clamps are back on the hook.");
        a.app.key("Enter");
        a.pass(700);
        let own = a
            .client
            .main
            .data
            .with_untracked(|d| d.messages.last().map_or(0, |m| m.seq));
        a.app.right_click(test_id(format!("message-{own}")));
        a.pass(400);
        save(&mut a, &format!("14-message-menu-{tag}"));
        a.app.key("Escape");
        a.pass(300);

        // A channel on its way somewhere else.
        drag_channel(&mut a, &format!("15-drag-{tag}"));

        a.client.go_to(crate::store::Place::Directs);
        a.pass(600);
        save(&mut a, &format!("08-directs-{tag}"));

        a.client.open(a.client.main, crate::server::BIG_CHANNEL);
        a.pass(600);
        a.client.main.reveal(a.client, 150_000);
        a.pass(900);
        save(&mut a, &format!("10-jumped-{tag}"));
    }
}

/// Holds a channel half way between two places, then lets it go back.
fn drag_channel(a: &mut Alder, name: &str) {
    use mara::types::{PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType};
    let channels = a
        .client
        .community(0)
        .map(|c| c.categories[0].channels.clone())
        .unwrap_or_default();
    let middle = |a: &Alder, id: u32| {
        let node = a.app.find(test_id(format!("channel-{id}"))).expect("a row");
        a.app.ui().bounds(node).expect("laid out").center()
    };
    let (from, to) = (middle(a, channels[1]), middle(a, channels[3]));
    let pointer = |a: &mut Alder, kind, at: Point| {
        a.app
            .window_event(mara::types::WindowEvent::Pointer(PointerEvent::new(
                PointerId::MOUSE,
                kind,
                PointerType::Mouse,
                at,
                Default::default(),
            )));
    };
    pointer(a, PointerEventKind::Move, from);
    pointer(a, PointerEventKind::Down(PointerButton::Primary), from);
    let there = Point::new(to.x + 12.0, to.y + 10.0);
    pointer(a, PointerEventKind::Move, Point::new(from.x, from.y + 12.0));
    pointer(a, PointerEventKind::Move, there);
    a.pass(300);
    save(a, name);
    a.app.key("Escape");
    pointer(a, PointerEventKind::Up(PointerButton::Primary), there);
    a.pass(200);
}

fn thread_root(a: &Alder) -> u32 {
    a.client.main.data.with_untracked(|d| {
        d.messages
            .iter()
            .rev()
            .find(|m| m.thread.is_some())
            .map_or(d.messages.last().map_or(0, |m| m.seq), |m| m.seq)
    })
}

#[test]
#[ignore = "writes pictures to look at"]
fn probe_switcher() {
    let mut a = Alder::start(900.0, 700.0, 1.0, false, quiet());
    a.app.key("Ctrl+K");
    a.pass(300);
    a.app.type_text("gen");
    a.pass(300);
    println!(
        "{}",
        a.app
            .tree()
            .lines()
            .filter(|l| l.contains("go-"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    save(&mut a, "99-switcher");
}
