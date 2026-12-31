//! Frames from a picture in nine parts.

mod common;

use common::Harness;
use mara_scene::Op;
use mara_ui::Rect;
use mara_ui::prelude::*;

/// Nine fields of 4 pixels, each with a color of its own.
fn picture() -> Image {
    let pixels: Vec<u32> = (0..144)
        .map(|i| {
            let part = (i / 12 / 4) * 3 + (i % 12) / 4;
            0xff00_0000 | (part * 25 + 30) << 16 | (part * 7) << 8
        })
        .collect();
    Image::new(ImageId(77), (12, 12), 0, pixels)
}

/// Which of the nine parts shows at a pixel, if one shows unmixed.
fn part([r, g, _]: [u8; 3]) -> Option<u32> {
    (0..9).find(|part| [part * 25 + 30, part * 7] == [u32::from(r), u32::from(g)])
}

fn framed(scale: f32, frame: impl Fn(Element) -> Element + 'static) -> Harness {
    Harness::with(
        move |_| {
            let boxed = row().absolute().left(20.0).top(20.0).test_id("box");
            stack().full().bg(Color::WHITE).child(frame(boxed))
        },
        UiConfig {
            size: Size::new(160.0, 120.0),
            scale,
            ..UiConfig::default()
        },
    )
}

#[test]
fn corners_keep_their_size_and_no_seam_shows_at_any_scale() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        for repeat in [Repeat::Once, Repeat::Tile, Repeat::Round] {
            for (width, height) in [(61.0, 43.0), (100.0, 80.0), (9.0, 9.0)] {
                let mut ui = framed(scale, move |el| {
                    let frame = Frame::new(picture(), 4.0).sharp().repeat(repeat);
                    el.width(width).height(height).frame(frame)
                });
                let pixels = ui.render();
                let edge = |v: f32| (v * scale).round() as u32;
                let corner = (4.0 * scale).floor() as u32;
                let (left, right) = (edge(20.0), edge(20.0 + width));
                let (top, bottom) = (edge(20.0), edge(20.0 + height));
                for y in top..bottom {
                    for x in left..right {
                        let third = |v: u32, from: u32, to: u32| match v {
                            v if v < from + corner => 0,
                            v if v >= to - corner => 2,
                            _ => 1,
                        };
                        let expected = third(y, top, bottom) * 3 + third(x, left, right);
                        assert_eq!(
                            part(pixels.at(x, y)),
                            Some(expected),
                            "{x}, {y} of {width} x {height} at {scale}, {repeat:?}"
                        );
                    }
                }
                assert_eq!(pixels.at(left - 1, top), [255; 3]);
                assert_eq!(pixels.at(right, bottom - 1), [255; 3]);
            }
        }
    }
}

#[test]
fn a_frame_takes_no_room_but_follows_the_border() {
    let mut ui = framed(1.0, |el| {
        el.frame(Frame::new(picture(), 4.0))
            .padding(7.0)
            .child(row().size(30.0))
    });
    assert_eq!(ui.bounds("box"), Rect::new(20.0, 20.0, 44.0, 44.0));
    let mut bordered = framed(1.0, |el| {
        el.size(60.0)
            .border(10.0, Color::BLACK)
            .frame(Frame::new(picture(), 4.0).hollow())
    });
    let pixels = bordered.render();
    // The first part is now 10 wide, and no black line is left.
    assert_eq!(part(pixels.at(29, 29)), Some(0));
    assert_eq!(pixels.at(50, 50), [255; 3]);
    let lines = |ui: &mut Harness| {
        let ops = ui.frame().ops();
        ops.iter().any(|op| matches!(op, Op::Border(_)))
    };
    assert!(!lines(&mut bordered));
    let mut without = framed(1.0, |el| {
        el.size(60.0)
            .border(10.0, Color::BLACK)
            .frame(Frame::new(picture(), 4.0))
            .frame(None)
    });
    assert!(lines(&mut without));
    ui.frame();
}
