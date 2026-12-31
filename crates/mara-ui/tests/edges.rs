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

fn frame(border: impl Fn(Element) -> Element + 'static) -> Harness {
    ui(1.0, move |_| {
        stack().full().bg(Color::WHITE).child(border(boxed()))
    })
}

#[test]
fn dashes_run_around_the_box_and_come_back() {
    let dashed = |by: f32| {
        let mut ui = frame(move |el| {
            el.border(4.0, LINE)
                .border_style(BorderStyle::Dashed)
                .border_dash_offset(by)
        });
        let pixels = ui.render();
        (0..200 * 160)
            .map(|i| pixels.at(i % 200, i / 200))
            .collect::<Vec<_>>()
    };
    // The middle of the line is 184 px long, which makes 15 dashes.
    let period = 184.0 / 15.0;
    let rest = dashed(0.0);
    assert_ne!(rest, dashed(period / 2.0));
    // To a level, because the offset is not a whole number.
    let same = |a: &[[u8; 3]], b: &[[u8; 3]]| {
        let near = |(a, b): (&u8, &u8)| a.abs_diff(*b) <= 2;
        a.iter().zip(b).all(|(a, b)| a.iter().zip(b).all(near))
    };
    assert!(same(&rest, &dashed(period)));
    assert!(same(&rest, &dashed(-3.0 * period)));
    // Forward is clockwise: the first dash starts at the corner and moves right.
    let row = |all: &[[u8; 3]], x: usize| all[42 * 200 + x] == [0x25, 0x63, 0xeb];
    assert!(row(&rest, 43) && !row(&rest, 52));
    let moved = dashed(4.0);
    assert!(row(&moved, 47) && row(&moved, 52) && !row(&moved, 44));
}

#[test]
fn a_border_fill_blends_with_a_color_and_gives_way_to_a_later_one() {
    let brush = |ui: &mut Harness| -> Option<Brush> {
        ui.frame().ops().iter().find_map(|op| match op {
            Op::Border(op) => Some(op.brushes[0].clone()),
            _ => None,
        })
    };
    let fill = || linear_gradient(0.0, [Color::BLACK, Color::WHITE]);
    let mut ui = frame(move |el| el.border(3.0, LINE).border_fill(fill()));
    assert!(matches!(brush(&mut ui), Some(Brush::Linear(_))));
    let mut ui = frame(move |el| el.border_fill(fill()).border(3.0, LINE));
    assert_eq!(brush(&mut ui), Some(Brush::Solid(LINE)));

    let on = Rc::new(Cell::new(None));
    let out = on.clone();
    let mut app = TestApp::builder().size(200.0, 160.0).build(move |cx| {
        let lit = cx.signal(false);
        out.set(Some(lit));
        boxed()
            .border_width(3.0)
            .transition(Transition::new([Prop::Border], ms(100), Ease::LINEAR))
            .border_fill_rx(move || {
                let end = if lit.get() {
                    Color::WHITE
                } else {
                    Color::BLACK
                };
                linear_gradient(0.0, [Color::BLACK, end])
            })
    });
    on.get().expect("mounted").set(true);
    app.advance(0);
    app.advance(50);
    let end = app.scene().ops().iter().find_map(|op| match op {
        Op::Border(op) => match &op.brushes[0] {
            Brush::Linear(g) => Some(g.stops[1].color.r),
            _ => None,
        },
        _ => None,
    });
    assert!(end.is_some_and(|r| (0.3..0.7).contains(&r)), "{end:?}");
}

#[test]
fn every_style_paints_inside_its_own_border_and_nowhere_else() {
    use BorderStyle as S;
    let styles = [S::Double, S::Groove, S::Ridge, S::Inset, S::Outset];
    for (style, widths, radius) in styles.iter().flat_map(|s| {
        [
            (*s, (1.0, 9.0, 4.0, 0.0), 0.0),
            (*s, (2.0, 7.0, 3.0, 5.0), 15.0),
        ]
    }) {
        let mut ui = frame(move |el| {
            el.border_width(widths)
                .border_color(LINE)
                .border_style(style)
                .radius(radius)
        });
        let pixels = ui.render();
        let painted = |x: f32, y: f32| pixels.at(x as u32, y as u32) != [255; 3];
        for (x, y) in [
            (39.0, 60.0),
            (100.0, 60.0),
            (70.0, 39.0),
            (70.0, 80.0),
            (70.0, 60.0),
        ] {
            assert!(!painted(x, y), "{style:?} {widths:?} at {x}, {y}");
        }
        assert!(painted(99.0, 60.0) && painted(70.0, 40.0) && painted(70.0, 79.0));
        assert_eq!(painted(40.0, 60.0), widths.3 > 0.0);
    }
}
