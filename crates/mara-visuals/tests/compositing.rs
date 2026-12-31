//! Effects with no browser picture to compare with.

use mara_visuals::{cases, image::Picture};

fn draw(id: &str) -> Picture {
    let case = cases::all()
        .expect("valid cases")
        .into_iter()
        .find(|case| case.id == id)
        .expect("case exists");
    let mut app = case.mount();
    Picture::from(app.render())
}

fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
    picture.pixels[(y * picture.size.0 + x) as usize].to_le_bytes()
}

#[test]
fn glass_bends_what_is_behind_it_near_its_edge_only() {
    let glass = draw("compositing-glass");
    // Below the pane the bars are untouched; (8 + 48, ..) starts a bar.
    // The pane spans 30..210; 70..170 keeps clear of its rounded ends.
    let changed = |y: u32| {
        (70..170)
            .filter(|&x| pixel(&glass, x, y) != pixel(&glass, x, 150))
            .count()
    };
    assert_eq!(changed(10), 0, "nothing changes outside");
    assert_eq!(changed(80), 0, "the flat middle shows it unchanged");
    assert!(changed(36) > 30, "the rim bends the bars");
}

#[test]
fn noise_grains_the_pane_more_when_it_is_stronger() {
    let grain = draw("compositing-noise");
    let spread = |left: u32| {
        let values: Vec<u8> = (left..left + 80)
            .flat_map(|x| (26..74).map(move |y| (x, y)))
            .map(|(x, y)| pixel(&grain, x, y)[0])
            .collect();
        let max = values.iter().max().copied().unwrap_or(0);
        max - values.iter().min().copied().unwrap_or(0)
    };
    let (weak, strong) = (spread(24), spread(134));
    assert!(weak > 4 && strong > weak * 2, "{weak} and {strong}");
    assert_eq!(pixel(&grain, 5, 50), pixel(&grain, 120, 50));
}

#[test]
fn switching_isolation_repaints_the_pixels_that_change_blending() {
    use mara_testing::TestApp;
    use mara_ui::prelude::*;

    for scale in [1.0, 1.25] {
        let color = Color::hex(0x80c0e0);
        let mut app = TestApp::builder()
            .size(120.0, 80.0)
            .scale(scale)
            .verify_damage(true)
            .build(|cx| {
                let isolated = cx.signal(false);
                column()
                    .bg(Color::hex(0x804020))
                    .child(
                        row()
                            .size(64.0)
                            .isolate_rx(isolated)
                            .child(row().size(40.0).bg(color).blend(BlendMode::Multiply)),
                    )
                    .on_click(move || isolated.update(|current| *current = !*current))
            });
        let at = (20.0 * scale) as u32;
        let outside = (90.0 * scale) as u32;
        assert_eq!(app.render().rgb_at(at, at), [64, 48, 28]);
        app.click_at(90.0, 20.0);
        assert_eq!(app.render().rgb_at(at, at), [128, 192, 224]);
        assert_eq!(app.render().rgb_at(outside, at), [128, 64, 32]);
        app.click_at(90.0, 20.0);
        assert_eq!(app.render().rgb_at(at, at), [64, 48, 28]);
    }
}

#[test]
fn sepia_transitions_on_content_and_backdrop_match_full_repaints() {
    use mara_testing::TestApp;
    use mara_ui::prelude::*;

    for scale in [1.0, 1.25] {
        let size = (96.0, 80.0);
        let mut app = TestApp::builder()
            .size(size.0, size.1)
            .scale(scale)
            .verify_damage(true)
            .build(|cx| {
                let on = cx.signal(false);
                let sepia = move || Filter::Sepia(if on.get() { 1.0 } else { 0.0 });
                stack()
                    .bg(Color::hex(0x5084bc))
                    .child(
                        row()
                            .size(32.0)
                            .bg(Color::hex(0x5084bc))
                            .filter_rx(sepia)
                            .transition(Transition::new([Prop::Filter], ms(100), Ease::LINEAR)),
                    )
                    .child(
                        row()
                            .absolute()
                            .left(48.0)
                            .size(32.0)
                            .backdrop_filter_rx(sepia)
                            .transition(Transition::new(
                                [Prop::BackdropFilter],
                                ms(100),
                                Ease::LINEAR,
                            )),
                    )
                    .on_click(move || on.set(true))
            });
        let at = |x: f32, image: &mara_testing::Pixels| {
            image.rgb_at((x * scale) as u32, (12.0 * scale) as u32)
        };
        let matched = |expected, image: &mara_testing::Pixels| {
            assert_eq!(at(12.0, image), expected);
            assert_eq!(at(60.0, image), expected);
        };
        matched([80, 132, 188], app.render());
        app.click_at(90.0, 60.0);
        app.advance(50);
        matched([124, 141, 152], app.render());
        app.advance(50);
        matched([168, 150, 117], app.render());
    }
}

/// Red and blue change places, and so much alpha is added everywhere.
fn swap(alpha: f32) -> mara_ui::Filter {
    mara_ui::Filter::Matrix(mara_ui::RgbaMatrix::new([
        [0.0, 0.0, 1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0, alpha],
    ]))
}

#[test]
fn a_matrix_moves_from_nothing_on_content_and_on_what_is_behind() {
    use mara_testing::TestApp;
    use mara_ui::prelude::*;

    for scale in [1.0, 1.25] {
        let mut app = TestApp::builder()
            .size(140.0, 80.0)
            .scale(scale)
            .verify_damage(true)
            .build(|cx| {
                let on = cx.signal(false);
                let filters = move |alpha: f32| {
                    move || match on.get() {
                        true => Filters::from(swap(alpha)),
                        false => Filters::default(),
                    }
                };
                let glide = |prop| Transition::new([prop], ms(100), Ease::LINEAR);
                stack()
                    .bg(Color::hex(0x5084bc))
                    .child(
                        row()
                            .size(32.0)
                            .bg(Color::hex(0x5084bc))
                            .filter_rx(filters(0.0))
                            .transition(glide(Prop::Filter)),
                    )
                    .child(
                        row()
                            .absolute()
                            .left(48.0)
                            .size(32.0)
                            .backdrop_filter_rx(filters(0.0))
                            .transition(glide(Prop::BackdropFilter)),
                    )
                    // Nothing is drawn in this one: the filter fills it with black.
                    .child(
                        row()
                            .absolute()
                            .left(96.0)
                            .size(32.0)
                            .filter_rx(filters(1.0))
                            .transition(glide(Prop::Filter)),
                    )
                    .on_click(move || on.set(true))
            });
        let check = |app: &mut TestApp, expected: [u8; 3], empty: [u8; 3]| {
            let image = app.render();
            let at = |x: f32| image.rgb_at((x * scale) as u32, (12.0 * scale) as u32);
            assert_eq!([at(12.0), at(60.0), at(108.0)], [expected, expected, empty]);
        };
        check(&mut app, [80, 132, 188], [80, 132, 188]);
        app.click_at(136.0, 60.0);
        app.advance(50);
        check(&mut app, [134, 132, 134], [40, 66, 94]);
        app.advance(50);
        check(&mut app, [188, 132, 80], [0, 0, 0]);
    }
}
