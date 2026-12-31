//! Drawings in a `canvas`: nesting, and partial repaints that leave no traces.
//!
//! `TestApp` draws every frame twice, once repaired from the damage and once in full, and
//! panics where the two differ.

mod common;
#[path = "common/pictures.rs"]
mod pictures;

use common::Harness;
use mara_reactive::Signal;
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use pictures::*;
use std::cell::Cell;
use std::rc::Rc;

/// Everything that reaches past its shape or is cut, moving with `t`.
fn busy(p: &mut Painter, t: f32) {
    let shadow = Filter::DropShadow {
        offset: Point::new(6.0, 4.0),
        blur: 2.5,
        color: Color::BLACK.with_alpha(0.5),
    };
    p.translate(Point::new(20.0 + t * 7.3, 24.0), |p| {
        p.group(shadow, |p| {
            p.rotate(15.0 + t * 11.0, Point::new(20.0, 10.0), |p| {
                p.fill_rounded(Rect::new(0.0, 0.0, 40.0, 20.0), 6.0, RED);
            });
            p.text_with("Shade", Point::new(46.0, 0.0), DrawText::new().size(18.0));
        });
    });
    p.group(Filter::Blur(3.0), |p| {
        p.circle(Point::new(30.0 + t * 5.0, 90.0), 12.0, INK);
    });
    let mut star = Path::new();
    for i in 0..5 {
        let (sin, cos) = (i as f32 * 144.0 + t * 9.0).to_radians().sin_cos();
        let at = Point::new(110.0 + 34.0 * sin, 84.0 - 34.0 * cos);
        if i == 0 {
            star.move_to(at);
        } else {
            star.line_to(at);
        }
    }
    star.close();
    p.clip_path(star, FillRule::EvenOdd, |p| {
        p.fill_rect(
            Rect::new(70.0, 40.0, 90.0, 90.0),
            linear_gradient(90.0, [RED, INK]),
        );
        p.text_with(
            "cut",
            Point::new(100.0, 60.0 + t),
            DrawText::new().size(30.0),
        );
    });
    p.hard_edges(|p| {
        let from = Point::new(6.0 + t * 4.7, 6.0);
        p.line(from, Point::new(from.x + 50.0, 21.3), 1.4, INK);
        p.rotate(t * 13.0, Point::new(180.0, 100.0), |p| {
            p.stroke_rect(Rect::new(165.0, 90.0, 30.0, 20.0), 5.0, 2.6, RED);
        });
    });
    let mask = DrawGroup::new().blend(BlendMode::Multiply).mask(
        Rect::new(140.0, 10.0, 50.0, 50.0),
        radial_gradient([Color::BLACK, Color::BLACK.with_alpha(0.0)]),
    );
    p.group(mask, |p| {
        p.fill_rect(Rect::new(130.0 + t, 0.0, 80.0, 80.0), Color::hex(0x0ea5e9));
    });
    p.rotate(-12.0, Point::new(150.0, 100.0), |p| {
        p.text(format!("t = {t}"), Point::new(140.0, 100.0));
        // Past the box of the canvas.
        p.shadow(
            Rect::new(150.0, 118.0 + t, 40.0, 10.0),
            3.0,
            Shadow::new(4.0, 6.0, 9.0, INK),
        );
    });
}

#[test]
fn a_partial_repaint_leaves_no_traces() {
    type Wrap = fn(Element) -> Element;
    let parents: [(&str, Wrap); 5] = [
        ("plain", |e| column().padding(10.0).child(e)),
        ("scrolled", |e| {
            column()
                .height(150.0)
                .overflow(Overflow::Scroll)
                .test_id("scroller")
                .scrollbar(false)
                .child(column().height(37.0).shrink(0.0))
                .child(e.shrink(0.0))
                .child(column().height(200.0).shrink(0.0))
        }),
        ("turned", |e| column().padding(10.0).rotate(9.0).child(e)),
        ("scaled", |e| column().padding(10.0).scale(0.8).child(e)),
        ("faded", |e| column().padding(10.0).opacity(0.7).child(e)),
    ];
    for scale in SCALES {
        for (name, wrap) in parents {
            let handle: Rc<Cell<Option<Signal<f32>>>> = Rc::default();
            let out = handle.clone();
            let mut app = TestApp::builder()
                .size(240.0, 160.0)
                .scale(scale)
                .build(move |cx| {
                    let t = cx.signal(0.0_f32);
                    out.set(Some(t));
                    wrap(
                        canvas(move |p, _| busy(p, t.get()))
                            .width(200.0)
                            .height(120.0),
                    )
                });
            let t = handle.get().expect("mounted");
            let mut before = app.render().clone();
            for step in 1..5 {
                t.set(step as f32);
                let now = app.render().clone();
                let (_, changed) = difference(&before, &now, 8);
                assert!(changed > 100, "{name} at {scale}: {changed}");
                if name == "scrolled" {
                    app.scroll(test_id("scroller"), -13.0);
                    app.render();
                }
                before = app.render().clone();
            }
            t.set(0.0);
            app.settle();
            app.assert_idle();
        }
    }
}

#[test]
fn a_scrolled_drawing_moves_without_changing() {
    for scale in SCALES {
        let mut app = TestApp::builder()
            .size(240.0, 160.0)
            .scale(scale)
            .build(|_| {
                column()
                    .height(160.0)
                    .overflow(Overflow::Scroll)
                    .test_id("scroller")
                    .scrollbar(false)
                    .child(column().height(40.0).shrink(0.0))
                    .child(
                        canvas(|p, _| busy(p, 1.0))
                            .width(200.0)
                            .height(160.0)
                            .shrink(0.0),
                    )
                    .child(column().height(200.0).shrink(0.0))
            });
        let before = app.render().clone();
        app.scroll(test_id("scroller"), -20.0);
        app.settle();
        let after = app.render().clone();
        let by = (20.0 * scale).round() as u32;
        for y in (40.0 * scale) as u32..(130.0 * scale) as u32 {
            for x in 0..before.width {
                let (a, b) = (before.rgb_at(x, y), after.rgb_at(x, y - by));
                // Gradients round by where they are in the window.
                let same = (0..3).all(|i| a[i].abs_diff(b[i]) <= 2);
                assert!(same, "({x}, {y}) at {scale}: {a:?} {b:?}");
            }
        }
    }
}

/// A turn or scale of the element around the drawing must look like the same one in it.
#[test]
fn a_transform_of_the_parent_equals_one_in_the_drawing() {
    let draw: Draw = Rc::new(|p| {
        p.translate(Point::new(0.0, 10.0), |p| {
            p.clip_rounded(Rect::new(0.0, 0.0, 60.0, 40.0), 12.0, |p| {
                p.fill_rect(Rect::new(0.0, 0.0, 60.0, 40.0), RED);
                p.circle(Point::new(50.0, 30.0), 16.0, INK);
            });
        });
        let shadow = Filter::DropShadow {
            offset: Point::new(8.0, 2.0),
            blur: 2.0,
            color: Color::BLACK,
        };
        p.group(shadow, |p| {
            p.fill_rect(Rect::new(75.0, 10.0, 30.0, 16.0), Color::hex(0x0ea5e9));
        });
        let area = Rect::new(66.0, 40.0, 50.0, 24.0);
        for (i, fill) in [
            linear_gradient(45.0, [Color::BLACK, Color::BLACK.with_alpha(0.0)]),
            radial_gradient([Color::BLACK, Color::BLACK.with_alpha(0.0)]),
            conic_gradient(30.0, [Color::BLACK, Color::BLACK.with_alpha(0.0)]),
        ]
        .into_iter()
        .enumerate()
        {
            let area = area.translate(Point::new(-30.0 * i as f32, 28.0));
            p.group(DrawGroup::new().mask(area, fill), |p| {
                p.fill_rect(area, INK)
            });
        }
    });
    type Turn = (&'static str, Affine, fn(Element) -> Element);
    let turns: [Turn; 3] = [
        ("turned", Affine::rotate(25_f32.to_radians()), |e| {
            e.rotate(25.0)
        }),
        ("scaled", Affine::scale(1.3, 1.3), |e| e.scale(1.3)),
        ("stretched", Affine::scale(1.4, 0.9), |e| {
            e.scale_xy(1.4, 0.9)
        }),
    ];
    for scale in SCALES {
        for (name, turn, wrap) in turns {
            let (a, b) = (draw.clone(), draw.clone());
            let center = Point::new(120.0, 80.0);
            let placed =
                move |e: Element| stack().child(column().absolute().left(60.0).top(20.0).child(e));
            let outside = picture(scale, move |_| placed(wrap(sheet(&a, 120.0, 120.0))));
            let inside: Draw = Rc::new(move |p| {
                let around = Affine::translate(center.x, center.y)
                    * turn
                    * Affine::translate(-center.x + 60.0, -center.y + 20.0);
                p.transform(around, |p| b(p));
            });
            let inside = picture(scale, move |_| sheet(&inside, 240.0, 160.0));
            let (largest, off) = difference(&outside, &inside, 12);
            // A few pixels along edges may round differently.
            assert!(off <= 12, "{name} at {scale}: {off} off, {largest} at most");
        }
    }
}

/// What reaches past the box of a canvas shows as in a canvas that is large enough.
#[test]
fn ink_past_the_box_is_not_cut_by_the_layer_around_it() {
    for scale in SCALES {
        let small = picture(scale, |_| {
            stack().child(
                column()
                    .absolute()
                    .left(80.0)
                    .top(60.0)
                    .opacity(0.8)
                    .child(canvas(|p, _| overhang(p)).size(10.0)),
            )
        });
        let large = picture(scale, |_| {
            stack().opacity(0.8).child(
                canvas(|p, _| p.translate(Point::new(80.0, 60.0), overhang))
                    .width(240.0)
                    .height(160.0),
            )
        });
        assert_same(&format!("at {scale}"), &small, &large);
    }
}

fn overhang(p: &mut Painter) {
    p.group(Filter::Blur(4.0), |p| {
        p.fill_rect(Rect::new(-30.0, -20.0, 20.0, 20.0), RED);
        p.text_with(
            "Blurred",
            Point::new(20.0, -30.0),
            DrawText::new().size(24.0),
        );
    });
    p.text_with("Below", Point::new(10.0, 40.0), DrawText::new().size(26.0));
    p.shadow(
        Rect::new(80.0, 30.0, 30.0, 10.0),
        4.0,
        Shadow::new(6.0, 6.0, 12.0, INK),
    );
}

#[test]
fn a_blur_alone_in_view_is_painted() {
    // The canvas and the shape are above the window; only the blur reaches into it.
    let mut app = TestApp::builder().size(100.0, 60.0).build(|_| {
        stack().child(
            canvas(|p, _| {
                p.group(Filter::Blur(6.0), |p| {
                    p.fill_rect(Rect::new(0.0, 0.0, 80.0, 28.0), Color::BLACK);
                });
            })
            .absolute()
            .top(-30.0)
            .left(10.0)
            .width(80.0)
            .height(28.0),
        )
    });
    assert!(app.render().rgb_at(50, 1)[0] < 230);
}

#[test]
fn a_drawing_in_a_popup_keeps_what_reaches_past_its_box() {
    let mut ui = Harness::with(
        |cx| {
            let anchor = cx.node_ref();
            column().padding(40.0).child(
                row()
                    .size(20.0)
                    .test_id("open")
                    .node_ref(anchor)
                    .on_click(move || {
                        let _ = cx.overlay(Overlay::popover().anchor(anchor), |_| {
                            canvas(|p, _| {
                                p.rotate(10.0, Point::new(20.0, 20.0), |p| {
                                    p.clip_rounded(Rect::new(0.0, 0.0, 90.0, 30.0), 6.0, |p| {
                                        p.fill_rect(Rect::new(0.0, 0.0, 90.0, 30.0), RED);
                                    });
                                });
                                p.text("Out here", Point::new(0.0, 60.0));
                            })
                            .size(40.0)
                        });
                    }),
            )
        },
        UiConfig {
            size: Size::new(120.0, 90.0),
            scale: 1.25,
            ..UiConfig::default()
        },
    );
    use mara_scene::host::PopupContent;
    ui.ui
        .set_popup_areas(&[Rect::new(-1000.0, -1000.0, 3000.0, 3000.0)]);
    ui.click("open");
    ui.frame();
    let popup = *ui.ui.popups().first().expect("a popup");
    let (content, area) = (popup.content, popup.area);
    // The surface holds the text below and the clipped bar beside the 40 by 40 box.
    assert!(area.width - content.x > (90.0 * 1.25) as i32, "{popup:?}");
    assert!(area.height - content.y > (75.0 * 1.25) as i32, "{popup:?}");
    let frame = ui.ui.popup_frame(popup.id).expect("a frame");
    let (w, h) = frame.scene.size;
    let mut data = vec![0; (w * h) as usize];
    mara_cpu::CpuRenderer::new().render(
        frame.scene,
        &mara_cpu::Damage::Full,
        frame.glyphs,
        &mut mara_cpu::Target::new(&mut data, w, h),
    );
    let at = |x: f32, y: f32| {
        let (x, y) = (x * 1.25 + content.x as f32, y * 1.25 + content.y as f32);
        data[(y as u32 * w + x as u32) as usize]
    };
    assert_eq!(at(80.0, 25.0), 0xffdc_2626, "inside the turned clip");
    assert_eq!(at(84.0, 2.0), 0, "outside of it");
}

#[test]
fn a_point_is_on_a_stroke_where_the_stroke_is_drawn() {
    let bend = "M20 90 Q40 10 90 40 L120 20 V100 L70 80";
    for (cap, join) in [
        (LineCap::Butt, LineJoin::Miter),
        (LineCap::Round, LineJoin::Round),
        (LineCap::Square, LineJoin::Bevel),
    ] {
        for (data, width) in [(bend, 13.0), (bend, 3.0), ("M30 30 H100 L60 90 Z", 15.0)] {
            let path = Path::from_svg(data).expect("path");
            let mut stroke = Stroke::new(width);
            (stroke.cap, stroke.join) = (cap, join);
            let (drawn, line) = (path.clone(), stroke.clone());
            let shown = picture(1.0, move |_| {
                canvas(move |p, _| p.stroke(drawn.clone(), line.clone(), Color::BLACK))
                    .width(240.0)
                    .height(160.0)
            });
            for y in 0..160 {
                for x in 0..240 {
                    let at = Point::new(x as f32 + 0.5, y as f32 + 0.5);
                    let on = path.stroke_contains(at, &stroke, 0.0);
                    let [ink, ..] = shown.rgb_at(x, y);
                    let what = format!("{data} {cap:?} {join:?} {width} at ({x}, {y}): {ink}");
                    assert!(ink > 0 || on, "drawn but not on it: {what}");
                    assert!(ink < 255 || !on, "on it but not drawn: {what}");
                }
            }
        }
    }
}

#[test]
fn a_fixed_line_is_as_wide_at_every_zoom() {
    for zoom in [0.5, 1.0, 4.0] {
        let shown = picture(1.0, move |_| {
            canvas(move |p, _| {
                p.scale(zoom, |p| {
                    let line = Path::from_svg("M0 20 H400").expect("path");
                    p.stroke_fixed(line, Stroke::new(4.0), Color::BLACK);
                });
            })
            .width(240.0)
            .height(160.0)
        });
        let dark = (0..160)
            .filter(|&y| shown.rgb_at(50, y) == [0, 0, 0])
            .count();
        assert_eq!(dark, 4, "at {zoom}");
    }
}

#[test]
fn a_part_with_hard_pixels_shows_nothing_of_its_neighbors() {
    // Two by two pixels in the middle of a red picture.
    let mut pixels = vec![0xffff_0000_u32; 36];
    (pixels[14], pixels[15]) = (0xff00_ff00, 0xff00_00ff);
    (pixels[20], pixels[21]) = (0xff00_00ff, 0xff00_ff00);
    let sheet = Image::new(ImageId(77), (6, 6), 1, pixels);
    for sharp in [true, false] {
        let sheet = sheet.clone();
        let shown = picture(1.25, move |_| {
            canvas(move |p, _| {
                let mut look = DrawImage::new().part(Rect::new(2.0, 2.0, 2.0, 2.0));
                if sharp {
                    look = look.sharp();
                }
                p.image_with(sheet.clone(), Rect::new(8.0, 8.0, 80.0, 80.0), look);
            })
            .width(240.0)
            .height(160.0)
        });
        let mut blended = 0;
        for y in 10..110 {
            for x in 10..110 {
                let [r, g, b] = shown.rgb_at(x, y);
                assert_eq!(r, 0, "({x}, {y}) sharp {sharp}");
                blended += usize::from(g != 255 && b != 255);
            }
        }
        assert_eq!(blended == 0, sharp);
    }
}

/// All that `hard_edges` promises to draw so, turned and at odd places.
fn hard(p: &mut Painter, picture: &Image) {
    p.hard_edges(|p| {
        p.rotate(14.0, Point::new(50.0, 40.0), |p| {
            p.circle(Point::new(20.3, 20.7), 12.4, INK);
            p.stroke_rect(Rect::new(40.2, 8.1, 30.5, 22.3), 7.0, 3.3, INK);
            p.line(Point::new(4.0, 44.0), Point::new(90.0, 51.0), 2.0, INK);
            p.stroke_fixed(
                Path::circle(Point::new(20.0, 66.0), 9.0),
                Stroke::new(1.5),
                INK,
            );
            p.clip_rounded(Rect::new(40.4, 58.3, 20.0, 16.0), 6.0, |p| {
                p.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0), INK);
            });
            let look = DrawImage::new().sharp();
            p.image_with(picture.clone(), Rect::new(68.3, 57.7, 21.0, 21.0), look);
        });
    });
}

#[test]
fn hard_edges_leave_no_pixel_between_two_colors() {
    let ink = INK.to_premul_bgra8();
    let picture = Image::from_premul_bgra8(1, 1, [ink].into()).expect("a picture");
    for scale in SCALES {
        let picture = picture.clone();
        let mut app = TestApp::builder()
            .size(110.0, 100.0)
            .scale(scale)
            .build(move |_| {
                let picture = picture.clone();
                column()
                    .full()
                    .bg(Color::WHITE)
                    .child(canvas(move |p, _| hard(p, &picture)).full())
            });
        let shot = app.render();
        let mut inked = 0;
        for y in 0..shot.height {
            for x in 0..shot.width {
                let [r, g, b] = shot.rgb_at(x, y);
                let is_ink = [r, g, b] == [0x1e, 0x29, 0x3b];
                assert!(
                    is_ink || [r, g, b] == [255; 3],
                    "{x} {y} at {scale}: {r} {g} {b}"
                );
                inked += u32::from(is_ink);
            }
        }
        assert!(inked > 1500, "{inked} at {scale}");
    }
}
