//! Several backgrounds on one box.

mod common;

use common::Harness;
use mara_scene::{Brush, Op};
use mara_testing::TestApp;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const RED: Color = Color::hex(0xff0000);
const GREEN: Color = Color::hex(0x00ff00);
const BLUE: Color = Color::hex(0x0000ff);

fn ui(scale: f32, root: impl FnOnce(Scope) -> Element + 'static) -> Harness {
    Harness::with(
        root,
        UiConfig {
            size: Size::new(200.0, 160.0),
            scale,
            ..UiConfig::default()
        },
    )
}

fn boxed() -> Element {
    row()
        .absolute()
        .left(20.0)
        .top(20.0)
        .width(80.0)
        .height(60.0)
}

#[test]
fn layers_fill_their_part_of_the_box_without_gaps() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut ui = ui(scale, |_| {
            stack().full().bg(Color::WHITE).child(
                boxed().border(4.0, Color::BLACK).padding(8.0).bg([
                    BgLayer::new(RED).area(BoxArea::Content),
                    BgLayer::new(GREEN).area(BoxArea::Padding),
                    BgLayer::new(BLUE),
                ]),
            )
        });
        let pixels = ui.render();
        let y = (50.0 * scale) as u32;
        let mut runs: Vec<([u8; 3], u32)> = Vec::new();
        for x in 0..(120.0 * scale) as u32 {
            match runs.last_mut() {
                Some((color, n)) if *color == pixels.at(x, y) => *n += 1,
                _ => runs.push((pixels.at(x, y), 1)),
            }
        }
        let colors: Vec<[u8; 3]> = runs.iter().map(|run| run.0).collect();
        let (white, black, green, red) = ([255; 3], [0; 3], [0, 255, 0], [255, 0, 0]);
        assert_eq!(
            colors,
            [white, black, green, red, green, black, white],
            "scale {scale}"
        );
        assert_eq!(runs[1].1, (4.0 * scale) as u32);
        assert_eq!(runs[2].1, (8.0 * scale) as u32, "scale {scale}");
    }
}

#[test]
fn a_repeated_gradient_is_one_pattern_and_tiles_apart_are_pictures() {
    let ops = |repeat| {
        let mut ui = ui(1.0, move |_| {
            let fade = linear_gradient(90.0, [RED, BLUE]);
            boxed().bg(BgLayer::new(fade)
                .size(11.0, 11.0)
                .place(0.0, 0.0)
                .repeat(repeat))
        });
        ui.frame().ops().to_vec()
    };
    let tiled = ops(Repeat::Tile);
    assert!(
        matches!(&tiled[..], [Op::Rect(op)] if matches!(op.brush, Brush::Image(_))),
        "{tiled:?}"
    );
    let apart = ops(Repeat::Space);
    let pictures = apart.iter().filter(|op| matches!(op, Op::Image(_)));
    assert_eq!(pictures.count(), 7 * 5);
}

#[test]
fn a_plain_background_and_layers_replace_each_other() {
    let which = Rc::new(Cell::new(None));
    let out = which.clone();
    let mut app = TestApp::builder().size(200.0, 160.0).build(move |cx| {
        let on = cx.signal(false);
        out.set(Some(on));
        boxed()
            .bg([BgLayer::new(GREEN).size(10.0, 10.0), BgLayer::new(RED)])
            .bg_rx(move || match on.get() {
                true => Backgrounds::from([BgLayer::new(BLUE).size(20.0, 20.0)]),
                false => Backgrounds::from(RED),
            })
    });
    let rects = |app: &TestApp| common::rects(app.scene());
    assert_eq!(rects(&app), [(Rect::new(20.0, 20.0, 80.0, 60.0), RED)]);
    which.get().expect("mounted").set(true);
    app.settle();
    assert_eq!(rects(&app), [(Rect::new(50.0, 40.0, 20.0, 20.0), BLUE)]);
    which.get().expect("mounted").set(false);
    app.settle();
    assert_eq!(rects(&app), [(Rect::new(20.0, 20.0, 80.0, 60.0), RED)]);
    app.assert_idle();
}

#[test]
fn a_huge_number_of_tiles_stays_a_few_operations() {
    let mut ui = ui(1.0, |_| {
        column().full().bg([
            BgLayer::new(GREEN).size(1.0, 0.7).repeat(Repeat::Space),
            BgLayer::new(linear_gradient(0.0, [RED, BLUE]))
                .size(1.5, 0.0)
                .repeat(Repeat::Tile),
            BgLayer::new(linear_gradient(0.0, [RED, BLUE]))
                .size(0.001, 0.3)
                .repeat(Repeat::Round),
        ])
    });
    assert!(ui.frame().ops().len() <= 4);
}
