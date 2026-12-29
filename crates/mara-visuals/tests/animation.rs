//! Behavior behind the animation cases that one picture cannot show.

use mara_testing::TestApp;
use mara_visuals::{Case, cases, image::Result};

fn case(id: &str) -> Result<&'static Case> {
    cases::all()?
        .into_iter()
        .find(|case| case.id == id)
        .ok_or_else(|| format!("no case {id}").into())
}

/// Left edge of the first non-white pixel in a row, at scale 1.
fn left(app: &mut TestApp, y: u32) -> Option<u32> {
    let pixels = app.render();
    (0..240).find(|&x| pixels.rgb_at(x, y) != [255, 255, 255])
}

#[test]
fn the_spinner_keeps_turning() -> Result<()> {
    let mut app = case("animation-spinner")?.mount();
    let first = app.render().clone();
    app.advance(200);
    let later = app.render();
    let moved = (0..240).any(|x| (50..110).any(|y| first.rgb_at(x, y) != later.rgb_at(x, y)));
    assert!(moved);
    Ok(())
}

#[test]
fn a_loose_spring_passes_its_target_and_comes_back_to_it() -> Result<()> {
    let mut app = case("animation-springs")?.mount();
    // The loosest bar is the top one; its target is x 170.
    let mut furthest = 0;
    for _ in 0..60 {
        app.advance(16);
        furthest = furthest.max(left(&mut app, 32).unwrap_or(0));
    }
    assert!(furthest > 180, "no overshoot: {furthest}");
    app.advance(5000);
    assert_eq!(left(&mut app, 32), Some(170));
    app.assert_idle();
    Ok(())
}

#[test]
fn curve_positions_match_css_within_a_pixel() -> Result<()> {
    // Mounting a case already clicks and waits 700 ms.
    let mut app = case("animation-curves")?.mount();
    // Where a cubic-bezier with the CSS parameters is at 0.7, plus the padding.
    let expected = [126, 164, 103, 153, 144, 186];
    for (row, want) in expected.into_iter().enumerate() {
        let got = left(&mut app, 18 + 24 * row as u32);
        assert!(
            got.is_some_and(|x: u32| x.abs_diff(want) <= 1),
            "row {row}: {got:?}, expected {want}"
        );
    }
    Ok(())
}
