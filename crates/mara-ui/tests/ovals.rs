//! Boxes with oval corners: clicks, clipping and moving between shapes.

mod common;

use common::Harness;
use mara_testing::TestApp;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

fn at(left: f32, top: f32, width: f32, height: f32) -> Element {
    row()
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
}

/// Whether a point is in the ellipse in the box at 20, 20 of 120 by 40.
fn inside(x: f32, y: f32) -> bool {
    ((x - 80.0) / 60.0).powi(2) + ((y - 40.0) / 20.0).powi(2) < 1.0
}

#[test]
fn clicks_and_hover_follow_the_ellipse_also_for_what_it_cuts() {
    let (box_clicks, child_clicks) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (a, b) = (box_clicks.clone(), child_clicks.clone());
    let mut ui = Harness::new(move |_| {
        stack().full().child(
            at(20.0, 20.0, 120.0, 40.0)
                .ellipse()
                .overflow(Overflow::Hidden)
                .on_click(move || a.set(a.get() + 1))
                .child(
                    row()
                        .width(60.0)
                        .height(40.0)
                        .on_click(move || b.set(b.get() + 1)),
                ),
        )
    });
    let mut expected = (0, 0);
    // Beside the curve on both sides, and in the corners of the box.
    for (x, y) in [
        (22.0, 22.0),
        (40.0, 26.5),
        (45.0, 26.5),
        (80.0, 21.0),
        (110.0, 22.0),
        (110.0, 24.0),
        (137.0, 57.0),
        (138.0, 40.0),
    ] {
        ui.advance(1000);
        ui.click_at(x, y);
        if inside(x, y) {
            expected.0 += 1;
            expected.1 += i32::from(x < 80.0);
        }
        let got = (box_clicks.get(), child_clicks.get());
        assert_eq!(got, expected, "at {x}, {y}");
    }
    assert!(expected.0 >= 4 && expected.1 >= 1 && expected.0 < 8);
}

#[test]
fn paint_stays_inside_the_ellipse_at_every_scale_and_when_turned() {
    for scale in [1.0, 1.25, 2.0] {
        for turned in [false, true] {
            let mut ui = Harness::with(
                move |_| {
                    let cut = at(20.0, 20.0, 120.0, 40.0)
                        .ellipse()
                        .overflow(Overflow::Hidden)
                        .bg(Color::BLACK)
                        .child(row().full().bg(Color::BLACK));
                    let cut = if turned { cut.rotate(180.0) } else { cut };
                    stack().full().bg(Color::WHITE).child(cut)
                },
                UiConfig {
                    size: Size::new(160.0, 80.0),
                    scale,
                    ..UiConfig::default()
                },
            );
            let pixels = ui.render();
            for y in 0..pixels.height {
                for x in 0..pixels.width {
                    let color = pixels.at(x, y);
                    let corner =
                        |dx: f32, dy: f32| inside((x as f32 + dx) / scale, (y as f32 + dy) / scale);
                    // Only pixels that lie on one side of the curve with some room.
                    let near = [(-1.0, -1.0), (2.0, -1.0), (-1.0, 2.0), (2.0, 2.0)];
                    let what = format!("{x}, {y} at scale {scale}, turned {turned}");
                    if near.iter().all(|&(dx, dy)| corner(dx, dy)) {
                        assert_eq!(color, [0; 3], "{what}");
                    } else if !near.iter().any(|&(dx, dy)| corner(dx, dy))
                        && y as f32 != 40.0 * scale
                    {
                        assert_eq!(color, [255; 3], "{what}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_radius_and_oval_corners_replace_each_other_and_move_between() {
    let on = Rc::new(Cell::new(None));
    let out = on.clone();
    let mut app = TestApp::builder().size(160.0, 80.0).build(move |cx| {
        let round = cx.signal(false);
        out.set(Some(round));
        stack().full().bg(Color::WHITE).child(
            at(20.0, 20.0, 120.0, 40.0)
                .bg(Color::BLACK)
                .radius(8.0)
                .transition(Transition::new([Prop::Radius], ms(100), Ease::LINEAR))
                .radius_xy_rx(move || match round.get() {
                    true => OvalCorners::from((60.0, 20.0)),
                    false => OvalCorners::from((0.0, 0.0)),
                }),
        )
    });
    let gap = |app: &mut TestApp| {
        let pixels = app.render();
        (20..80)
            .take_while(|&x| pixels.rgb_at(x, 21)[0] > 127)
            .count()
    };
    assert_eq!(gap(&mut app), 0);
    on.get().expect("mounted").set(true);
    app.advance(0);
    app.advance(50);
    let half = gap(&mut app);
    app.advance(100);
    let whole = gap(&mut app);
    assert!(0 < half && half < whole, "{half} {whole}");
    app.assert_idle();

    let mut ui =
        Harness::new(|_| stack().child(row().size(40.0).ellipse().radius(5.0).bg(Color::BLACK)));
    let shapes = ui.frame().ops().iter().filter_map(|op| match op {
        mara_scene::Op::Rect(op) => Some(op.shape.radii),
        _ => None,
    });
    assert_eq!(shapes.collect::<Vec<_>>(), [Corners::from(5.0)]);
}

#[test]
fn clicks_and_children_stay_inside_corners_of_every_shape() {
    use CornerShape::*;
    // Points in the top left corner, which reaches 20 pixels: on the diagonal, how far in.
    for (shape, first) in [
        (Squircle, 3.2),
        (Round, 5.9),
        (Cut, 10.0),
        (Scoop, 14.1),
        (Notch, 20.0),
        (Superellipse(0.5), 7.75),
    ] {
        let clicks = Rc::new(Cell::new(0));
        let count = clicks.clone();
        let mut ui = Harness::new(move |_| {
            stack().full().bg(Color::WHITE).child(
                at(20.0, 20.0, 120.0, 60.0)
                    .radius(20.0)
                    .corner_shape(shape)
                    .overflow(Overflow::Hidden)
                    .on_click(move || count.set(count.get() + 1))
                    .child(row().size(120.0).shrink(0.0).bg(Color::BLACK)),
            )
        });
        for (by, expected) in [(-0.4, 0), (0.4, 1)] {
            ui.advance(1000);
            ui.click_at(20.0 + first + by, 20.0 + first + by);
            assert_eq!(clicks.get(), expected, "{shape:?} {by}");
        }
        let pixels = ui.render();
        let dark = (20..60)
            .find(|&at| pixels.at(at, at)[0] < 128)
            .expect("child");
        assert!(
            (dark as f32 - 20.0 - first).abs() <= 1.0,
            "{shape:?} {dark}"
        );
    }
}
