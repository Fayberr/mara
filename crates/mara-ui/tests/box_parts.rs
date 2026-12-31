//! A caption in the border of a box, and boxes cut to what another element paints.

mod common;

use common::Harness;
use mara_types::{Modifiers, Rect};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

fn block(id: &'static str, width: f32, height: f32) -> Element {
    row().test_id(id).width(width).height(height).shrink(0.0)
}

#[test]
fn a_caption_stands_on_the_line_and_the_content_begins_below_it() {
    for (align, direction, x) in [
        (Align::Start, Direction::LeftToRight, 12.0),
        (Align::Center, Direction::LeftToRight, 80.0),
        (Align::End, Direction::LeftToRight, 148.0),
        (Align::Start, Direction::RightToLeft, 148.0),
        (Align::End, Direction::RightToLeft, 12.0),
    ] {
        let mut ui = Harness::new(move |_| {
            column().bg(Color::WHITE).align(Align::Start).child(
                column()
                    .test_id("box")
                    .direction(direction)
                    .width(200.0)
                    .border(2.0, Color::BLACK)
                    .padding(10.0)
                    .border_caption(align, block("caption", 40.0, 20.0))
                    .child(block("content", 30.0, 30.0)),
            )
        });
        assert_eq!(ui.bounds("caption"), Rect::new(x, 0.0, 40.0, 20.0));
        assert_eq!(ui.bounds("content").y, 30.0);
        assert_eq!(ui.bounds("box").height, 72.0);
        let pixels = ui.render();
        let dark = |x: f32, y: u32| pixels.at(x as u32, y)[0] < 128;
        // The line is there right up to the caption, and nothing is above or below it.
        assert!(dark(60.0, 9) && dark(60.0, 10) && !dark(60.0, 8) && !dark(60.0, 11));
        assert!(!dark(x, 9) && !dark(x + 39.0, 9));
        assert!(dark(0.0, 40) && dark(100.0, 70));
    }
}

#[test]
fn a_box_grows_with_its_caption_and_keeps_code_order() {
    let mut ui = Harness::new(|cx| {
        let long = cx.signal(false);
        column().align(Align::Start).child(
            column()
                .test_id("box")
                .border(1.0, Color::BLACK)
                .child(block("a", 20.0, 10.0).focusable(true).on_click(move || {
                    long.set(true);
                }))
                .border_caption(
                    Align::Start,
                    row()
                        .test_id("caption")
                        .focusable(true)
                        .width_rx(move || if long.get() { 90.0 } else { 40.0 })
                        .height(11.0),
                ),
        )
    });
    assert_eq!(ui.bounds("box"), Rect::new(0.0, 0.0, 42.0, 22.0));
    ui.key(mara_types::Key::Tab, Modifiers::NONE);
    assert_eq!(ui.ui.focused(), ui.ui.find("caption"));
    ui.click_at(5.0, 15.0);
    ui.frame();
    assert_eq!(ui.bounds("box").width, 92.0);
}

#[test]
fn a_box_shows_only_where_its_shape_is_and_takes_clicks_everywhere() {
    let state = Rc::new(Cell::new(None));
    let (out, clicks) = (state.clone(), Rc::new(Cell::new(0)));
    let count = clicks.clone();
    let mut ui = Harness::new(move |cx| {
        let (left, content) = (cx.signal(10.0), cx.signal(Color::BLACK));
        out.set(Some((left, content)));
        stack().full().bg(Color::WHITE).child(
            stack()
                .test_id("box")
                .width(100.0)
                .height(40.0)
                .on_click(move || count.set(count.get() + 1))
                .child(row().bg_rx(content))
                .cut_to(
                    stack().child(
                        row()
                            .absolute()
                            .left_rx(left)
                            .top(10.0)
                            .size(20.0)
                            .bg(Color::hex(0xff0000)),
                    ),
                ),
        )
    });
    assert_eq!(ui.bounds("box").height, 40.0);
    let pixels = ui.render();
    assert_eq!(pixels.at(20, 20), [0; 3]);
    assert_eq!(pixels.at(50, 20), [255; 3]);
    assert_eq!(pixels.at(20, 5), [255; 3]);
    ui.click_at(60.0, 5.0);
    assert_eq!(clicks.get(), 1);
    let (left, content) = state.get().expect("mounted");
    left.set(40.0);
    content.set(Color::hex(0x0000ff));
    ui.frame();
    let pixels = ui.render();
    assert_eq!(pixels.at(20, 20), [255; 3]);
    assert_eq!(pixels.at(50, 20), [0, 0, 255]);
}

#[test]
fn pictures_and_videos_are_cut_as_well() {
    use mara_ui::{VideoFrame, VideoPlane, VideoSource};
    let frame = |[r, g, b]: [u8; 3]| {
        let data: Vec<u8> = [b, g, r, 255].repeat(64);
        VideoFrame::bgra(8, 8, VideoPlane::new(data, 32)).expect("a whole picture")
    };
    let source = VideoSource::new();
    source.push(frame([0, 200, 0]));
    let shown = source.clone();
    let mut ui = Harness::new(move |_| {
        let picture = Image::from_straight_rgba8(1, 1, &[200, 0, 0, 255]).expect("a picture");
        let half = || row().child(row().width(20.0).bg(Color::BLACK));
        column()
            .full()
            .bg(Color::WHITE)
            .align(Align::Start)
            .child(stack().child(image(picture).size(40.0)).cut_to(half()))
            .child(stack().child(video(&shown).size(40.0)).cut_to(half()))
    });
    ui.frame();
    let pixels = ui.render();
    assert_eq!(pixels.at(10, 20), [200, 0, 0]);
    assert_eq!(pixels.at(30, 20), [255; 3]);
    assert_eq!(pixels.at(10, 60), [0, 200, 0]);
    assert_eq!(pixels.at(30, 60), [255; 3]);
    source.push(frame([0, 0, 200]));
    ui.frame();
    let pixels = ui.render();
    assert_eq!(pixels.at(10, 60), [0, 0, 200]);
    assert_eq!(pixels.at(30, 60), [255; 3]);
}
