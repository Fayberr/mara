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
