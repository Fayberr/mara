//! Behavior behind the animation cases that one picture cannot show.

use mara_testing::TestApp;
use mara_ui::prelude::*;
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

/// Everything that moves in its own way, close together and over text.
fn crowd(cx: Scope) -> Element {
    let open = cx.signal(false);
    let play = cx.playback();
    let ramp = |to: f32| Keyframes::new(ms(400), [(0.0, 0.0), (1.0, to)]);
    let slide = ramp(90.0).ease(Ease::IN_OUT).play();
    let shake = Keyframes::new(ms(90), [(0.0, -2.5), (1.0, 2.5)]);
    let shake = shake.forever().alternate().play();
    let lap = ramp(1.0).play_on(play);
    let grow = ramp(0.6).play();
    let way = Route::new(&Path::circle(Point::new(0.0, 0.0), 30.0)).turning();
    let block = |color| row().width(30.0).height(18.0).bg(Color::hex(color));
    column()
        .width(240.0)
        .height(160.0)
        .padding(7.3)
        .gap(5.0)
        .align(Align::Start)
        .on_click(move || open.set(true))
        .child(
            text("Two lines of text that move along")
                .width(120.0)
                .translate_rx(move || (slide.get(), slide.get() * 0.3)),
        )
        .child(
            block(0x2563eb)
                .radius(5.0)
                .shadow(Shadow::new(0.0, 2.0, 6.0, Color::BLACK.with_alpha(0.4)))
                .translate_rx(move || (if open.get() { 110.0 } else { 0.0 }, 0.0))
                .transition(Transition::new([Prop::Transform], ms(300), Ease::OUT))
                .add_translate_rx(move || (shake.get(), 0.0)),
        )
        .child(
            row()
                .overflow(Overflow::Hidden)
                .radius(6.0)
                .bg(Color::hex(0xe2e8f0))
                .width_rx(move || if open.get() { auto() } else { px(20.0) })
                .transition(Transition::new([Prop::Width], ms(300), Ease::OUT))
                .child(text("Opens to its text").shrink(0.0).text_wrap(false)),
        )
        .child(
            block(0xdc2626)
                .absolute()
                .left(150.0)
                .top(80.0)
                .opacity(0.8)
                .along_rx(&way, lap),
        )
        .child(
            block(0x16a34a)
                .add_scale_rx(move || 1.0 + grow.get())
                .child(text("Ab")),
        )
}

#[test]
fn repainting_only_what_moved_gives_the_same_picture() {
    for scale in [1.0, 1.25] {
        // Compares every partial repaint with a full one.
        let mut app = TestApp::builder()
            .size(240.0, 160.0)
            .scale(scale)
            .verify_damage(true)
            .build(crowd);
        app.click_at(235.0, 155.0);
        let mut pictures = 0;
        let mut last = app.render().clone();
        for _ in 0..40 {
            app.advance(16);
            let now = app.render().clone();
            let same = (0..160).all(|y| (0..240).all(|x| now.rgb_at(x, y) == last.rgb_at(x, y)));
            pictures += usize::from(!same);
            last = now;
        }
        assert!(pictures > 30, "only {pictures} different pictures");
    }
}

/// The rows a text covers and how dark each column in them is.
fn letters(app: &mut TestApp, width: u32) -> Vec<Vec<u8>> {
    let pixels = app.render();
    (0..60)
        .map(|y| (0..width).map(|x| pixels.rgb_at(x, y)[1]).collect())
        .collect()
}

#[test]
fn moving_text_is_the_same_picture_at_every_whole_pixel() {
    // Up and across by a whole pixel in 100 ms: in between it steps, but what
    // is drawn at a whole pixel is what stood there before, one further.
    let mut app = TestApp::builder().size(240.0, 60.0).build(|_| {
        let x = Keyframes::new(ms(10_000), [(0.0, 0.0), (1.0, 100.0)]).play();
        column().padding(8.4).child(
            text("Shimmer\nillimit")
                .line_height(1.37)
                .translate_rx(move || (x.get(), 0.0)),
        )
    });
    let first = letters(&mut app, 240);
    for moved in 1..=20 {
        for _ in 0..4 {
            app.advance(25);
        }
        let now = letters(&mut app, 240);
        for (a, b) in first.iter().zip(&now) {
            assert_eq!(a[..200], b[moved..200 + moved], "after {moved} pixels");
        }
    }
}
