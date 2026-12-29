//! Filled, outlined and shadowed text. `TestApp` also checks after every frame that
//! repainting only the damage gives the same pixels as a full repaint.

use mara_testing::{Pixels, TestApp};
use mara_ui::prelude::*;
use mara_ui::{Gradient, Image, ImageId};
use std::cell::Cell;
use std::rc::Rc;

const RED: Color = Color::hex(0xff0000);
const BLUE: Color = Color::hex(0x0000ff);

fn app(width: f32, height: f32, view: impl FnOnce(Scope) -> Element) -> TestApp {
    let mut app = TestApp::builder().size(width, height).build(view);
    app.render();
    app
}

fn count(pixels: &Pixels, x: std::ops::Range<u32>, test: impl Fn([u8; 3]) -> bool) -> usize {
    x.flat_map(|x| (0..pixels.height).map(move |y| (x, y)))
        .filter(|&(x, y)| test(pixels.rgb_at(x, y)))
        .count()
}

fn reddish(p: [u8; 3]) -> bool {
    p[0] > 180 && p[1] < 90 && p[2] < 90
}

fn blueish(p: [u8; 3]) -> bool {
    p[2] > 180 && p[0] < 90 && p[1] < 90
}

fn greenish(p: [u8; 3]) -> bool {
    p[1] > 110 && p[0] < 90 && p[2] < 90
}

fn dark(p: [u8; 3]) -> bool {
    p.iter().all(|&c| c < 90)
}

/// A line of capitals that fills the width.
fn heavy(content: &'static str) -> Element {
    text(content)
        .font_size(40.0)
        .font_weight(900)
        .line_height(LineHeight::Px(48.0))
}

fn halves() -> Gradient {
    linear_gradient(90.0, [(0.0, RED), (0.5, RED), (0.5, BLUE), (1.0, BLUE)])
}

#[test]
fn a_gradient_fills_the_letters_across_the_box_of_each_element() {
    let app = app(240.0, 100.0, |_| {
        column()
            .width(240.0)
            .text_fill(halves())
            .child(heavy("MMMMMM"))
            .child(heavy("MMM").width(120.0))
    });
    let p = app.pixels();
    assert!(count(p, 0..55, reddish) > 200);
    assert_eq!(count(p, 0..55, blueish), 0);
    // The second line's box is half as wide, so it turns blue at 60.
    let lower = |x: u32| (50..90).any(|y| blueish(p.rgb_at(x, y)));
    assert!((65..100).any(lower), "its own box");
    assert!(count(p, 130..220, blueish) > 100);
}

#[test]
fn a_color_set_later_or_below_wins_over_a_fill() {
    let app = app(240.0, 200.0, |_| {
        column()
            .width(240.0)
            .text_fill(BLUE)
            .child(heavy("MMM").color(RED))
            .child(heavy("MMM").text_fill(RED).color(Color::hex(0x008000)))
            .child(heavy("MMM").color(Color::hex(0x008000)).text_fill(RED))
            .child(heavy("MMM"))
    });
    let p = app.pixels();
    let row = |n: u32, test: fn([u8; 3]) -> bool| {
        (0..240).any(|x| (n * 48 + 4..n * 48 + 44).any(|y| test(p.rgb_at(x, y))))
    };
    assert!(row(0, reddish) && !row(0, blueish), "child color");
    assert!(row(1, greenish) && !row(1, reddish), "color after fill");
    assert!(row(2, reddish) && !row(2, greenish), "fill after color");
    assert!(row(3, blueish), "inherited fill");
}

#[test]
fn each_filled_span_gets_the_gradient_over_its_own_box() {
    let two = linear_gradient(90.0, [RED, BLUE]);
    let other = two.clone();
    let app = app(300.0, 60.0, move |_| {
        rich_text([
            span("MMM").fill(two),
            span(" "),
            span("MMM").fill(other).underline(),
        ])
        .font_size(32.0)
        .font_weight(900)
    });
    let p = app.pixels();
    let first_dark = |from: u32, test: fn([u8; 3]) -> bool| {
        (from..300).find(|&x| (0..60).any(|y| test(p.rgb_at(x, y))))
    };
    let start = first_dark(0, reddish).expect("red at the start");
    let blue = first_dark(0, blueish).expect("blue at the end of the first word");
    let again = first_dark(blue + 20, reddish).expect("red again for the second word");
    assert!(start < blue && blue < again, "{start} {blue} {again}");
}

#[test]
fn color_emoji_keep_their_colors_and_cast_a_one_color_shadow() {
    let app = app(100.0, 100.0, |_| {
        column().width(100.0).child(
            text("\u{1F600}")
                .font_size(32.0)
                .line_height(LineHeight::Px(40.0))
                .text_fill(BLUE)
                .text_shadow(Shadow::new(44.0, 44.0, 0.0, RED)),
        )
    });
    let p = app.pixels();
    let yellow = |x: u32, y: u32| {
        let c = p.rgb_at(x, y);
        c[0] > 200 && c[1] > 150 && c[2] < 120
    };
    assert!((0..40).any(|x| (0..40).any(|y| yellow(x, y))), "own colors");
    let shadow: Vec<[u8; 3]> = (44..90)
        .flat_map(|x| (44..90).map(move |y| (x, y)))
        .map(|(x, y)| p.rgb_at(x, y))
        .filter(|&c| c != [255, 255, 255])
        .collect();
    assert!(shadow.len() > 300, "a silhouette: {}", shadow.len());
    assert!(
        shadow.iter().all(|c| c[0] >= 250 && c[1] == c[2]),
        "only the shadow's color"
    );
}

#[test]
fn a_new_fill_or_a_live_picture_repaints_without_layout() {
    let photo = |revision: u64, color: u32| {
        Image::new(ImageId(7), (4, 4), revision, vec![0xff00_0000 | color; 16])
    };
    type Knob = Rc<Cell<Option<Signal<Image>>>>;
    let knob: Knob = Rc::default();
    let out = knob.clone();
    let mut app = app(200.0, 60.0, move |cx| {
        let fill = cx.signal(photo(0, 0xff0000));
        out.set(Some(fill));
        column()
            .width(200.0)
            .child(heavy("MMMM").text_fill_rx(fill))
    });
    assert!(count(app.pixels(), 0..200, reddish) > 200);
    let before = app.stats().layout_passes;
    knob.get().expect("mounted").set(photo(1, 0x0000ff));
    app.render();
    assert!(count(app.pixels(), 0..200, blueish) > 200);
    assert_eq!(count(app.pixels(), 0..200, reddish), 0);
    assert_eq!(app.stats().layout_passes, before);
}

#[test]
fn a_fill_moves_smoothly_from_the_text_color_and_stops() {
    let mut app = app(200.0, 60.0, |_| {
        column().width(200.0).child(
            heavy("MMMM")
                .color(RED)
                .test_id("word")
                .transition(Transition::new([Prop::Color], ms(100), Ease::LINEAR))
                .hover(|s| s.text_fill(BLUE).text_stroke((2.0, BLUE))),
        )
    });
    app.move_to(20.0, 24.0);
    app.advance(16);
    app.advance(50);
    app.render();
    let mixed = |p: [u8; 3]| (60..200).contains(&p[0]) && (60..200).contains(&p[2]) && p[1] < 60;
    assert!(count(app.pixels(), 0..200, mixed) > 100, "on the way");
    app.advance(200);
    app.settle();
    app.render();
    assert!(count(app.pixels(), 0..200, blueish) > 200);
    assert_eq!(count(app.pixels(), 0..200, reddish), 0);
    app.assert_idle();
}

#[test]
fn an_outline_alone_leaves_the_letter_hollow_and_width_zero_takes_it_away() {
    let app = app(200.0, 120.0, |_| {
        column()
            .width(200.0)
            .color(Color::TRANSPARENT)
            .text_stroke((2.0, Color::BLACK))
            .child(heavy("I"))
            .child(heavy("I").text_stroke((0.0, Color::BLACK)))
    });
    let p = app.pixels();
    let row: Vec<bool> = (0..40).map(|x| dark(p.rgb_at(x, 24))).collect();
    let edges = row.windows(2).filter(|w| !w[0] && w[1]).count();
    assert_eq!(edges, 2, "two thin walls: {row:?}");
    assert_eq!(count(p, 0..200, dark), count(p, 0..40, dark));
    assert!((48..96).all(|y| !(0..200).any(|x| dark(p.rgb_at(x, y)))));
}

#[test]
fn shadows_are_offset_copies_that_do_not_cast_each_other() {
    let app = app(240.0, 60.0, |_| {
        column().width(240.0).child(heavy("I").text_shadow([
            Shadow::new(40.0, 0.0, 0.0, RED),
            Shadow::new(90.0, 0.0, 0.0, BLUE),
        ]))
    });
    let p = app.pixels();
    assert!(count(p, 40..80, reddish) > 40);
    assert!(count(p, 90..130, blueish) > 40);
    assert_eq!(count(p, 130..240, |c| c != [255, 255, 255]), 0);
    let ops = app.scene().ops();
    assert!(
        !ops.iter()
            .any(|op| matches!(op, mara_scene::Op::PushLayer(_))),
        "no layer without a blur"
    );
}

#[test]
fn a_shadow_shows_when_its_text_is_out_of_sight_and_changes_repaint_cleanly() {
    type Knob = Rc<Cell<Option<Signal<f32>>>>;
    let knob: Knob = Rc::default();
    let out = knob.clone();
    let mut app = app(200.0, 100.0, move |cx| {
        let blur = cx.signal(0.0);
        out.set(Some(blur));
        column()
            .size(200.0)
            .height(100.0)
            .overflow(Overflow::Hidden)
            .child(
                heavy("MMM")
                    .margin_top(-60.0)
                    .color(Color::BLACK)
                    .text_stroke_rx(move || TextStroke::new(blur.get() / 2.0, RED))
                    .text_shadow_rx(move || Shadow::new(0.0, 80.0, blur.get(), BLUE)),
            )
    });
    assert!(count(app.pixels(), 0..200, blueish) > 100);
    let blur = knob.get().expect("mounted");
    for radius in [8.0, 3.0, 12.0, 0.0] {
        blur.set(radius);
        app.render();
    }
    assert!(count(app.pixels(), 0..200, blueish) > 100);
}

#[test]
fn selected_outlined_and_filled_text_stays_readable() {
    let highlight = Color::hex(0x1e3a8a);
    let select = move |view: fn() -> Element| {
        let mut app = app(200.0, 60.0, move |_| {
            column()
                .width(200.0)
                .selectable()
                .selection_color(highlight)
                .selection_text(Color::WHITE)
                .child(view())
        });
        app.click_at(20.0, 24.0);
        app.key("Ctrl+A");
        app.render();
        count(app.pixels(), 0..200, |p| p.iter().all(|&c| c > 220))
    };
    // A dark gradient cannot be read on dark blue, so the letters turn white.
    let dim = select(|| heavy("MMMM").text_fill(linear_gradient(90.0, [BLUE, Color::BLACK])));
    let outlined_dim = select(|| {
        heavy("MMMM")
            .color(Color::TRANSPARENT)
            .text_stroke((1.5, Color::BLACK))
    });
    // A light outline is readable as it is and stays hollow.
    let outlined_light = select(|| {
        heavy("MMMM")
            .color(Color::TRANSPARENT)
            .text_stroke((1.5, Color::WHITE))
    });
    let page = 200 * 60 - 200 * 48;
    assert!(dim - page > 1500, "{dim}");
    assert!(outlined_dim - page > 1500, "{outlined_dim}");
    assert!(
        outlined_light - page < outlined_dim - page,
        "{outlined_light}"
    );
}
