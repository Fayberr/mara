//! Timings for a small form. Not a pass or fail check, so ignored by default:
//!
//! `scripts/cargo test --release -p mara-widgets --test perf -- --ignored --nocapture`

mod common;

use common::*;
use mara_testing::{Damage, Role, TestApp, role};
use mara_ui::{Interactive, Styled, column, row};
use mara_widgets::{
    button, checkbox, dialog, menu, menu_item, select, slider, switch, text_area, text_input,
};
use std::time::Instant;

fn form() -> Mounted<()> {
    mount_with(
        TestApp::builder().size(480.0, 420.0).verify_damage(false),
        |cx| {
            let name = cx.signal(String::from("Ada Lovelace"));
            let notes = cx.signal("A few words of notes that wrap onto two lines. ".repeat(2));
            let on = cx.signal(true);
            let level = cx.signal(0.4);
            let view = column()
                .gap(12.0)
                .width(400.0)
                .child(text_input(name))
                .child(text_area(notes))
                .child(checkbox(on).label("Email updates"))
                .child(switch(on).label("Wi-Fi"))
                .child(slider(level))
                .child(
                    row()
                        .gap(8.0)
                        .child(button("Save").primary())
                        .child(button("Cancel")),
                );
            ((), view)
        },
    )
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn area(damage: &Damage) -> String {
    match damage {
        Damage::None => "nothing".into(),
        Damage::Full => "the whole window".into(),
        Damage::Rects(rects) => {
            let pixels: i64 = rects
                .iter()
                .map(|r| i64::from(r.width) * i64::from(r.height))
                .sum();
            format!("{} rect(s), {pixels} px", rects.len())
        }
    }
}

#[test]
#[ignore = "timings, run by hand"]
fn timings() {
    let mounts = (0..15)
        .map(|_| {
            let start = Instant::now();
            drop(form());
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    println!("mount, first frame and render: {:.2} ms", median(mounts));

    let mut m = form();
    let field = m.app.find_all(role(Role::TextInput))[0];
    let b = m.app.ui().bounds(field).expect("laid out");
    m.app.click_at(b.right() - 6.0, b.center().y);
    settle(&mut m.app);
    let keys = (0..101)
        .map(|i| {
            let start = Instant::now();
            m.app.type_text(if i % 8 == 7 { " " } else { "a" });
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    println!("one typed character, to pixels: {:.2} ms", median(keys));
    println!("  repaints {}", area(m.app.last_damage()));

    settle(&mut m.app);
    m.app.key("End");
    m.app.advance(20);
    let blinks = (0..15)
        .map(|_| {
            let start = Instant::now();
            m.app.advance(530);
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    println!("one caret blink: {:.2} ms", median(blinks));
    println!("  repaints {}", area(m.app.last_damage()));
}

#[test]
#[ignore = "timings, run by hand"]
fn long_text() {
    let mut m = mount_with(
        TestApp::builder().size(480.0, 420.0).verify_damage(false),
        |cx| {
            let notes = cx.signal("A line of notes in a long document.\n".repeat(300));
            ((), column().width(400.0).child(text_area(notes).rows(3, 8)))
        },
    );
    let field = m.app.find(role(Role::TextInput)).expect("field");
    let b = m.app.ui().bounds(field).expect("laid out");
    m.app.click_at(b.center().x, b.center().y);
    settle(&mut m.app);
    let keys = (0..41)
        .map(|_| {
            let start = Instant::now();
            m.app.type_text("a");
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    println!("one character in 300 lines: {:.2} ms", median(keys));
    println!("  repaints {}", area(m.app.last_damage()));
}

/// Time from the key that opens an overlay to the finished pixels. Motion is
/// reduced, or the first frame would still be transparent.
fn opening(app: &mut TestApp, key: &str, what: Role) -> f64 {
    let times = (0..15)
        .map(|_| {
            let start = Instant::now();
            app.key(key);
            let took = start.elapsed().as_secs_f64() * 1e3;
            assert!(app.find(role(what)).is_some(), "it opened");
            app.key("Escape");
            settle(app);
            took
        })
        .collect();
    median(times)
}

#[test]
#[ignore = "timings, run by hand"]
fn overlays() {
    let screen = |build: fn(mara_reactive::Scope) -> mara_ui::Element| {
        let mut m = mount_with(
            TestApp::builder()
                .size(800.0, 600.0)
                .verify_damage(false)
                .reduced_motion(true),
            move |cx| ((), build(cx)),
        );
        m.app.key("Tab");
        m
    };

    let mut m = screen(|_| {
        let items = (0..12).fold(menu(button("Menu")), |menu, i| {
            menu.item(menu_item(format!("Command {i}")).shortcut("Ctrl+K"))
        });
        column().width(200.0).child(items)
    });
    println!(
        "open a 12 item menu, to pixels: {:.2} ms",
        opening(&mut m.app, "Enter", Role::Menu)
    );
    settle(&mut m.app);
    println!("  idle afterwards: {:?}", m.app.wakeup());

    let mut m = screen(|cx| {
        let chosen = cx.signal(0);
        let options: Vec<String> = (0..10_000).map(|i| format!("Option {i}")).collect();
        column().width(240.0).child(select(chosen, options))
    });
    println!(
        "open a select of 10000 options, to pixels: {:.2} ms",
        opening(&mut m.app, "Enter", Role::ListBox)
    );

    let mut m = screen(|cx| {
        let open = cx.signal(false);
        column()
            .width(200.0)
            .child(button("Open").on_click(move || open.set(true)))
            .child(
                dialog(open, "A dialog")
                    .description("With a description.")
                    .actions(move |_| button("Close").on_click(move || open.set(false))),
            )
    });
    println!(
        "open a dialog with its scrim, to pixels: {:.2} ms",
        opening(&mut m.app, "Enter", Role::Dialog)
    );
}
