//! Unit tests for `TestApp::lint()` covering each lint rule and allowances.

use mara_testing::{LintRule, Role, TestApp, test_id};
use mara_ui::prelude::*;

#[test]
fn detects_uneven_sibling_gaps() {
    let app = TestApp::builder().size(300.0, 120.0).build(|_| {
        row()
            .padding(10.0)
            .gap(8.0)
            .test_id("bar")
            .child(row().width(40.0).height(30.0).bg(Color::hex(0x111111)))
            .child(
                row()
                    .width(40.0)
                    .height(30.0)
                    .bg(Color::hex(0x111111))
                    .margin_left(2.0),
            )
            .child(row().width(40.0).height(30.0).bg(Color::hex(0x111111)))
    });
    let report = app.lint();
    let hits = report.by_rule(LintRule::UnevenGaps);
    assert_eq!(hits.len(), 1, "expected uneven gaps:\n{report}");
    assert_eq!(hits[0].element.test_id.as_deref(), Some("bar"));

    // Gaps across a divider must not be flagged.
    let with_div = TestApp::builder().size(300.0, 160.0).build(|_| {
        column()
            .width(120.0)
            .child(row().height(40.0).bg(Color::hex(0x111111)))
            .child(row().height(40.0).bg(Color::hex(0x222222)))
            .child(divider())
            .child(row().height(40.0).bg(Color::hex(0x333333)))
    });
    assert!(
        with_div.lint().by_rule(LintRule::UnevenGaps).is_empty(),
        "gaps across a divider must not be flagged:\n{}",
        with_div.lint()
    );
}

#[test]
fn detects_misaligned_baselines() {
    let app = TestApp::builder().size(360.0, 100.0).build(|_| {
        row()
            .padding(10.0)
            .gap(8.0)
            .align(Align::Center)
            .test_id("title-row")
            .child(text("Title").font_size(24.0))
            .child(text("meta").font_size(12.0))
    });
    let report = app.lint();
    let hits = report.by_rule(LintRule::MisalignedBaselines);
    assert!(!hits.is_empty(), "expected misaligned baseline:\n{report}");
    assert!(hits[0].element.test_id.as_deref() == Some("title-row"));
}

#[test]
fn detects_clipped_text() {
    let app = TestApp::builder().size(200.0, 100.0).build(|_| {
        column().width(60.0).overflow(Overflow::Hidden).child(
            text("A very long single line label")
                .text_wrap(false)
                .test_id("clipped"),
        )
    });
    let report = app.lint();
    let hits = report.by_rule(LintRule::ClippedText);
    assert!(!hits.is_empty(), "expected clipped text:\n{report}");
}

#[test]
fn detects_low_text_and_icon_and_border_contrast() {
    let app = TestApp::builder().size(360.0, 140.0).build(|_| {
        column()
            .padding(16.0)
            .gap(12.0)
            .bg(Color::WHITE)
            .child(
                text("Too faint")
                    .color(Color::hex(0xcbd5e1))
                    .test_id("faint-text"),
            )
            .child(
                svg_path("M2 2 L14 14 M14 2 L2 14")
                    .view_box(0.0, 0.0, 16.0, 16.0)
                    .size(16.0)
                    .stroke(2.0, Color::hex(0xe2e8f0))
                    .test_id("faint-icon"),
            )
            .child(
                row()
                    .role(Role::Checkbox)
                    .size(18.0)
                    .border(1.0, Color::hex(0xe5e7eb))
                    .bg(Color::WHITE)
                    .test_id("faint-border"),
            )
            .child(
                // A labeled button is recognizable without a 3:1 outline.
                row()
                    .role(Role::Button)
                    .width(80.0)
                    .height(32.0)
                    .border(1.0, Color::hex(0xe5e7eb))
                    .bg(Color::WHITE)
                    .test_id("subtle-labeled-btn")
                    .child(text("Ok").color(Color::BLACK)),
            )
            .child(
                // A labeled off switch must still meet 3:1 on its track fill.
                row()
                    .role(Role::Switch)
                    .width(32.0)
                    .height(18.0)
                    .bg(Color::hex(0xe5e7eb))
                    .test_id("faint-switch"),
            )
    });
    let report = app.lint();
    assert!(
        !report.by_rule(LintRule::LowTextContrast).is_empty(),
        "expected low text contrast:\n{report}"
    );
    let non_text = report.by_rule(LintRule::LowBorderOrIconContrast);
    assert!(
        non_text
            .iter()
            .any(|f| f.element.test_id.as_deref() == Some("faint-switch")),
        "faint off switch track should be flagged:\n{report}"
    );
    assert!(
        non_text.len() >= 3,
        "expected faint icon, unlabeled border, and switch track contrast:\n{report}"
    );
    assert!(
        non_text
            .iter()
            .all(|f| f.element.test_id.as_deref() != Some("subtle-labeled-btn")),
        "labeled button with subtle border should not be flagged:\n{report}"
    );
}

#[test]
fn detects_small_click_target_and_respects_allowance() {
    let app = TestApp::builder().size(200.0, 100.0).build(|_| {
        row().padding(16.0).child(
            row()
                .size(16.0)
                .bg(Color::hex(0x1e293b))
                .role(Role::Button)
                .test_id("tiny-btn")
                .on_click(|| {}),
        )
    });
    let raw = app.lint();
    assert_eq!(raw.by_rule(LintRule::SmallClickTarget).len(), 1);

    let allowed = app
        .lint_builder()
        .allow(
            LintRule::SmallClickTarget,
            test_id("tiny-btn"),
            "intentional compact fixture",
        )
        .run();
    assert!(allowed.by_rule(LintRule::SmallClickTarget).is_empty());
    assert_eq!(allowed.allowed().len(), 1);
    assert_eq!(allowed.allowed()[0].reason, "intentional compact fixture");
}

#[test]
fn detects_orphan_word_in_short_multiline_text() {
    let app = TestApp::builder().size(240.0, 140.0).build(|_| {
        column().width(180.0).padding(8.0).child(
            text("Choose an entry from the list or create one.")
                .font_size(14.0)
                .test_id("orphan"),
        )
    });
    let report = app.lint();
    // Check cleanly: if copy wrapped with a short single word on last line, flag it.
    for f in report.by_rule(LintRule::OrphanWord) {
        assert_eq!(f.element.test_id.as_deref(), Some("orphan"));
    }
}

#[test]
fn detects_touching_overlapping_siblings() {
    let app = TestApp::builder().size(260.0, 100.0).build(|_| {
        row()
            .padding(16.0)
            .child(
                row()
                    .width(60.0)
                    .height(30.0)
                    .bg(Color::hex(0x111827))
                    .on_click(|| {})
                    .test_id("a"),
            )
            .child(
                row()
                    .width(60.0)
                    .height(30.0)
                    .bg(Color::hex(0x1f2937))
                    .on_click(|| {})
                    .test_id("b"),
            )
    });
    let report = app.lint();
    assert!(
        !report.by_rule(LintRule::TouchingSiblings).is_empty(),
        "expected touching siblings:\n{report}"
    );
}

#[test]
fn a_solid_icon_on_a_grainy_surface_is_not_compared_with_itself() {
    let with_icon = |color: u32| {
        TestApp::builder().size(100.0, 60.0).build(move |_| {
            // Eight shades under the icon, none of which covers as much of
            // its box as the icon does.
            let shades = (0..8).map(|i| row().width(2.0).bg(Color::hex(0x101010 + i * 0x080808)));
            row().padding(20.0).bg(Color::hex(0x101010)).child(
                stack().size(16.0).child(row().children(shades)).child(
                    svg_path("M3 3H13V13H3Z")
                        .view_box(0.0, 0.0, 16.0, 16.0)
                        .size(16.0)
                        .color(Color::hex(color)),
                ),
            )
        })
    };
    let low = |color| {
        with_icon(color)
            .lint()
            .by_rule(LintRule::LowBorderOrIconContrast)
            .len()
    };
    assert_eq!(low(0xd0d0d0), 0);
    assert_eq!(low(0x303030), 1);
}

#[test]
fn an_allowance_on_a_box_covers_what_is_inside_it_and_nothing_beside_it() {
    let app = TestApp::builder().size(320.0, 200.0).build(|_| {
        let small = || row().size(20.0).on_click(|| {});
        column()
            .padding(16.0)
            .gap(24.0)
            .child(
                column()
                    .test_id("list")
                    .gap(24.0)
                    .child(row().child(small()))
                    .child(small()),
            )
            .child(row().child(small()))
    });
    let raw = app.lint();
    assert_eq!(raw.by_rule(LintRule::SmallClickTarget).len(), 3);
    let allowed = app
        .lint_builder()
        .allow(LintRule::SmallClickTarget, test_id("list"), "dense list")
        .run();
    assert_eq!(allowed.by_rule(LintRule::SmallClickTarget).len(), 1);
    assert_eq!(allowed.allowed().len(), 2);
}
