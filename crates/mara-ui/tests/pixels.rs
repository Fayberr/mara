//! What actually lands on the screen: the scene drawn by the CPU renderer, at
//! scale 1.0 and 1.25.

mod common;

use common::{Harness, Pixels};
use mara_ui::prelude::*;
use mara_ui::{Glass, Rect, UiConfig};

const RED: Color = Color::hex(0xff0000);
const BLUE: Color = Color::hex(0x0000ff);
const SCALES: [f32; 2] = [1.0, 1.25];
const WHITE: [u8; 3] = [255, 255, 255];

fn draw(root: fn() -> Element, scale: f32) -> (Harness, Pixels) {
    let mut ui = Harness::with(
        move |_| root(),
        UiConfig {
            size: Size::new(160.0, 120.0),
            scale,
            ..UiConfig::default()
        },
    );
    let pixels = ui.render();
    (ui, pixels)
}

fn dark(color: [u8; 3]) -> bool {
    color.iter().all(|&c| c < 120)
}

fn close(a: [u8; 3], b: [u8; 3], by: u8) -> bool {
    a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= by)
}

#[test]
fn text_is_visible_where_it_was_laid_out() {
    fn view() -> Element {
        column()
            .align(Align::Start)
            .padding(20.0)
            .child(text("HIM").font_size(32.0).test_id("word"))
    }
    for scale in SCALES {
        let (ui, pixels) = draw(view, scale);
        let word = ui.bounds("word");
        assert!(pixels.any(word, scale, dark), "scale {scale}");
        // Nothing is drawn outside its box, in any direction.
        let outside = [
            Rect::new(0.0, 0.0, 160.0, word.y - 1.0),
            Rect::new(0.0, word.bottom() + 1.0, 160.0, 120.0 - word.bottom() - 1.0),
            Rect::new(0.0, 0.0, word.x - 1.0, 120.0),
            Rect::new(word.right() + 1.0, 0.0, 160.0 - word.right() - 1.0, 120.0),
        ];
        for area in outside {
            assert!(!pixels.any(area, scale, |c| c != WHITE), "{scale} {area:?}");
        }
    }
}

#[test]
fn underline_and_strikethrough_are_drawn() {
    fn view() -> Element {
        column().align(Align::Start).padding(20.0).child(
            rich_text([
                span("      ").underline().color(RED),
                span("      ").strikethrough().color(BLUE),
            ])
            .font_size(24.0)
            .test_id("line"),
        )
    }
    for scale in SCALES {
        let (ui, pixels) = draw(view, scale);
        let line = ui.bounds("line");
        let half = line.width / 2.0;
        let left = Rect::new(line.x, line.y, half - 1.0, line.height);
        let right = Rect::new(line.x + half + 1.0, line.y, half - 2.0, line.height);
        let red = |c: [u8; 3]| c[0] > 200 && c[1] < 100;
        let blue = |c: [u8; 3]| c[2] > 200 && c[0] < 100;
        assert!(pixels.any(left, scale, red), "scale {scale}");
        assert!(pixels.any(right, scale, blue), "scale {scale}");
        // The underline sits below the strikethrough.
        let top_half = Rect::new(line.x, line.y, line.width, line.height / 2.0);
        assert!(!pixels.any(top_half, scale, red), "scale {scale}");
    }
}

#[test]
fn rounded_clips_round_the_content() {
    fn view() -> Element {
        column().align(Align::Start).padding(10.0).child(
            column()
                .size(80.0)
                .radius(40.0)
                .overflow(Overflow::Hidden)
                .child(row().height(80.0).shrink(0.0).bg(RED)),
        )
    }
    for scale in SCALES {
        let (_, pixels) = draw(view, scale);
        assert_eq!(pixels.logical(50.0, 50.0, scale), [255, 0, 0]);
        assert_eq!(pixels.logical(50.0, 11.5, scale), [255, 0, 0]);
        for (x, y) in [(12.0, 12.0), (87.0, 12.0), (12.0, 87.0), (87.0, 87.0)] {
            assert_eq!(
                pixels.logical(x, y, scale),
                WHITE,
                "corner {x} {y} at {scale}"
            );
        }
    }
}

#[test]
fn shadows_fade_away_from_the_box() {
    fn view() -> Element {
        column().align(Align::Start).padding(30.0).child(
            row().size(40.0).bg(Color::WHITE).shadow(Shadow::new(
                0.0,
                8.0,
                16.0,
                Color::rgba8(0, 0, 0, 160),
            )),
        )
    }
    for scale in SCALES {
        let (_, pixels) = draw(view, scale);
        let below = |d: f32| pixels.logical(50.0, 70.0 + d, scale)[0];
        assert_eq!(
            pixels.logical(50.0, 50.0, scale),
            WHITE,
            "the box covers it"
        );
        assert!(below(2.0) < 180, "{}", below(2.0));
        assert!(below(2.0) < below(8.0) && below(8.0) < below(14.0));
        assert!(below(30.0) > 250, "{}", below(30.0));
        // Shifted down: darker below than above.
        assert!(below(4.0) < pixels.logical(50.0, 26.0, scale)[0]);
    }
}

#[test]
fn layer_opacity_fades_the_group_as_a_whole() {
    fn view() -> Element {
        stack()
            .align(Align::Start)
            .justify_items(Align::Start)
            .child(
                stack()
                    .align(Align::Start)
                    .justify_items(Align::Start)
                    .opacity(0.5)
                    .margin((10.0, 10.0))
                    .child(row().size(60.0).bg(RED))
                    .child(row().size(30.0).bg(RED)),
            )
    }
    for scale in SCALES {
        let (_, pixels) = draw(view, scale);
        let single = pixels.logical(60.0, 50.0, scale);
        let overlap = pixels.logical(20.0, 20.0, scale);
        assert!(close(single, [255, 128, 128], 2), "{single:?}");
        // The two red boxes do not add up where they overlap.
        assert_eq!(single, overlap);
    }
}

#[test]
fn glass_blurs_what_is_behind_it() {
    fn view() -> Element {
        stack()
            .child(
                row()
                    .child(row().width(80.0).bg(Color::BLACK))
                    .child(row().width(80.0).bg(Color::WHITE)),
            )
            .child(
                row()
                    .absolute()
                    .left(40.0)
                    .top(20.0)
                    .size(80.0)
                    .radius(16.0)
                    .backdrop_blur(10.0)
                    .glass(Glass {
                        refraction: 6.0,
                        thickness: 10.0,
                        rim_light: 0.4,
                        ..Glass::default()
                    }),
            )
    }
    for scale in SCALES {
        let (_, pixels) = draw(view, scale);
        // Sharp outside the panel.
        assert_eq!(pixels.logical(78.0, 10.0, scale), [0, 0, 0]);
        assert_eq!(pixels.logical(82.0, 10.0, scale), WHITE);
        // Mixed under it, getting lighter from the black side to the white one.
        let at = |x: f32| pixels.logical(x, 60.0, scale)[0];
        assert!((90..=165).contains(&at(80.0)), "{}", at(80.0));
        assert!(at(70.0) < at(80.0) && at(80.0) < at(90.0));
        assert!(at(70.0) > 0 && at(90.0) < 255);
    }
}

#[test]
fn inline_elements_are_drawn_between_the_words() {
    fn view() -> Element {
        column().align(Align::Start).padding(10.0).child(
            rich_text([
                span("aa "),
                inline(row().size(12.0).bg(RED).test_id("square")),
                span(" bb"),
            ])
            .font_size(16.0)
            .test_id("line"),
        )
    }
    for scale in SCALES {
        let (ui, pixels) = draw(view, scale);
        let square = ui.bounds("square");
        let line = ui.bounds("line");
        let center = square.center();
        assert_eq!(pixels.logical(center.x, center.y, scale), [255, 0, 0]);
        let before = Rect::new(line.x, line.y, square.x - line.x - 1.0, line.height);
        let after = Rect::new(
            square.right() + 1.0,
            line.y,
            line.right() - square.right() - 1.0,
            line.height,
        );
        assert!(pixels.any(before, scale, dark) && pixels.any(after, scale, dark));
    }
}
