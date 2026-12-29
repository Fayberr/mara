use crate::{still, view};

#[test]
fn every_layout_passes_the_visual_lint_in_both_themes() {
    for layout in 0..=view::SPEAKER_VIEW {
        for dark in [false, true] {
            for scale in [1.0, 1.25] {
                let (mut app, _feed) = still(dark, layout, scale);
                app.render();
                let report = app.lint();
                assert!(
                    report.is_clean(),
                    "layout {layout}, dark {dark}, scale {scale}:\n{report}"
                );
            }
        }
    }
}

#[test]
fn a_round_of_pictures_rebuilds_only_the_tiles_that_got_one() {
    let (mut app, feed) = still(false, 2, 1.0);
    app.render();
    let before = app.stats();
    feed.push(10, std::time::Duration::from_millis(167));
    app.advance(1);
    let after = app.stats();
    assert_eq!(after.layout_passes, before.layout_passes);
    assert_eq!(after.nodes_restyled, before.nodes_restyled);
    // Nine tiles, one of them with its camera off.
    assert_eq!(after.fragments_built - before.fragments_built, 8);
}
