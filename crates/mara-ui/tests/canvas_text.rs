//! Text drawn in a `canvas`: as an element draws it, and shaped again when it must be.

mod common;
#[path = "common/pictures.rs"]
mod pictures;

use common::Harness;
use mara_reactive::Signal;
use mara_testing::TestApp;
use mara_ui::TextSize;
use mara_ui::prelude::*;
use pictures::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A signal handed out of a view.
type Slot<T> = Rc<Cell<Option<T>>>;

#[test]
fn text_is_drawn_exactly_as_an_element_draws_it() {
    for scale in SCALES {
        let element = picture(scale, |_| {
            stack().child(
                text("Sharp text, 12:45")
                    .absolute()
                    .left(13.3)
                    .top(21.0)
                    .font_size(15.0),
            )
        });
        let drawn = picture(scale, |_| {
            canvas(|p, _| p.text("Sharp text, 12:45", Point::new(13.3, 21.0)))
                .width(240.0)
                .height(160.0)
                .font_size(15.0)
        });
        assert_same(&format!("plain at {scale}"), &element, &drawn);

        // Twice as large by the drawing, by the element's own size.
        let element = picture(scale, |_| {
            stack().child(
                text("Zoomed")
                    .absolute()
                    .left(20.0)
                    .top(40.0)
                    .font_size(28.0),
            )
        });
        let drawn = picture(scale, |_| {
            canvas(|p, _| {
                p.translate(Point::new(20.0, 40.0), |p| {
                    p.scale(2.0, |p| p.text("Zoomed", Point::ZERO));
                });
            })
            .width(240.0)
            .height(160.0)
            .font_size(14.0)
        });
        assert_same(&format!("scaled at {scale}"), &element, &drawn);
    }
}

#[test]
fn rich_and_wrapped_text_match_an_element_too() {
    for scale in SCALES {
        let element = picture(scale, |_| {
            stack().child(
                rich_text([
                    span("Several "),
                    span("bold red").bold().color(RED),
                    span(" and underlined words").underline(),
                    span(" over three lines"),
                ])
                .absolute()
                .left(20.0)
                .top(10.0)
                .width(120.0)
                .text_align(TextAlign::Center),
            )
        });
        let drawn = picture(scale, |_| {
            canvas(|p, _| {
                let text = RichText::new("Several bold red and underlined words over three lines")
                    .with_span(
                        8..16,
                        SpanStyle {
                            weight: Some(700),
                            color: Some(RED),
                            ..SpanStyle::default()
                        },
                    )
                    .with_span(
                        16..37,
                        SpanStyle {
                            underline: Some(true),
                            ..SpanStyle::default()
                        },
                    );
                let look = DrawText::new().width(120.0).center();
                p.text_with(text, Point::new(80.0, 10.0), look);
            })
            .width(240.0)
            .height(160.0)
        });
        assert_same(&format!("rich at {scale}"), &element, &drawn);
    }
}

#[test]
fn text_keeps_its_place_in_scrolled_scaled_and_turned_parents() {
    type Wrap = fn(Element) -> Element;
    let parents: [(&str, Wrap, u8); 3] = [
        ("scaled", |e| column().scale(1.5).child(e), 0),
        ("turned", |e| column().rotate(20.0).child(e), 0),
        ("faded", |e| column().opacity(0.6).child(e), 0),
    ];
    for scale in SCALES {
        for (name, wrap, level) in parents {
            let place = move |child: Element| {
                stack().child(
                    column()
                        .absolute()
                        .left(60.0)
                        .top(50.0)
                        .child(wrap(child.width(100.0).height(30.0))),
                )
            };
            let element = picture(scale, move |_| place(text("Follow me")));
            let drawn = picture(scale, move |_| {
                place(canvas(|p, _| p.text("Follow me", Point::ZERO)))
            });
            let (largest, _) = difference(&element, &drawn, 0);
            assert!(largest <= level, "{name} at {scale}: {largest}");
            assert!(colors(&drawn) > 8);
        }
    }
}

#[test]
fn alignment_puts_the_named_side_of_the_text_on_the_point() {
    let sizes: Rc<RefCell<Vec<TextSize>>> = Rc::default();
    let out = sizes.clone();
    let mut ui = Harness::sized(
        move |_| {
            canvas(move |p, _| {
                let look = DrawText::new().size(20.0);
                let one = p.measure("HHHH", &look);
                let narrow = p.measure("HHHH HHHH", &look.clone().width(one.width + 2.0));
                let grown = p.scale(3.0, |p| p.measure("HHHH", &look));
                *out.borrow_mut() = vec![one, narrow, grown];
                let at = Point::new(200.0, 100.0);
                p.text_with("HHHH", at, look.clone().end().bottom());
                p.text_with("HHHH", at, look.clone().baseline().fill(RED));
                p.text_with("HHHH", Point::new(200.0, 200.0), look.center().middle());
            })
            .width(400.0)
            .height(300.0)
            .color(Color::BLACK)
        },
        400.0,
        300.0,
    );
    let pixels = ui.render();
    let sizes = sizes.borrow().clone();
    let (one, narrow, grown) = (sizes[0], sizes[1], sizes[2]);
    assert!((narrow.height - 2.0 * one.height).abs() < 1.0);
    assert!(one.baseline > 0.5 * one.height && one.baseline < one.height);
    assert!((grown.width - one.width).abs() < 1.0, "in its own units");
    let dark = |[r, g, b]: [u8; 3]| r < 90 && g < 90 && b < 90;
    let red = |[r, g, _]: [u8; 3]| r > 180 && g < 90;
    let ink = |x0: f32, y0: f32, x1: f32, y1: f32, test: fn([u8; 3]) -> bool| {
        pixels.any(Rect::from_ltrb(x0, y0, x1, y1), 1.0, test)
    };
    // Left of and above the point, and nowhere else.
    assert!(ink(
        200.0 - one.width,
        100.0 - one.height,
        200.0,
        100.0,
        dark
    ));
    assert!(!ink(202.0, 0.0, 400.0, 180.0, dark) && !ink(0.0, 102.0, 400.0, 180.0, dark));
    // Capitals stand on their baseline.
    assert!(ink(201.0, 96.0, 200.0 + one.width, 99.0, red));
    assert!(!ink(201.0, 101.0, 200.0 + one.width, 140.0, red));
    let half = one.width * 0.5;
    assert!(ink(200.0 - half, 190.0, 200.0 - half + 6.0, 210.0, dark));
    assert!(ink(200.0 + half - 6.0, 190.0, 200.0 + half, 210.0, dark));
}

#[test]
fn text_is_shaped_again_for_a_new_style_scale_or_inherited_color() {
    let runs = Rc::new(Cell::new(0));
    let plain_runs = Rc::new(Cell::new(0));
    let widths: Rc<RefCell<Vec<f32>>> = Rc::default();
    let handle: Slot<(Signal<f32>, Signal<Color>)> = Rc::default();
    let (count, plain, seen, out) = (
        runs.clone(),
        plain_runs.clone(),
        widths.clone(),
        handle.clone(),
    );
    let mut app = TestApp::builder().size(240.0, 160.0).build(move |cx| {
        let size = cx.signal(14.0_f32);
        let color = cx.signal(Color::BLACK);
        out.set(Some((size, color)));
        column()
            .font_size_rx(size)
            .color_rx(color)
            .child(
                canvas(move |p, _| {
                    count.set(count.get() + 1);
                    let size = p.measure("Shape me", &DrawText::new());
                    seen.borrow_mut().push(size.width);
                    p.text("Shape me", Point::new(4.0, 4.0));
                })
                .width(200.0)
                .height(60.0),
            )
            .child(
                canvas(move |p, _| {
                    plain.set(plain.get() + 1);
                    p.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::BLACK);
                })
                .size(20.0),
            )
    });
    let (size, color) = handle.get().expect("mounted");
    app.render();
    assert_eq!((runs.get(), plain_runs.get()), (1, 1));
    size.set(28.0);
    app.render();
    assert_eq!((runs.get(), plain_runs.get()), (2, 1));
    let measured = widths.borrow().clone();
    assert!((measured[1] / measured[0] - 2.0).abs() < 0.1);
    color.set(RED);
    let shown = app.render().clone();
    assert_eq!((runs.get(), plain_runs.get()), (3, 1));
    let red = (0..60).any(|y| (0..200).any(|x| shown.rgb_at(x, y) == [220, 38, 38]));
    assert!(red, "drawn in the new color");
    app.set_scale(1.25);
    app.render();
    assert_eq!((runs.get(), plain_runs.get()), (4, 1));
    app.assert_idle();
    assert_eq!(runs.get(), 4, "nothing runs at rest");
}

#[test]
fn a_canvas_that_starts_to_draw_text_uses_the_style_of_now() {
    let handle: Slot<(Signal<f32>, Signal<bool>)> = Rc::default();
    let widths: Rc<RefCell<Vec<f32>>> = Rc::default();
    let (out, seen) = (handle.clone(), widths.clone());
    let mut app = TestApp::builder().size(240.0, 160.0).build(move |cx| {
        let size = cx.signal(14.0_f32);
        let on = cx.signal(false);
        out.set(Some((size, on)));
        column().font_size_rx(size).child(
            canvas(move |p, _| {
                if on.get() {
                    seen.borrow_mut()
                        .push(p.measure("Late", &DrawText::new()).width);
                }
            })
            .size(100.0),
        )
    });
    let (size, on) = handle.get().expect("mounted");
    app.render();
    size.set(28.0);
    app.render();
    on.set(true);
    app.render();
    let late = *widths.borrow().last().expect("measured");
    size.set(28.5);
    app.render();
    size.set(28.0);
    app.render();
    assert_eq!(late, *widths.borrow().last().expect("measured"));
}

struct Nudge(Signal<u32>);

impl Leaf for Nudge {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        // Runs effects while layout has the text engine.
        batch(|| self.0.update(|n| *n += 1));
        Size::new(10.0, 10.0)
    }

    fn paint(&mut self, _cx: &mut LeafCx<'_>, _rect: Rect, _out: &mut mara_scene::Scene) {}
}

#[test]
fn text_drawn_in_the_middle_of_layout_is_drawn_afterwards() {
    let handle: Slot<Signal<f32>> = Rc::default();
    let widths: Rc<RefCell<Vec<f32>>> = Rc::default();
    let (out, seen) = (handle.clone(), widths.clone());
    let mut ui = Harness::sized(
        move |cx| {
            let nudged = cx.signal(0);
            let width = cx.signal(60.0_f32);
            out.set(Some(width));
            column()
                .align(Align::Start)
                .child(
                    canvas(move |p, _| {
                        nudged.get();
                        seen.borrow_mut()
                            .push(p.measure("Waiting", &DrawText::new()).width);
                        p.text("Waiting", Point::ZERO);
                    })
                    .size(100.0),
                )
                .child(leaf(Nudge(nudged), || ()).width_rx(width))
        },
        200.0,
        200.0,
    );
    handle.get().expect("mounted").set(90.0);
    let pixels = ui.render();
    assert!(*widths.borrow().last().expect("measured") > 20.0);
    assert!(pixels.any(Rect::new(0.0, 0.0, 60.0, 20.0), 1.0, |[r, ..]| r < 90));
}

#[test]
fn text_turned_in_the_drawing_looks_like_a_turned_element() {
    for scale in SCALES {
        let element = picture(scale, |_| {
            let turned = text("Turned").width(80.0).height(20.0).rotate(-20.0);
            stack().child(column().absolute().left(60.0).top(50.0).child(turned))
        });
        let drawn = picture(scale, move |_| {
            sheet(
                &(Rc::new(move |p: &mut Painter| {
                    p.rotate(-20.0, Point::new(100.0, 60.0), |p| {
                        // An element puts its baseline on a whole pixel before it is turned.
                        let down = p.measure("Turned", &DrawText::new()).baseline;
                        let line = ((50.0 + down) * scale).round() / scale;
                        let look = DrawText::new().baseline();
                        p.text_with("Turned", Point::new(60.0, line), look);
                    });
                }) as Draw),
                240.0,
                160.0,
            )
        });
        let (largest, off) = difference(&element, &drawn, 32);
        assert!(off == 0, "at {scale}: {off} off, {largest} at most");
        assert!(colors(&drawn) > 8);
    }
}

#[test]
fn text_on_path_respects_anchor_direction_and_accessibility() {
    let path = Path::from_svg("M20 50 H200").expect("path");
    let options = PathText::new()
        .size(20.0)
        .start_offset(80.0)
        .spacing(2.0)
        .align(TextAlign::Center);
    let (forward_path, forward_options) = (path.clone(), options.clone());
    let forward = picture(1.25, move |_| {
        text_on_path("AB\nignored", forward_path, forward_options)
            .width(240.0)
            .height(160.0)
    });
    let (reverse_path, reverse_options) =
        (path.clone(), options.clone().side(PathTextSide::Reverse));
    let reverse = picture(1.25, move |_| {
        canvas(move |p, _| p.text_on_path("AB", &reverse_path, &reverse_options))
            .width(240.0)
            .height(160.0)
    });
    let ink = |pixels: &mara_testing::Pixels, area: Rect| {
        let scale = 1.25;
        let x = (area.x * scale) as u32..(area.right() * scale) as u32;
        let y = (area.y * scale) as u32..(area.bottom() * scale) as u32;
        y.into_iter()
            .any(|y| x.clone().any(|x| pixels.rgb_at(x, y)[0] < 100))
    };
    assert!(ink(&forward, Rect::new(80.0, 25.0, 40.0, 25.0)));
    assert!(!ink(&forward, Rect::new(0.0, 52.0, 240.0, 100.0)));
    assert!(ink(&reverse, Rect::new(98.0, 50.0, 40.0, 25.0)));
    assert!(!ink(&reverse, Rect::new(0.0, 0.0, 240.0, 48.0)));

    let mut app = TestApp::builder()
        .size(240.0, 160.0)
        .build(|_| text_on_path("AB\nignored", path, options));
    let tree = app.ui_mut().access_tree();
    let names: Vec<_> = tree.iter().filter(|n| n.name.as_str() == "AB").collect();
    assert_eq!(names.len(), 1);
    assert_eq!(names[0].role, mara_ui::AccessRole::Widget(Role::Image));
    assert!(app.ui_mut().selected_text().is_none());
}
