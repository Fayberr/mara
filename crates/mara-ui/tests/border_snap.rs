//! Border widths are whole device pixels already in layout, so that what is
//! inside a border starts exactly where the border ends.

mod common;

use common::{Harness, Pixels};
use mara_types::{Color, Size, WindowEvent};
use mara_ui::prelude::*;

const BORDER: Color = Color::hex(0x000000);
const PARENT: Color = Color::hex(0xff0000);
const CHILD: Color = Color::hex(0x00ff00);

const SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];

fn ui(scale: f32, root: impl FnOnce(Scope) -> Element + 'static) -> Harness {
    Harness::with(
        root,
        UiConfig {
            size: Size::new(100.0, 100.0),
            scale,
            ..UiConfig::default()
        },
    )
}

/// The colors along a line, as runs of black (border), green (child), white
/// (outside) and red (the parent showing through), with their lengths.
fn runs(colors: impl Iterator<Item = [u8; 3]>) -> Vec<(char, u32)> {
    let mut runs: Vec<(char, u32)> = Vec::new();
    for color in colors {
        let name = match color {
            [0, 0, 0] => 'b',
            [0, 255, 0] => 'c',
            [255, 255, 255] => 'w',
            [255, 0, 0] => 'P',
            _ => '?',
        };
        match runs.last_mut() {
            Some((last, n)) if *last == name => *n += 1,
            _ => runs.push((name, 1)),
        }
    }
    runs
}

fn row_runs(p: &Pixels, y: u32) -> Vec<(char, u32)> {
    runs((0..p.width).map(|x| p.at(x, y)))
}

fn column_runs(p: &Pixels, x: u32) -> Vec<(char, u32)> {
    runs((0..p.height).map(|y| p.at(x, y)))
}

/// `floor`, at least one, as browsers paint a line.
fn device(width: f32, scale: f32) -> u32 {
    (width * scale).floor().max(1.0) as u32
}

#[test]
fn a_child_meets_its_parents_border_at_every_position() {
    for scale in SCALES {
        for width in [0.5, 1.0, 1.5, 2.0, 3.0, 4.0] {
            // Steps of a quarter of a physical pixel, over four of them.
            for step in 0..16 {
                let at = 4.0 + step as f32 * 0.25 / scale;
                let pixels = ui(scale, move |_| {
                    stack().size(100.0).bg(Color::WHITE).child(
                        column()
                            .absolute()
                            .left(at)
                            .top(at)
                            .width(40.3)
                            .height(30.7)
                            .bg(PARENT)
                            .border(width, BORDER)
                            .child(row().grow(1.0).bg(CHILD)),
                    )
                })
                .render();
                let n = device(width, scale);
                let middle = (20.0 * scale) as u32;
                for line in [row_runs(&pixels, middle), column_runs(&pixels, middle)] {
                    let names: String = line.iter().map(|r| r.0).collect();
                    let what = format!("scale {scale} width {width} at {at}: {line:?}");
                    assert_eq!(names, "wbcbw", "{what}");
                    assert_eq!((line[1].1, line[3].1), (n, n), "{what}");
                }
            }
        }
    }
}

#[test]
fn nested_boxes_one_sided_borders_and_shared_widths_leave_no_gap() {
    for scale in SCALES {
        for step in 0..16 {
            let at = 3.0 + step as f32 * 0.25 / scale;
            let pixels = ui(scale, move |_| {
                let cell = || {
                    column()
                        .grow(1.0)
                        .basis(0.0)
                        .bg(PARENT)
                        .border_left(1.0, BORDER)
                        .child(row().grow(1.0).bg(CHILD))
                };
                // A table row of three shared cells inside two borders.
                stack().size(100.0).bg(Color::WHITE).child(
                    column()
                        .absolute()
                        .left(at)
                        .top(at)
                        .width(pct(71.0))
                        .height(40.0)
                        .bg(PARENT)
                        .border(1.0, BORDER)
                        .child(
                            row()
                                .grow(1.0)
                                .bg(PARENT)
                                .border(2.0, BORDER)
                                .child(cell())
                                .child(cell())
                                .child(cell()),
                        ),
                )
            })
            .render();
            let line = row_runs(&pixels, (20.0 * scale) as u32);
            let names: String = line.iter().map(|r| r.0).collect();
            let what = format!("scale {scale} at {at}: {line:?}");
            // Outer and inner border make one black run at each end.
            assert_eq!(names, "wbcbcbcbw", "{what}");
            let (one, two) = (device(1.0, scale), device(2.0, scale));
            assert_eq!(line[1].1, one + two + one, "{what}");
            assert_eq!(line[3].1, one, "{what}");
            assert_eq!(line[5].1, one, "{what}");
            assert_eq!(line[7].1, one + two, "{what}");
        }
    }
}

#[test]
fn a_divider_touches_what_is_above_and_below_it() {
    for scale in SCALES {
        for step in 0..16 {
            let at = 3.0 + step as f32 * 0.25 / scale;
            let pixels = ui(scale, move |_| {
                stack().size(100.0).bg(Color::WHITE).child(
                    column()
                        .absolute()
                        .left(4.0)
                        .top(at)
                        .width(40.0)
                        .bg(PARENT)
                        .child(row().height(8.0).bg(CHILD))
                        .child(divider().bg(BORDER))
                        .child(row().height(8.0).bg(CHILD)),
                )
            })
            .render();
            let line = column_runs(&pixels, (20.0 * scale) as u32);
            let names: String = line.iter().map(|r| r.0).collect();
            let what = format!("scale {scale} at {at}: {line:?}");
            assert_eq!(names, "wcbcw", "{what}");
            assert_eq!(line[2].1, device(1.0, scale), "{what}");
        }
    }
}

#[test]
fn a_new_scale_lays_out_with_the_new_widths() {
    let mut ui = ui(1.0, |_| {
        row()
            .size(40.0)
            .border(1.0, BORDER)
            .test_id("box")
            .child(row().grow(1.0).test_id("inside"))
    });
    for (scale, inset) in [(1.0, 1.0), (1.75, 1.0 / 1.75), (2.0, 1.0), (1.25, 0.8)] {
        ui.send(WindowEvent::ScaleFactorChanged(scale));
        ui.frame();
        let (outer, inner) = (ui.bounds("box"), ui.bounds("inside"));
        assert!(
            (inner.x - outer.x - inset).abs() < 1e-4,
            "at {scale}: {inner:?}"
        );
        assert!((outer.width - inner.width - 2.0 * inset).abs() < 1e-4);
    }
}

#[test]
fn a_child_meets_a_border_given_in_percent() {
    for scale in SCALES {
        for share in [0.3, 1.3, 2.1, 3.7, 5.0] {
            for step in 0..8 {
                let at = 4.0 + step as f32 * 0.25 / scale;
                let pixels = ui(scale, move |_| {
                    stack().size(100.0).bg(Color::WHITE).child(
                        // The share is one of this width.
                        column().absolute().left(at).top(at).width(83.0).child(
                            column()
                                .width(60.3)
                                .height(40.7)
                                .bg(PARENT)
                                .border_width(pct(share))
                                .border_color(BORDER)
                                .child(row().grow(1.0).bg(CHILD)),
                        ),
                    )
                })
                .render();
                let n = device(83.0 * share / 100.0, scale);
                let middle = (20.0 * scale) as u32;
                for line in [row_runs(&pixels, middle), column_runs(&pixels, middle)] {
                    let names: String = line.iter().map(|r| r.0).collect();
                    let what = format!("scale {scale} share {share} at {at}: {line:?}");
                    assert_eq!(names, "wbcbw", "{what}");
                    assert_eq!((line[1].1, line[3].1), (n, n), "{what}");
                }
            }
        }
    }
}

/// In percent a border follows the parent, the scale and a transition like any other.
#[test]
fn a_border_in_percent_follows_its_parent_and_the_scale() {
    let handle = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = handle.clone();
    let mut harness = ui(1.0, move |cx| {
        let (width, share) = (cx.signal(80.0), cx.signal(5.0));
        out.set(Some((width, share)));
        stack().size(100.0).bg(Color::WHITE).child(
            column().width_rx(width).child(
                column()
                    .height(40.0)
                    .bg(PARENT)
                    .border_width_rx(move || pct(share.get()))
                    .border_color(BORDER)
                    .transition(Transition::new([Prop::Border], ms(100), Ease::LINEAR))
                    .child(row().grow(1.0).bg(CHILD)),
            ),
        )
    });
    let (width, share) = handle.get().expect("mounted");
    let left = |harness: &mut Harness, scale: f32| {
        let line = row_runs(&harness.render(), (20.0 * scale) as u32);
        let names: String = line.iter().map(|r| r.0).collect();
        assert_eq!(names, "bcbw", "{line:?}");
        line[0].1
    };
    assert_eq!(left(&mut harness, 1.0), 4);
    width.set(40.0);
    assert_eq!(left(&mut harness, 1.0), 2);
    width.set(90.0);
    harness.send(WindowEvent::ScaleFactorChanged(1.5));
    assert_eq!(left(&mut harness, 1.5), 6);
    share.set(10.0);
    let mut seen = Vec::new();
    for _ in 0..12 {
        harness.advance(10);
        seen.push(left(&mut harness, 1.5));
    }
    assert!(
        seen.is_sorted() && seen.iter().any(|&n| n > 6 && n < 13),
        "{seen:?}"
    );
    assert_eq!(seen.last(), Some(&13));
}
