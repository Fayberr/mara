use mara_testing::{TestApp, test_id};

use crate::{INTER, MONO, shell};

fn app(page: shell::Page, light: bool, scale: f32, width: f32, height: f32) -> TestApp {
    mount(page, light, scale, width, height, true, false)
}

pub fn mount(
    page: shell::Page,
    light: bool,
    scale: f32,
    width: f32,
    height: f32,
    verify_damage: bool,
    reduced: bool,
) -> TestApp {
    TestApp::builder()
        .verify_damage(verify_damage)
        .reduced_motion(reduced)
        .size(width, height)
        .scale(scale)
        .font(INTER.to_vec())
        .font(MONO.to_vec())
        .font(include_bytes!("../../../../assets/test-fonts/NotoColorEmoji-COLRv1.ttf").to_vec())
        .build(move |cx| shell::view(cx, page, light, false))
}

#[test]
fn send_and_find_a_message() {
    let mut scene = app(shell::Page::Chat, false, 1.0, 1280.0, 800.0);
    scene.click(test_id("chat-draft"));
    scene.type_text("Bring the brass compass.");
    scene.key("Enter");
    scene.advance(300);
    assert!(
        scene.find("Bring the brass compass.").is_some(),
        "{}",
        scene.tree()
    );
    scene.click(test_id("chat-search"));
    scene.click(test_id("chat-query"));
    scene.type_text("brass compass");
    assert_eq!(scene.find_all("Bring the brass compass.").len(), 2);
}

#[test]
fn chat_appearance_and_lightbox() {
    use mara::prelude::Role;
    use mara_testing::role_name;

    let mut scene = app(shell::Page::Chat, false, 1.25, 1280.0, 800.0);
    scene.advance(300);
    scene.click(role_name(Role::Button, "Jade Inlet"));
    scene.click("Next");
    assert_eq!(scene.find_all("Hollow Ridge").len(), 2);
    scene.key("Escape");
    scene.advance(300);
    scene.key("Ctrl+K");
    scene.type_text("tgl lg");
    scene.key("Enter");
    scene.advance(500);
    scene.move_to(0.0, 0.0);
    assert!(scene.find(test_id("chat-draft")).is_some());
    scene.settle();
    scene.assert_idle();
}

#[test]
#[ignore = "writes inspection images"]
fn sheets() {
    use std::path::Path;

    let folder = Path::new("/tmp/mara-showcase");
    std::fs::create_dir_all(folder).expect("create screenshot folder");
    for &page in shell::Page::ALL {
        let slug = page.slug();
        if std::env::var("MARA_SHOWCASE_PAGE").is_ok_and(|wanted| wanted != slug) {
            continue;
        }
        for (light, theme) in [(false, "dark"), (true, "light")] {
            for (scale, suffix) in [(1.0, "1.0"), (1.25, "1.25")] {
                // The Visual Lab animates on its own, so it is pictured after a moment.
                let mut scene = mount(page, light, scale, 1280.0, 800.0, false, false);
                if page == shell::Page::Lab {
                    scene.advance(700);
                } else {
                    scene.settle();
                }
                let path = folder.join(format!("{slug}-{theme}-{suffix}.png"));
                scene.pixels().save(&path).expect("save screenshot");
                let report = scene.lint();
                eprintln!(
                    "{slug} {theme} {suffix}: {} lint findings
{report}",
                    report.findings().len()
                );
            }
        }
    }
}

#[test]
fn lab_clip_and_state() {
    let mut scene = app(shell::Page::Lab, true, 1.25, 1280.0, 800.0);
    scene.scroll(test_id("visual-lab-scroll"), -520.0);
    scene.advance(400);
    scene.click(test_id("lab-clip"));
    assert!(scene.find("1 hit").is_some());
    scene.click(test_id("page-Chat"));
    scene.advance(300);
    scene.click(test_id("page-Visual Lab"));
    scene.advance(300);
    assert!(scene.find("1 hit").is_some());
}

#[test]
fn dashboard_period_and_log() {
    let mut scene = app(shell::Page::Dashboard, false, 1.0, 1280.0, 800.0);
    assert!(scene.find("100,000 readings · 0 selected").is_some());
    scene.click("7 days");
    scene.advance(400);
    assert!(scene.find("17,360").is_some());
    assert!(scene.find("OBS-000001").is_some());
    scene.click("OBS-000001");
    assert!(scene.find("100,000 readings · 1 selected").is_some());
}

#[test]
fn studio_terminal_and_tabs() {
    let mut scene = app(shell::Page::Studio, false, 1.0, 1280.0, 800.0);
    scene.click(test_id("studio-terminal"));
    scene.type_text("help");
    scene.key("Enter");
    assert!(
        scene
            .find("Available commands: check, status, clear")
            .is_some()
    );
    scene.key("Ctrl+J");
    scene.advance(300);
    assert!(scene.find(test_id("studio-terminal")).is_none());
}

#[test]
fn music_updates_track_and_lyrics() {
    let mut scene = app(shell::Page::Music, false, 1.0, 1280.0, 800.0);
    scene.click(test_id("track-1"));
    scene.click("Lyrics");
    assert!(scene.find("A paper moon hangs over the tracks").is_some());
    scene.click(test_id("music-play"));
    scene.move_to(0.0, 0.0);
    scene.settle();
    scene.assert_idle();
}

#[test]
fn controls_validation_and_dialog() {
    let mut scene = app(shell::Page::Controls, true, 1.0, 1280.0, 800.0);
    scene.click(test_id("profile-save"));
    assert!(
        scene
            .find("Enter a name and a valid email address.")
            .is_some()
    );
    scene.click(test_id("profile-email"));
    scene.type_text("kit@example.com");
    scene.click(test_id("profile-save"));
    assert!(scene.find("Contact profile saved").is_some());
    scene.click(test_id("controls-dialog"));
    assert!(scene.find("Delivery preview").is_some());
    scene.click("Done");
    scene.advance(300);
    assert!(scene.find("Delivery preview").is_none());
}

#[test]
fn motion_replays_and_settles() {
    let mut scene = app(shell::Page::TypeMotion, false, 1.25, 1280.0, 800.0);
    scene.click(test_id("motion-compare"));
    scene.advance(620);
    assert!(scene.find("Target · right").is_some());
    scene.click(test_id("motion-replay"));
    scene.move_to(0.0, 0.0);
    scene.settle();
    scene.assert_idle();
}

#[test]
fn windows_requires_a_native_desktop() {
    let mut scene = app(shell::Page::Windows, false, 1.0, 1280.0, 800.0);
    scene.click(test_id("window-0"));
    assert!(scene.find("Desktop window required").is_some());
}

#[test]
fn home_navigation_preserves_chat_draft() {
    let mut scene = app(shell::Page::Home, false, 1.0, 1280.0, 800.0);
    scene.click(test_id("home-open-chat"));
    scene.advance(300);
    scene.click(test_id("chat-draft"));
    scene.type_text("Tomorrow at the ridge.");
    scene.click(test_id("page-Home"));
    scene.advance(330);
    scene.click(test_id("tile-chat"));
    scene.advance(300);
    assert!(scene.tree().contains("Tomorrow at the ridge."));
}

#[test]
fn pages_mount_at_supported_size_extremes() {
    for &page in shell::Page::ALL {
        for (light, scale, width, height) in
            [(false, 1.5, 900.0, 600.0), (true, 1.25, 2560.0, 1440.0)]
        {
            let mut scene = mount(page, light, scale, width, height, false, true);
            scene.settle();
            assert!(
                scene.find(test_id(page.scroll_id())).is_some(),
                "{page:?} at {width}x{height}"
            );
            assert!(
                scene.diagnostics().is_empty(),
                "{page:?}: {:?}",
                scene.diagnostics()
            );
            scene.assert_idle();
        }
    }
}

#[test]
fn animation_stops_when_its_page_is_unmounted() {
    let mut scene = mount(shell::Page::Lab, false, 1.0, 900.0, 600.0, false, false);
    scene.advance(34);
    scene.click(test_id("page-Home"));
    scene.move_to(0.0, 0.0);
    scene.settle();
    scene.assert_idle();
}

#[test]
fn every_page_comes_to_rest() {
    for &page in shell::Page::ALL {
        let mut scene = app(page, false, 1.0, 1280.0, 800.0);
        if page == shell::Page::Lab {
            // The one page that moves on its own, until its switch is turned off.
            scene.click(test_id("lab-motion"));
        }
        scene.settle();
        scene.assert_idle();
    }
}

#[test]
fn direct_messages_filter_and_workspace_folder() {
    let mut scene = app(shell::Page::Chat, false, 1.0, 1280.0, 800.0);
    scene.click(test_id("chat-dm-filter"));
    scene.type_text("Perrin");
    scene.click(mara_testing::role_name(
        mara::prelude::Role::Button,
        "Perrin Wren",
    ));
    assert!(
        scene.find_all("Perrin Wren").len() >= 3,
        "list, header and message"
    );
    scene.click(test_id("chat-server-1"));
    assert!(!scene.find_all("field-notes").is_empty());
    scene.click(test_id("chat-folder"));
    assert!(scene.find(test_id("chat-server-6")).is_some());
}

#[test]
fn line_numbers_share_the_rows_of_the_code() {
    for scale in [1.0, 1.25, 1.5] {
        let mut scene = app(shell::Page::Studio, false, scale, 1280.0, 800.0);
        let top = bounds(&scene, "studio-editor");
        scene.click_at(top.x + 40.0, top.y + 16.0);
        scene.key("Ctrl+A");
        let code: String = (1..=200)
            .map(|n| format!("let line_{n} = {n};\n"))
            .collect();
        scene.paste(code.trim_end());
        scene.advance(300);
        let numbers = bounds(&scene, "studio-lines");
        let editor = bounds(&scene, "studio-editor");
        let rows = editor.height - 2.0 * 6.0;
        assert!(rows >= 4000.0 - 0.5, "{rows}: 200 lines were not typed");
        assert!(
            (numbers.height - rows).abs() < 0.5,
            "at {scale}: numbers {} against code {rows}",
            numbers.height
        );
        assert!(
            (numbers.y - (editor.y + 6.0)).abs() < 0.5,
            "at {scale}: {numbers:?} {editor:?}"
        );
    }
}

fn bounds(scene: &TestApp, id: &str) -> mara::prelude::Rect {
    let node = scene.find(test_id(id.to_owned())).expect("element");
    scene.ui().bounds(node).expect("bounds")
}

#[test]
#[ignore = "pictures of a whole scrolling page, for inspection"]
fn whole_page() {
    let name = std::env::var("MARA_SHOWCASE_PAGE").unwrap_or_default();
    for &page in shell::Page::ALL {
        if page.slug() != name {
            continue;
        }
        for (light, theme) in [(false, "dark"), (true, "light")] {
            let mut scene = mount(page, light, 1.0, 1280.0, 1500.0, false, false);
            scene.advance(900);
            let path = format!("/tmp/mara-showcase/{name}-whole-{theme}.png");
            scene
                .pixels()
                .save(std::path::Path::new(&path))
                .expect("save screenshot");
        }
    }
}
