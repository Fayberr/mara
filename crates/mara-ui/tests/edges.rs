//! Lines around a box: outlines, border styles and fills.

mod common;

use common::Harness;
use mara_scene::{Brush, Op};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const LINE: Color = Color::hex(0x2563eb);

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
        .left(40.0)
        .top(40.0)
        .width(60.0)
        .height(40.0)
}

#[test]
fn an_outline_takes_no_room_and_keeps_its_distance() {
    for (scale, width, gap) in [(1.0, 3, 5), (1.25, 3, 6), (2.0, 6, 10)] {
        let mut ui = ui(scale, |_| {
            stack().full().bg(Color::WHITE).child(
                boxed()
                    .test_id("box")
                    .bg(Color::BLACK)
                    .outline(Outline::new(3.0, LINE).offset(5.0))
                    .child(row().grow(1.0).test_id("inside")),
            )
        });
        assert_eq!(ui.bounds("box"), Rect::new(40.0, 40.0, 60.0, 40.0));
        assert_eq!(ui.bounds("inside"), ui.bounds("box"));
        let pixels = ui.render();
        let y = (60.0 * scale) as u32;
        let edge = (40.0 * scale) as u32;
        let line = [0x25, 0x63, 0xeb];
        for x in edge - gap - width..edge - gap {
            assert_eq!(pixels.at(x, y), line, "scale {scale} at {x}");
        }
        assert_eq!(pixels.at(edge - gap - width - 1, y), [255; 3]);
        assert_eq!(pixels.at(edge - gap, y), [255; 3]);
        assert_eq!(pixels.at(edge, y), [0; 3]);
    }
}

#[test]
fn an_outline_lies_over_the_content_and_fades_in_and_out() {
    let on = Rc::new(Cell::new(None));
    let out = on.clone();
    let mut app = TestApp::builder().size(200.0, 160.0).build(move |cx| {
        let lit = cx.signal(false);
        out.set(Some(lit));
        let none = Outline::new(0.0, Color::TRANSPARENT);
        stack().full().bg(Color::WHITE).child(
            boxed()
                .transition(Transition::new([Prop::Outline], ms(100), Ease::LINEAR))
                .outline_rx(move || match lit.get() {
                    true => Outline::new(8.0, LINE).offset(-8.0),
                    false => none.clone(),
                })
                .child(row().grow(1.0).bg(Color::BLACK)),
        )
    });
    let borders = |app: &TestApp| -> Vec<(f32, Color)> {
        let ops = app.ui().scene().ops();
        ops.iter()
            .filter_map(|op| match op {
                Op::Border(b) => match &b.brushes[0] {
                    Brush::Solid(color) => Some((b.widths.top, *color)),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    };
    assert!(borders(&app).is_empty());
    let lit = on.get().expect("mounted");
    lit.set(true);
    app.advance(0);
    app.advance(50);
    let middle = borders(&app);
    assert_eq!(middle.len(), 1);
    assert!((middle[0].1.a - 0.5).abs() < 0.2, "{middle:?}");
    assert!((3.0..6.0).contains(&middle[0].0), "{middle:?}");
    app.advance(100);
    assert_eq!(borders(&app), [(8.0, LINE)]);
    // The last thing drawn, over the child.
    assert!(matches!(app.ui().scene().ops().last(), Some(Op::Border(_))));
    lit.set(false);
    app.settle();
    app.advance(200);
    assert!(borders(&app).is_empty());
    app.assert_idle();
}

#[test]
fn an_outline_shows_while_its_box_is_scrolled_out() {
    let mut app = TestApp::builder().size(200.0, 100.0).build(|_| {
        column()
            .full()
            .bg(Color::WHITE)
            .overflow_y(Overflow::Scroll)
            .scrollbar(false)
            .test_id("list")
            .child(row().shrink(0.0).height(50.0))
            .child(
                row()
                    .shrink(0.0)
                    .height(20.0)
                    .outline(Outline::new(4.0, LINE).offset(10.0)),
            )
            .child(row().shrink(0.0).height(400.0))
    });
    let shown = |app: &TestApp| {
        let ops = app.ui().scene().ops();
        ops.iter().any(|op| matches!(op, Op::Border(_)))
    };
    assert!(shown(&app));
    app.scroll(test_id("list"), -80.0);
    app.settle();
    assert!(shown(&app), "the line reaches 14 px below its box");
    app.scroll(test_id("list"), -10.0);
    app.settle();
    assert!(!shown(&app));
}
