//! `app.lint()` on the main screens, in both themes and two scales.

use super::harness::{Alder, quiet};
use mara::prelude::*;
use mara_testing::{LintRule, role_name, test_id, text_contains};

fn lint(a: &mut Alder, what: &str) {
    a.pass(400);
    // What people write wraps where it wraps.
    let report = a
        .app
        .lint_builder()
        .allow(
            LintRule::OrphanWord,
            text_contains("spare 6 mm chuck"),
            "message text is the writer's",
        )
        .run();
    assert!(report.is_clean(), "{what}: {report}");
}

#[test]
fn every_screen_passes_the_lint_in_both_themes() {
    for (dark, scale) in [(false, 1.0), (true, 1.25)] {
        let mut a = Alder::start(1280.0, 820.0, scale, dark, quiet());
        lint(&mut a, "main");
        a.app.click(role_name(Role::Button, "Search"));
        a.app.type_text("kiln");
        a.app.key("Enter");
        lint(&mut a, "search");
        a.app.key("Escape");
        a.app.key("Ctrl+K");
        lint(&mut a, "switcher");
        a.app.key("Escape");
        a.app.key("Ctrl+,");
        lint(&mut a, "settings");
        a.app.click(test_id("settings-Notifications"));
        lint(&mut a, "notification settings");
        a.app.key("Escape");
        a.client.go_to(crate::store::Place::Directs);
        lint(&mut a, "direct messages");
    }
}

#[test]
fn a_narrow_window_passes_the_lint() {
    let mut a = Alder::start(480.0, 700.0, 1.0, false, quiet());
    lint(&mut a, "narrow");
    a.app.click(role_name(Role::Button, "Channels"));
    lint(&mut a, "drawer");
}
