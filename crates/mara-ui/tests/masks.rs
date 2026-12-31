//! Masks made of tiles: what they cost to keep, how they change and what they cut.

use mara_testing::{Damage, TestApp, test_id};
use mara_ui::prelude::*;

const WHITE: [u8; 3] = [255; 3];
const BLUE: [u8; 3] = [0, 0, 255];

fn app(scale: f32, view: impl FnOnce(Scope) -> Element + 'static) -> TestApp {
    TestApp::builder()
        .size(120.0, 80.0)
        .scale(scale)
        .verify_damage(true)
        .build(move |cx| stack().bg(Color::WHITE).child(view(cx)))
}

fn blue() -> Element {
    row().size(40.0).bg(Color::hex(0x0000ff))
}

fn solid() -> BgLayer {
    BgLayer::new(Color::BLACK)
}

/// Two dots in a row, as a gradient, which is drawn as a picture.
fn dots() -> BgLayer {
    let dot = [
        (0.0, Color::BLACK),
        (0.5, Color::BLACK),
        (0.5, Color::TRANSPARENT),
        (1.0, Color::TRANSPARENT),
    ];
    BgLayer::new(linear_gradient(90.0, dot))
        .size(20.0, 20.0)
        .place(0.0, 0.0)
        .repeat(Repeat::Tile)
}

#[test]
fn masks_change_in_place_and_an_unchanged_one_repaints_nothing() {
    for scale in [1.0, 1.25] {
        let mut app = app(scale, |cx| {
            let step = cx.signal(0);
            let other = cx.signal(false);
            stack()
                .child(blue().mask_rx(move || {
                    match step.get() {
                        0 => Backgrounds::from(dots()),
                        1 => [
                            solid().size(10.0, 10.0).place(0.0, 0.0),
                            dots().place(10.0, 0.0),
                        ]
                        .into(),
                        2 => Color::BLACK.into(),
                        _ => Vec::<BgLayer>::new().into(),
                    }
                }))
                .child(
                    row()
                        .absolute()
                        .left(100.0)
                        .size(10.0)
                        .bg_rx(move || {
                            if other.get() {
                                Color::BLACK
                            } else {
                                Color::WHITE
                            }
                        })
                        .on_click(move || other.update(|v| *v = !*v)),
                )
                .on_click(move || {
                    if !other.get_untracked() {
                        step.update(|v| *v += 1);
                    }
                })
        });
        let at = |app: &mut TestApp, expected: [[u8; 3]; 3]| {
            let image = app.render();
            let px = |x: f32| image.rgb_at((x * scale) as u32, (5.0 * scale) as u32);
            assert_eq!([px(5.0), px(15.0), px(25.0)], expected);
        };
        at(&mut app, [BLUE, WHITE, BLUE]);
        app.click_at(60.0, 60.0);
        at(&mut app, [BLUE, BLUE, WHITE]);
        app.click_at(60.0, 60.0);
        at(&mut app, [BLUE; 3]);
        app.click_at(60.0, 60.0);
        at(&mut app, [BLUE; 3]);
    }
}

#[test]
fn a_change_elsewhere_leaves_a_mask_of_pictures_alone() {
    let mut app = app(1.0, |cx| {
        let on = cx.signal(false);
        stack().child(blue().mask(dots())).child(
            row()
                .absolute()
                .left(100.0)
                .size(10.0)
                .bg_rx(move || if on.get() { Color::BLACK } else { Color::WHITE })
                .on_click(move || on.set(true)),
        )
    });
    app.render();
    app.click_at(105.0, 5.0);
    let damaged: u64 = match app.last_damage() {
        Damage::Rects(rects) => rects.iter().map(|r| r.width as u64 * r.height as u64).sum(),
        other => panic!("{other:?}"),
    };
    assert!(damaged <= 200, "{damaged}");
}

#[test]
fn a_mask_ends_at_the_box_and_turns_and_scrolls_with_it() {
    let mut app = app(1.0, |_| {
        stack()
            .width(100.0)
            .height(60.0)
            .overflow_y(Overflow::Scroll)
            .test_id("list")
            .child(
                column().shrink(0.0).height(200.0).padding(10.0).child(
                    row()
                        .size(20.0)
                        .mask(solid().size(20.0, 10.0).place(0.0, 0.0))
                        .rotate(180.0)
                        // Larger than the box: the rest is cut.
                        .child(blue().shrink(0.0)),
                ),
            )
    });
    let row_of = |app: &mut TestApp, x: u32| {
        let image = app.render();
        (0..50)
            .filter(|&y| image.rgb_at(x, y) == BLUE)
            .collect::<Vec<_>>()
    };
    // Turned around, the upper half of the box is the lower one.
    assert_eq!(row_of(&mut app, 15), (20..30).collect::<Vec<_>>());
    assert!(row_of(&mut app, 5).is_empty() && row_of(&mut app, 35).is_empty());
    app.scroll(test_id("list"), (0.0, -7.0));
    assert_eq!(row_of(&mut app, 15), (13..23).collect::<Vec<_>>());
}

#[test]
fn a_hidden_element_still_masks_the_child_that_shows() {
    let mut app = app(1.0, |_| {
        row()
            .size(40.0)
            .visible(false)
            .bg(Color::BLACK)
            .mask(solid().size(20.0, 40.0).place(0.0, 0.0))
            .child(blue().visible(true))
    });
    let image = app.render();
    assert_eq!([10, 30].map(|x| image.rgb_at(x, 10)), [BLUE, WHITE]);
}

#[test]
fn brightness_and_alpha_agree_where_they_mean_the_same() {
    let gray = BgLayer::new(Color::hex(0x808080)).by_brightness();
    let faint = BgLayer::new(Color::rgba8(0, 0, 0, 0x80));
    let mut pixels = [gray, faint].map(|mask| {
        let mut app = app(1.0, move |_| blue().mask(mask).filter(Filter::Blur(3.0)));
        let image = app.render();
        // The mask comes after the blur, so its edge is hard.
        assert_eq!(image.rgb_at(20, 41), WHITE);
        image.rgb_at(20, 20)
    });
    pixels.sort();
    assert!(pixels[0][0].abs_diff(pixels[1][0]) <= 1, "{pixels:?}");
    assert!(pixels[0][0].abs_diff(127) <= 1, "{pixels:?}");
}
