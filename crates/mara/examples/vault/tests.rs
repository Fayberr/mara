//! End-to-end tests for Keywell using `mara-testing`.

use crate::build_app;
use crate::model::generate_entries;
use mara_testing::{Query, TestApp, Wakeup, test_id, text_contains};

fn unlocked_app() -> TestApp {
    let mut app = TestApp::builder()
        .size(1200.0, 780.0)
        .verify_damage(true)
        .build(|cx| build_app(cx, false, true, false));
    app.advance(300);
    app
}

#[test]
fn unlock_rejects_empty_and_accepts_any_password() {
    let mut app = TestApp::builder()
        .size(1200.0, 780.0)
        .verify_damage(true)
        .build(|cx| build_app(cx, false, false, false));

    // Empty submit shows inline error and keeps vault locked.
    app.click(test_id("unlock-button"));
    assert!(app.find(test_id("unlock-error")).is_some());
    assert!(app.find(test_id("item-list")).is_none());

    // Entering any password unlocks.
    app.click(test_id("master-password"));
    app.type_text("correct horse");
    app.click(test_id("unlock-button"));
    app.advance(400);
    assert!(app.find(test_id("item-list")).is_some());
    assert!(app.find(test_id("item-1")).is_some());
}

#[test]
fn password_never_appears_in_tree_while_hidden_and_copies_to_clipboard() {
    let first_password = generate_entries()
        .into_iter()
        .next()
        .expect("entry")
        .password;

    let mut app = unlocked_app();
    assert!(app.find(test_id("password-masked")).is_some());
    assert!(
        !app.tree().contains(&first_password),
        "hidden password leaked into tree dump!"
    );

    // Copy works while hidden and places the real password on clipboard.
    app.click(test_id("copy-password"));
    assert_eq!(app.clipboard(), Some(first_password.as_str()));
    assert!(
        !app.tree().contains(&first_password),
        "hidden password leaked after copy!"
    );

    // Reveal shows password in tree; hiding removes it again.
    app.click(test_id("toggle-reveal"));
    assert!(
        app.tree().contains(&first_password),
        "revealed password should appear in tree"
    );
    app.click(test_id("toggle-reveal"));
    assert!(
        !app.tree().contains(&first_password),
        "password leaked after hiding!"
    );
}

#[test]
fn search_filters_entries_and_ctrl_f_and_arrows_and_ctrl_l() {
    let mut app = unlocked_app();
    let count_text = |app: &TestApp| {
        let id = app.find(test_id("list-count")).expect("list-count");
        app.ui().text_content(id)
    };
    assert_eq!(count_text(&app), "2,000");

    // Ctrl+F focuses search and filters to Stripe.
    app.key("Ctrl+F");
    app.type_text("Stripe Dashboard");
    assert!(!app.find_all(Query::text("Stripe Dashboard")).is_empty());
    assert_eq!(count_text(&app), "1");

    // Non-matching query shows empty state.
    app.key("Ctrl+A");
    app.type_text("zzznomatch999");
    assert!(app.find(Query::text("No matching items")).is_some());

    // Clear restores all entries and selects the first entry again.
    app.click(test_id("search-clear"));
    app.advance(500);
    assert_eq!(count_text(&app), "2,000");

    // Down arrow moves selection from GitHub (1) to Fastmail (2).
    app.key("ArrowDown");
    assert!(app.find(Query::text("app.fastmail.com")).is_some());
    app.key("ArrowUp");
    assert!(app.find(Query::text("github.com")).is_some());

    // Ctrl+L locks the vault immediately.
    app.key("Ctrl+L");
    app.advance(400);
    assert!(app.find(test_id("unlock-button")).is_some());
}

#[test]
fn generator_respects_options_and_copies() {
    let mut app = TestApp::builder()
        .size(1200.0, 780.0)
        .verify_damage(true)
        .build(|cx| build_app(cx, false, true, true));

    app.click(test_id("gen-copy"));
    let first = app.clipboard().expect("generated password").to_string();
    assert_eq!(first.chars().count(), 22);

    // Turn off symbols and digits; generated password must contain only letters.
    app.click(test_id("gen-symbols"));
    app.click(test_id("gen-digits"));
    app.click(test_id("gen-copy"));
    let letters_only = app.clipboard().expect("letters password").to_string();
    assert!(
        letters_only.chars().all(|c| c.is_ascii_alphabetic()),
        "expected letters only, got {letters_only:?}"
    );

    // Also turn off uppercase; must be lowercase only.
    app.click(test_id("gen-upper"));
    app.click(test_id("gen-copy"));
    let lower_only = app.clipboard().expect("lower password").to_string();
    assert!(
        lower_only.chars().all(|c| c.is_ascii_lowercase()),
        "expected lowercase only, got {lower_only:?}"
    );

    // Attempting to turn off the last remaining class keeps lowercase enabled.
    app.click(test_id("gen-lower"));
    app.click(test_id("gen-copy"));
    let still_nonempty = app.clipboard().expect("nonempty").to_string();
    assert!(!still_nonempty.is_empty());
    assert!(still_nonempty.chars().all(|c| c.is_ascii_lowercase()));

    // Length slider updates length via keyboard End (64).
    app.click(test_id("gen-length-slider"));
    app.key("End");
    app.click(test_id("gen-copy"));
    let long = app.clipboard().expect("long password").to_string();
    assert_eq!(long.chars().count(), 64);
    assert!(app.find(text_contains("64 characters")).is_some());
}

#[test]
fn non_totp_entry_is_idle_after_interaction() {
    let mut app = unlocked_app();
    // Switch to Secure Notes (no TOTP ring) and disable auto-lock timer.
    app.click(test_id("nav-cat-2"));
    while app.find(text_contains("Never")).is_none() {
        app.click(test_id("autolock-cycle"));
    }
    app.advance(2500);
    app.assert_idle();

    // Selecting a TOTP entry (GitHub) wakes only at a future `At` instant, never NextFrame.
    app.click(test_id("nav-all"));
    app.advance(600);
    app.click(test_id("item-1"));
    let wakeup = app.wakeup();
    assert!(
        matches!(wakeup, Wakeup::At(_)),
        "expected Wakeup::At for TOTP countdown ring, got {wakeup:?}"
    );
}

#[test]
fn auto_lock_triggers_when_timer_expires() {
    let mut app = unlocked_app();
    // Cycle from 5 min -> 15 min -> Never -> 1 min.
    for _ in 0..3 {
        app.click(test_id("autolock-cycle"));
    }
    assert!(app.find(text_contains("Lock: 1 min")).is_some());

    // Advance 61 seconds; auto-lock should lock the vault.
    app.advance(61_000);
    assert!(app.find(test_id("unlock-button")).is_some());
}

#[test]
fn edit_form_validates_required_title_and_website_spaces() {
    let mut app = unlocked_app();
    app.click(test_id("new-item-button"));
    // Submit with empty title -> stays on edit form and shows validation message.
    app.click(test_id("edit-save"));
    assert!(app.find(Query::text("Title is required.")).is_some());

    app.click(test_id("edit-title"));
    app.type_text("Example Service");
    app.click(test_id("edit-website"));
    app.type_text("bad site.com");
    app.click(test_id("edit-save"));
    assert!(
        app.find(Query::text("Website cannot contain spaces."))
            .is_some()
    );

    app.click(test_id("edit-website"));
    app.key("Ctrl+A");
    app.type_text("example.com");
    app.click(test_id("edit-save"));
    assert!(app.find(Query::text("example.com")).is_some());
}

#[test]
#[ignore = "release measurement, run by hand with --release -- --ignored --nocapture"]
fn perf_first_and_scroll_frames() {
    use std::time::Instant;

    let t0 = Instant::now();
    let mut app = TestApp::builder()
        .size(1200.0, 780.0)
        .verify_damage(false)
        .build(|cx| build_app(cx, false, true, false));
    let first_frame_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let list_id = app.find(test_id("item-list")).expect("item-list");
    let max_y = app.ui().scroll_max(list_id).expect("scroll_max").y;
    let steps = 120usize;
    let dy = -max_y / steps as f32;
    let mut times_ms = Vec::with_capacity(steps);
    for _ in 0..steps {
        let t = Instant::now();
        app.scroll(test_id("item-list"), (0.0, dy));
        app.advance(16);
        times_ms.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let end_y = app.ui().scroll_offset(list_id).expect("scroll_offset").y;
    times_ms.sort_by(|a, b| a.total_cmp(b));
    let median = times_ms[times_ms.len() / 2];
    let p95 = times_ms[(times_ms.len() * 95) / 100];
    let max = times_ms[times_ms.len() - 1];
    let min = times_ms[0];
    println!(
        "perf_first_and_scroll_frames: first_frame={first_frame_ms:.2}ms | \
         scroll_max_y={max_y:.0} end_y={end_y:.0} | \
         scroll_step_ms: min={min:.2} median={median:.2} p95={p95:.2} max={max:.2} | \
         nodes_after={}",
        app.stats().nodes
    );
}

#[test]
fn visual_lint_passes_in_light_and_dark() {
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        for (unlocked, screen) in [(false, "lock"), (true, "main")] {
            for scale in [1.0_f32, 1.25_f32] {
                let mut app = TestApp::builder()
                    .size(1200.0, 780.0)
                    .scale(scale)
                    .build(|cx| build_app(cx, dark, unlocked, false));
                app.advance(300);
                app.render();
                let report = app.lint();
                assert!(
                    report.is_clean(),
                    "vault lint failed ({mode} {screen} {scale}x):\n{report}"
                );
            }
        }
    }
}

#[test]
#[ignore = "writes screenshots to /tmp/mara-polish/after3 for visual inspection"]
fn save_vault_shots() {
    let dir = std::path::Path::new("/tmp/mara-polish/after3");
    std::fs::create_dir_all(dir).expect("create dir");
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        for (unlocked, screen) in [(false, "lock"), (true, "main")] {
            let mut app = TestApp::builder()
                .size(1200.0, 780.0)
                .scale(1.25)
                .build(|cx| build_app(cx, dark, unlocked, false));
            app.advance(300);
            app.render();
            let path = dir.join(format!("vault-{screen}-{mode}-1.25.png"));
            app.pixels().save(&path).expect("save vault shot");
        }
    }
}

#[path = "../support/box_bench.rs"]
mod box_bench;

#[test]
#[ignore = "release CPU instruction benchmark"]
fn box_frame_instructions() {
    box_bench::replay(unlocked_app(), "new-item-button", "item-list", -180.0);
}
