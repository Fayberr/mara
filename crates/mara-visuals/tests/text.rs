//! Text behavior that a picture alone cannot prove.

use mara_testing::TestApp;
use mara_visuals::{Case, cases};

fn find(id: &str) -> &'static Case {
    cases::all()
        .expect("valid cases")
        .into_iter()
        .find(|case| case.id == id)
        .expect("case exists")
}

/// Pixels of exactly this 0xRRGGBB color.
fn count(app: &TestApp, rgb: u32) -> usize {
    app.pixels()
        .raw()
        .iter()
        .filter(|&&p| p == 0xff00_0000 | rgb)
        .count()
}

#[test]
fn selection_uses_the_colors_of_each_text_and_copies_it_all() {
    let mut app = find("text-selection").mount();
    app.render();
    assert!(count(&app, 0x1e3a8a) > 2000, "dark blue highlight");
    assert!(count(&app, 0xffffff) > 100, "white selected text");
    assert!(count(&app, 0xfde047) > 2000, "yellow highlight");
    app.key("Ctrl+C");
    let copied = app.clipboard().expect("something was copied");
    for part in ["White on dark blue", "A yellow wash", "Mixed big sizes"] {
        assert!(copied.contains(part), "{copied:?} lacks {part:?}");
    }
}

#[test]
fn links_inside_text_report_which_one_was_clicked() {
    let mut app = find("text-links").mount();
    let value = |app: &TestApp| {
        app.tree()
            .lines()
            .find(|line| line.contains("id=\"links\""))
            .expect("the paragraph")
            .to_owned()
    };
    assert!(value(&app).contains("value=\"0\""));
    // "release notes" wraps: its first part ends the first line, the rest starts the second.
    app.click_at(100.0, 23.0);
    assert!(value(&app).contains("value=\"1\""), "{}", value(&app));
    app.click_at(40.0, 49.0);
    assert!(value(&app).contains("value=\"1\""), "{}", value(&app));
    app.click_at(70.0, 75.0);
    assert!(value(&app).contains("value=\"2\""), "{}", value(&app));
}

#[test]
fn misspelled_words_get_red_marks_and_others_do_not() {
    let case = find("text-error-marks");
    let mut app = case.mount();
    app.render();
    let reddish = |p: u32| {
        let [_, r, g, b] = p.to_be_bytes();
        r > 180 && g < 120 && b < 120
    };
    let pixels = app.pixels();
    let columns: Vec<u32> = (0..pixels.width)
        .filter(|&x| {
            (0..pixels.height).any(|y| reddish(pixels.raw()[(y * pixels.width + x) as usize]))
        })
        .collect();
    // Lone columns are the colored subpixel edges of letters, not marks.
    let marks: Vec<&[u32]> = columns
        .chunk_by(|a, b| *b <= a + 4)
        .filter(|run| run.len() > 8)
        .collect();
    // "Teh" and "teh" on the first line, "teh" on the second starts under the first.
    assert_eq!(marks.len(), 2, "{columns:?}");
}

/// Run with `--features gpu`. All GPU windows of an app share one renderer, so
/// the fonts of one view must never pass for those of another.
#[cfg(feature = "gpu")]
#[test]
fn a_shared_gpu_keeps_the_letters_of_two_views_apart() {
    use mara_gpu::{Adapter, Gpu};
    use mara_visuals::{image::Difference, runner::capture_gpu};

    let mut gpu = Gpu::headless(Adapter::Software).expect("a software adapter");
    capture_gpu(find("text-arabic"), &mut gpu).expect("the first view");
    let (cpu, shared) =
        capture_gpu(find("text-letter-spacing"), &mut gpu).expect("the second view");
    let difference = Difference::compare(&cpu, &shared).expect("same size");
    assert!(difference.max <= 2, "max {}", difference.max);
}

#[test]
fn display_case_keeps_accessibility_and_clipboard_text() {
    use mara_ui::prelude::*;
    let mut app = TestApp::builder().size(260.0, 100.0).build(|_| {
        rich_text([span("Straße").text_case(TextCase::Uppercase)])
            .font_size(24.0)
            .test_id("street")
            .selectable()
    });
    app.click_at(12.0, 13.0);
    app.key("Ctrl+A");
    app.key("Ctrl+C");
    assert_eq!(app.clipboard(), Some("Straße"));
    let access = app.ui().access_tree();
    let node = access
        .iter()
        .find(|n| n.test_id.as_deref() == Some("street"))
        .expect("accessible text");
    assert_eq!(node.name.as_str(), "Straße");
}

#[test]
fn repaint_clears_far_decoration_from_text_and_canvas() {
    use mara_types::Point;
    use mara_ui::prelude::*;
    use std::{cell::Cell, rc::Rc};

    for scale in [1.0, 1.25] {
        let signal = Rc::new(Cell::new(None));
        let out = signal.clone();
        let wave = TextDecoration::new(DecorationStyle::Wavy)
            .color(Color::hex(0x9c1760))
            .offset(42.0)
            .thickness(3.0);
        let mut app = TestApp::builder()
            .size(260.0, 120.0)
            .scale(scale)
            .verify_damage(true)
            .build(move |cx| {
                let on = cx.signal(true);
                out.set(Some(on));
                row()
                    .gap(20.0)
                    .child(
                        text("Far below")
                            .font_size(18.0)
                            .underline_with_rx(move || {
                                if on.get() {
                                    wave
                                } else {
                                    TextDecoration::new(DecorationStyle::None)
                                }
                            }),
                    )
                    .child(
                        canvas(move |p, _| {
                            if on.get() {
                                p.text(
                                    RichText::from("Canvas").with_span(
                                        0..6,
                                        SpanStyle {
                                            options: Some(std::sync::Arc::new(TextOptions {
                                                underline: Some(wave),
                                                ..Default::default()
                                            })),
                                            ..Default::default()
                                        },
                                    ),
                                    Point::ZERO,
                                );
                            }
                        })
                        .width(85.0)
                        .height(24.0),
                    )
            });
        app.render();
        assert!(count(&app, 0x9c1760) > 40);
        let before = app.stats();
        assert!(signal.get().expect("mounted").set(false));
        app.render();
        assert_eq!(count(&app, 0x9c1760), 0);
        assert!(app.stats().paint_passes > before.paint_passes);
        assert_eq!(app.stats().layout_passes, before.layout_passes);
    }
}

#[test]
fn typography_changes_repaint_like_a_full_frame() {
    use mara_ui::prelude::*;
    use std::{cell::Cell, rc::Rc};

    for scale in [1.0, 1.25] {
        let signal = Rc::new(Cell::new(None));
        let out = signal.clone();
        let mut app =
            TestApp::builder()
                .size(260.0, 160.0)
                .scale(scale)
                .verify_damage(true)
                .build(move |cx| {
                    let on = cx.signal(false);
                    out.set(Some(on));
                    column()
                        .padding(22.0)
                        .gap(8.0)
                        .child(
                            text("(First)")
                                .font_size(24.0)
                                .hanging_punctuation_rx(move || {
                                    if on.get() {
                                        HangingPunctuation::Both
                                    } else {
                                        HangingPunctuation::None
                                    }
                                }),
                        )
                        .child(
                            text("Quiet tide")
                                .font_size(20.0)
                                .text_emphasis_rx(move || {
                                    let mark = if on.get() {
                                        EmphasisMark::Circle
                                    } else {
                                        EmphasisMark::Dot
                                    };
                                    TextEmphasis::new(mark)
                                }),
                        )
                        .child(text("🌈").font_family("Noto Color Emoji").font_palette_rx(
                            move || {
                                let color = if on.get() {
                                    Color::hex(0xa71995)
                                } else {
                                    Color::hex(0x323495)
                                };
                                FontPalette::new(0).with_colors([(7, color)])
                            },
                        ))
                });
        let initial = app.render().raw().to_vec();
        let on = signal.get().expect("mounted");
        on.set(true);
        assert_ne!(app.render().raw(), initial);
        on.set(false);
        assert_eq!(app.render().raw(), initial);
    }
}
