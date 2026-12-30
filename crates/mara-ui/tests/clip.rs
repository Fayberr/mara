//! Tests for `Styled::clip` / `clip_rx` / `Prop::Clip` across scene emission,
//! fast-path recognition, hit testing, animation, scale 1.25, and exact damage.

mod common;

use common::Harness;
use mara_cpu::{CpuRenderer, Target};
use mara_scene::host::{HostRequest, WindowContent};
use mara_scene::{
    Clip, Damage, DamageTracker, GlyphBitmap, GlyphKey, GlyphSource, Op, Path, Shape,
};
use mara_types::{Color, Corners, CursorIcon, Point, Rect, Size};
use mara_ui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

fn clip_layers(ui: &Harness) -> Vec<(Rect, Option<Clip>)> {
    ui.ui
        .scene()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::PushLayer(layer) => Some((layer.bounds, layer.clip.clone())),
            _ => None,
        })
        .collect()
}

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

fn last_cursor(ui: &mut Harness) -> Option<CursorIcon> {
    ui.ui
        .take_requests()
        .into_iter()
        .rev()
        .find_map(|r| match r {
            HostRequest::SetCursor(c) => Some(c),
            _ => None,
        })
}

fn render_full(scene: &mara_scene::Scene, r: &mut CpuRenderer) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut px = vec![0u32; (w * h) as usize];
    r.render(
        scene,
        &Damage::Full,
        &mut NoGlyphs,
        &mut Target::new(&mut px, w, h),
    );
    px
}

#[test]
fn rect_and_rounded_paths_use_fast_shape_clip() {
    let rect_ui = Harness::new(|_| {
        row()
            .size(100.0)
            .bg(Color::hex(0xff0000))
            .clip(ClipShape::path(|s| {
                Path::rect(Rect::new(5.0, 5.0, s.width - 10.0, s.height - 10.0))
            }))
    });
    let layers = clip_layers(&rect_ui);
    assert_eq!(layers.len(), 1);
    assert!(
        matches!(layers[0].1, Some(Clip::Shape(s)) if s.rect == Rect::new(5.0, 5.0, 90.0, 90.0))
    );

    let rrect_ui = Harness::new(|_| {
        row()
            .size(100.0)
            .bg(Color::hex(0x00ff00))
            .clip(ClipShape::path(|s| {
                Shape::rounded(Rect::new(0.0, 0.0, s.width, s.height), Corners::from(16.0))
                    .to_path()
            }))
    });
    let layers = clip_layers(&rrect_ui);
    assert_eq!(layers.len(), 1);
    assert!(matches!(layers[0].1, Some(Clip::Shape(s)) if s.radii == Corners::from(16.0)));

    let circle_ui = Harness::new(|_| {
        row()
            .size(80.0)
            .bg(Color::hex(0x0000ff))
            .clip(ClipShape::circle(pct(50.0)))
    });
    let layers = clip_layers(&circle_ui);
    assert_eq!(layers.len(), 1);
    assert!(matches!(layers[0].1, Some(Clip::Shape(s)) if s.radii == Corners::from(40.0)));

    let poly_rect = Harness::new(|_| {
        row()
            .size(100.0)
            .bg(Color::hex(0x0000ff))
            .clip(ClipShape::polygon([
                (pct(0.0), pct(0.0)),
                (pct(100.0), pct(0.0)),
                (pct(100.0), pct(100.0)),
                (pct(0.0), pct(100.0)),
            ]))
    });
    let layers = clip_layers(&poly_rect);
    assert_eq!(layers.len(), 1);
    assert!(matches!(layers[0].1, Some(Clip::Shape(_))));
}

#[test]
fn path_clip_arc_is_reused_across_repaints() {
    let toggle: Rc<Cell<Option<Signal<bool>>>> = Rc::default();
    let out = toggle.clone();
    let mut ui = Harness::new(move |cx| {
        let on = cx.signal(false);
        out.set(Some(on));
        row()
            .gap(16.0)
            .child(
                row()
                    .size(80.0)
                    .bg(Color::hex(0x2563eb))
                    .clip(ClipShape::polygon([
                        (pct(50.0), pct(0.0)),
                        (pct(100.0), pct(100.0)),
                        (pct(0.0), pct(100.0)),
                    ])),
            )
            .child(row().size(40.0).bg_rx(move || {
                if on.get() {
                    Color::hex(0xef4444)
                } else {
                    Color::hex(0x22c55e)
                }
            }))
    });
    let first = match &clip_layers(&ui)[0].1 {
        Some(Clip::Path(p, _)) => Arc::clone(p),
        other => panic!("expected Clip::Path, got {other:?}"),
    };
    toggle.get().unwrap().set(true);
    ui.frame();
    let second = match &clip_layers(&ui)[0].1 {
        Some(Clip::Path(p, _)) => Arc::clone(p),
        other => panic!("expected Clip::Path, got {other:?}"),
    };
    assert!(Arc::ptr_eq(&first, &second));
}

#[test]
fn hit_hover_and_cursor_follow_shape_and_holes() {
    let log: Rc<RefCell<Vec<&'static str>>> = Rc::default();
    let behind_log = log.clone();
    let front_log = log.clone();
    let mut ui = Harness::new(move |_| {
        stack()
            .size(120.0)
            .child(
                row()
                    .size(120.0)
                    .bg(Color::hex(0x94a3b8))
                    .cursor(CursorIcon::Text)
                    .on_click(move || behind_log.borrow_mut().push("behind")),
            )
            .child(
                row()
                    .size(120.0)
                    .bg(Color::hex(0x2563eb))
                    .cursor(CursorIcon::Pointer)
                    .focusable(true)
                    .role(Role::Button)
                    .aria_label("donut")
                    .clip(
                        ClipShape::path(|s| {
                            let mut p = Path::rect(Rect::new(0.0, 0.0, s.width, s.height));
                            let inset = 30.0;
                            p.move_to(Point::new(inset, inset))
                                .line_to(Point::new(s.width - inset, inset))
                                .line_to(Point::new(s.width - inset, s.height - inset))
                                .line_to(Point::new(inset, s.height - inset))
                                .close();
                            p
                        })
                        .fill_rule(FillRule::EvenOdd),
                    )
                    .on_click(move || front_log.borrow_mut().push("donut")),
            )
    });

    // Ring hit: hits "donut" with pointer cursor.
    ui.move_to(10.0, 10.0);
    assert_eq!(last_cursor(&mut ui), Some(CursorIcon::Pointer));
    ui.click_at(10.0, 10.0);
    assert_eq!(*log.borrow(), ["donut"]);

    // Hole hit: passes through to "behind" with text cursor!
    log.borrow_mut().clear();
    ui.move_to(60.0, 60.0);
    assert_eq!(last_cursor(&mut ui), Some(CursorIcon::Text));
    ui.click_at(60.0, 60.0);
    assert_eq!(*log.borrow(), ["behind"]);

    // Accessibility tree still exposes the button unchanged.
    assert!(
        ui.ui
            .access_tree()
            .iter()
            .any(|n| n.name.as_ref() == "donut")
    );
}

#[test]
fn negative_inset_clips_outside_box_and_hits_overflowing_child() {
    let clicked = Rc::new(Cell::new(false));
    let hit = clicked.clone();
    let mut ui = Harness::new(move |_| {
        column().padding(40.0).child(
            stack()
                .size(60.0)
                .bg(Color::hex(0x0f172a))
                .clip(ClipShape::inset(-20.0))
                .child(
                    row()
                        .absolute()
                        .left(-15.0)
                        .top(10.0)
                        .width(20.0)
                        .height(40.0)
                        .bg(Color::hex(0xef4444))
                        .on_click(move || hit.set(true)),
                ),
        )
    });
    let layers = clip_layers(&ui);
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].0, Rect::new(20.0, 20.0, 100.0, 100.0));

    // Click inside the overflowing child at x = 30 (outside parent box 40..100).
    ui.click_at(30.0, 60.0);
    assert!(clicked.get());
}

#[test]
fn prop_clip_interpolates_matching_shapes_and_switches_otherwise() {
    let state: Rc<Cell<Option<Signal<u8>>>> = Rc::default();
    let out = state.clone();
    let mut ui = Harness::new(move |cx| {
        let mode = cx.signal(0u8);
        out.set(Some(mode));
        row()
            .size(100.0)
            .bg(Color::hex(0x2563eb))
            .transition(Transition::new([Prop::Clip], ms(100), Ease::LINEAR))
            .clip_rx(move || match mode.get() {
                0 => ClipShape::circle(20.0),
                1 => ClipShape::circle(40.0),
                _ => ClipShape::polygon([
                    (pct(50.0), pct(0.0)),
                    (pct(100.0), pct(100.0)),
                    (pct(0.0), pct(100.0)),
                ]),
            })
    });
    let sig = state.get().unwrap();
    // Circle 20 -> Circle 40 interpolates linearly at 50ms -> radius 30.
    sig.set(1);
    ui.frame();
    ui.advance(50);
    ui.frame();
    match &clip_layers(&ui)[0].1 {
        Some(Clip::Shape(s)) => assert!((s.radii.top_left - 30.0).abs() < 1.5, "got {:?}", s.radii),
        other => panic!("expected interpolated circle shape, got {other:?}"),
    }

    // Circle -> Polygon switches immediately.
    sig.set(2);
    ui.frame();
    assert!(matches!(clip_layers(&ui)[0].1, Some(Clip::Path(..))));
}

#[test]
fn changing_clip_repaints_old_and_new_coverage_only() {
    let sig_cell: Rc<Cell<Option<Signal<bool>>>> = Rc::default();
    let out = sig_cell.clone();
    let mut ui = Harness::with(
        move |cx| {
            let big = cx.signal(false);
            out.set(Some(big));
            row().size(400.0).child(
                row()
                    .absolute()
                    .left(40.0)
                    .top(40.0)
                    .size(200.0)
                    .bg(Color::hex(0x2563eb))
                    .clip_rx(move || {
                        if big.get() {
                            ClipShape::circle(40.0)
                        } else {
                            ClipShape::circle(20.0)
                        }
                    }),
            )
        },
        UiConfig {
            size: Size::new(400.0, 400.0),
            scale: 1.0,
            ..UiConfig::default()
        },
    );
    let mut tracker = DamageTracker::new();
    let mut r_full = CpuRenderer::new();
    let mut r_part = CpuRenderer::new();
    let scene0 = ui.ui.scene().clone();
    tracker.update(&scene0);
    let full0 = render_full(&scene0, &mut r_full);
    let mut part = full0.clone();

    sig_cell.get().unwrap().set(true);
    ui.frame();
    let scene1 = ui.ui.scene().clone();
    let damage = tracker.update(&scene1);
    let rects: Vec<_> = damage.rects(scene1.size).collect();
    assert!(!rects.is_empty());
    // Must only cover the 80x80 circle around center (140, 140), not the 200x200 card or 400x400 viewport.
    for rect in &rects {
        assert!(
            rect.width <= 84 && rect.height <= 84,
            "unexpected large damage: {rect:?}"
        );
    }
    let (w, h) = scene1.size;
    r_part.render(
        &scene1,
        &damage,
        &mut NoGlyphs,
        &mut Target::new(&mut part, w, h),
    );
    let full1 = render_full(&scene1, &mut r_full);
    assert_eq!(part, full1, "partial frame differed from full frame");
}

#[test]
fn scale_125_aligns_circle_and_inset_to_device_edges() {
    let ui = Harness::with(
        |_| {
            row()
                .padding(10.0)
                .gap(10.0)
                .child(
                    row()
                        .size(80.0)
                        .bg(Color::hex(0x2563eb))
                        .clip(ClipShape::circle(pct(50.0))),
                )
                .child(
                    row()
                        .size(80.0)
                        .bg(Color::hex(0x16a34a))
                        .clip(ClipShape::inset(0.0)),
                )
        },
        UiConfig {
            size: Size::new(240.0, 120.0),
            scale: 1.25,
            ..UiConfig::default()
        },
    );
    let layers = clip_layers(&ui);
    assert_eq!(layers.len(), 2);
    // Logical 10..90 at 1.25 -> snapped 13..113 (100x100 physical px), radius 50.
    match layers[0].1.as_ref() {
        Some(Clip::Shape(s)) => {
            assert_eq!(s.rect, Rect::new(13.0, 13.0, 100.0, 100.0));
            assert_eq!(s.radii, Corners::from(50.0));
        }
        other => panic!("expected fast circle shape, got {other:?}"),
    }
    // Logical 100..180 at 1.25 -> snapped 125..225 (100x100 physical px).
    match layers[1].1.as_ref() {
        Some(Clip::Shape(s)) => {
            assert_eq!(s.rect, Rect::new(125.0, 13.0, 100.0, 100.0));
        }
        other => panic!("expected fast inset shape, got {other:?}"),
    }
}

#[test]
fn polygon_animation_same_count_interpolates_and_different_count_switches() {
    let sig_cell: Rc<Cell<Option<Signal<u8>>>> = Rc::default();
    let out = sig_cell.clone();
    let mut ui = Harness::new(move |cx| {
        let mode = cx.signal(0u8);
        out.set(Some(mode));
        row()
            .size(100.0)
            .bg(Color::hex(0x2563eb))
            .transition(Transition::new([Prop::Clip], ms(100), Ease::LINEAR))
            .clip_rx(move || match mode.get() {
                0 => ClipShape::polygon([
                    (pct(0.0), pct(0.0)),
                    (pct(100.0), pct(0.0)),
                    (pct(50.0), pct(100.0)),
                ]),
                1 => ClipShape::polygon([
                    (pct(50.0), pct(0.0)),
                    (pct(100.0), pct(100.0)),
                    (pct(0.0), pct(100.0)),
                ]),
                _ => ClipShape::polygon([
                    (pct(50.0), pct(0.0)),
                    (pct(100.0), pct(50.0)),
                    (pct(50.0), pct(100.0)),
                    (pct(0.0), pct(50.0)),
                ]),
            })
    });
    let sig = sig_cell.get().unwrap();
    sig.set(1);
    ui.frame();
    ui.advance(50);
    ui.frame();
    match &clip_layers(&ui)[0].1 {
        Some(Clip::Path(p, _)) => {
            let Some(mara_scene::PathVerb::MoveTo(pt)) = p.verbs().first() else {
                panic!("expected MoveTo");
            };
            assert!(
                (pt.x - 25.0).abs() < 2.0,
                "expected ~25.0 midpoint, got {}",
                pt.x
            );
        }
        other => panic!("expected interpolated polygon path, got {other:?}"),
    }

    // 3 -> 4 points switches immediately.
    sig.set(2);
    ui.frame();
    match &clip_layers(&ui)[0].1 {
        Some(Clip::Path(p, _)) => {
            let Some(mara_scene::PathVerb::MoveTo(pt)) = p.verbs().first() else {
                panic!("expected MoveTo");
            };
            assert!(
                (pt.x - 50.0).abs() < 0.5,
                "expected immediate switch to 50.0, got {}",
                pt.x
            );
        }
        other => panic!("expected switched polygon path, got {other:?}"),
    }
}

#[test]
fn print_style_sizes() {
    let sizes = (
        std::mem::size_of::<mara_ui::ClipShape>(),
        std::mem::size_of::<mara_ui::Background>(),
    );
    assert_eq!(sizes.0, 8, "ClipShape should be 8 bytes, got {}", sizes.0);
}

#[test]
fn path_clip_damage_is_exact_and_matches_full_frame() {
    let sig_cell: Rc<Cell<Option<Signal<bool>>>> = Rc::default();
    let out = sig_cell.clone();
    let mut ui = Harness::with(
        move |cx| {
            let expanded = cx.signal(false);
            out.set(Some(expanded));
            stack().size(400.0).bg(Color::WHITE).child(
                stack()
                    .absolute()
                    .left(100.0)
                    .top(100.0)
                    .size(100.0)
                    .bg(Color::hex(0x0ea5e9))
                    .clip_rx(move || {
                        if expanded.get() {
                            ClipShape::inset(-20.0)
                        } else {
                            ClipShape::polygon([
                                (pct(50.0), pct(0.0)),
                                (pct(100.0), pct(100.0)),
                                (pct(0.0), pct(100.0)),
                            ])
                        }
                    })
                    .child(
                        row()
                            .absolute()
                            .left(-15.0)
                            .top(-15.0)
                            .size(130.0)
                            .bg(Color::hex(0x1e293b)),
                    ),
            )
        },
        UiConfig {
            size: Size::new(400.0, 400.0),
            scale: 1.0,
            ..UiConfig::default()
        },
    );
    let mut tracker = DamageTracker::new();
    let mut r_full = CpuRenderer::new();
    let mut r_part = CpuRenderer::new();
    let scene0 = ui.ui.scene().clone();
    tracker.update(&scene0);
    let mut part = render_full(&scene0, &mut r_full);

    sig_cell.get().unwrap().set(true);
    ui.frame();
    let scene1 = ui.ui.scene().clone();
    let damage = tracker.update(&scene1);
    let rects: Vec<_> = damage.rects(scene1.size).collect();
    assert!(!rects.is_empty());
    // Must stay within old (100..200) U new (80..220) = 140x140.
    for rect in &rects {
        assert!(
            rect.x >= 78 && rect.y >= 78 && rect.right() <= 222 && rect.bottom() <= 222,
            "damage leaked outside old/new clip bounds: {rect:?}"
        );
    }
    let (w, h) = scene1.size;
    r_part.render(
        &scene1,
        &damage,
        &mut NoGlyphs,
        &mut Target::new(&mut part, w, h),
    );
    let full1 = render_full(&scene1, &mut r_full);
    assert_eq!(part, full1, "partial frame differed from full frame");
}

#[test]
fn empty_clip_renders_nothing_and_misses_clicks_but_keeps_a11y() {
    let clicked = Rc::new(Cell::new(false));
    let hit = clicked.clone();
    let mut ui = Harness::new(move |_| {
        row()
            .size(100.0)
            .bg(Color::hex(0xef4444))
            .role(Role::Button)
            .aria_label("hidden-shape")
            .focusable(true)
            .clip(ClipShape::circle(0.0))
            .on_click(move || hit.set(true))
    });
    assert!(
        clip_layers(&ui).is_empty(),
        "empty clip should emit no layer"
    );
    ui.click_at(50.0, 50.0);
    assert!(!clicked.get());
    assert!(
        ui.ui
            .access_tree()
            .iter()
            .any(|n| n.name.as_ref() == "hidden-shape")
    );
}

#[test]
fn clip_composes_with_opacity_blur_transform_mask_and_nested_clip() {
    let ui = Harness::new(|_| {
        row()
            .size(120.0)
            .bg(Color::hex(0x2563eb))
            .opacity(0.6)
            .rotate(15.0)
            .filter(Filter::Blur(2.0))
            .mask(linear_gradient(90.0, [Color::BLACK, Color::TRANSPARENT]))
            .clip(ClipShape::circle(pct(50.0)))
            .child(
                row()
                    .size(80.0)
                    .bg(Color::hex(0xf59e0b))
                    .clip(ClipShape::polygon([
                        (pct(50.0), pct(0.0)),
                        (pct(100.0), pct(100.0)),
                        (pct(0.0), pct(100.0)),
                    ])),
            )
    });
    let layers = clip_layers(&ui);
    assert_eq!(layers.len(), 2);
    // Outer layer has both effects and rotated circle (upgraded to Clip::Path).
    assert!(matches!(layers[0].1, Some(Clip::Path(..))));
    assert!(matches!(layers[1].1, Some(Clip::Path(..))));

    let mut r = CpuRenderer::new();
    let px = render_full(ui.ui.scene(), &mut r);
    assert!(
        px.iter()
            .any(|&p| p != ui.ui.scene().clear.to_premul_bgra8())
    );
}

#[test]
fn rotated_clip_hit_test_follows_rotated_shape() {
    let clicked = Rc::new(Cell::new(false));
    let hit = clicked.clone();
    let mut ui = Harness::new(move |_| {
        row()
            .absolute()
            .left(100.0)
            .top(100.0)
            .size(100.0)
            .rotate(90.0)
            .bg(Color::hex(0x2563eb))
            // Top half only in local coords (y: 0..50). After 90 deg CW around (150, 150),
            // local top half moves to the RIGHT half (x: 150..200)!
            .clip(ClipShape::inset((0.0, 0.0, 50.0, 0.0)))
            .on_click(move || hit.set(true))
    });
    // Left half (unclipped in local bottom half) should miss.
    ui.click_at(125.0, 150.0);
    assert!(!clicked.get());
    // Right half (clipped local top half rotated 90 deg CW) should hit.
    ui.click_at(175.0, 150.0);
    assert!(clicked.get());
}

#[test]
fn video_and_image_are_clipped_by_clip_shape() {
    use mara_scene::{Image, ImageId, VideoFrame, VideoPlane, VideoSource};
    let pixels = vec![0xffff_0000u32; 64 * 64];
    let img = Image::new(ImageId(99), (64, 64), 0, pixels);
    let source = VideoSource::new();
    let data: Vec<u8> = [255, 0, 0, 255].repeat(64 * 64);
    let frame = VideoFrame::bgra(64, 64, VideoPlane::new(data, 64 * 4)).expect("frame");
    source.push(frame);
    let ui = Harness::with(
        move |_| {
            row()
                .size(160.0)
                .bg(Color::WHITE)
                .child(
                    image(img)
                        .absolute()
                        .left(10.0)
                        .top(10.0)
                        .size(64.0)
                        .clip(ClipShape::circle(pct(50.0))),
                )
                .child(
                    video(&source)
                        .absolute()
                        .left(86.0)
                        .top(10.0)
                        .size(64.0)
                        .clip(ClipShape::circle(pct(50.0))),
                )
        },
        UiConfig {
            size: Size::new(160.0, 84.0),
            scale: 1.0,
            ..UiConfig::default()
        },
    );
    let mut r = CpuRenderer::new();
    let px = render_full(ui.ui.scene(), &mut r);
    let white = Color::WHITE.to_premul_bgra8();
    // Corners of both 64x64 boxes must remain white (clipped away by circle).
    assert_eq!(px[10 * 160 + 10], white, "image corner not clipped");
    assert_eq!(px[10 * 160 + 86], white, "video corner not clipped");
    // Centers must be painted red (image) and blue (video).
    assert_eq!(px[42 * 160 + 42], 0xffff_0000u32, "image center missing");
    assert_eq!(px[42 * 160 + 118], 0xff00_00ffu32, "video center missing");
}

#[test]
#[ignore = "measurement, run by hand in release"]
fn bench_300x300_card_cpu() {
    use std::time::Instant;
    let build = |mode: u8| {
        Harness::with(
            move |_| {
                let mut card = stack()
                    .absolute()
                    .left(50.0)
                    .top(50.0)
                    .size(300.0)
                    .bg(Color::hex(0x2563eb))
                    .border(2.0, Color::hex(0x0f172a))
                    .child(
                        row()
                            .absolute()
                            .left(20.0)
                            .top(20.0)
                            .size(120.0)
                            .bg(Color::hex(0xf59e0b)),
                    );
                card = match mode {
                    1 => card.clip(ClipShape::circle(pct(50.0))),
                    2 => card.clip(ClipShape::polygon([
                        (pct(50.0), pct(0.0)),
                        (pct(100.0), pct(38.0)),
                        (pct(82.0), pct(100.0)),
                        (pct(18.0), pct(100.0)),
                        (pct(0.0), pct(38.0)),
                    ])),
                    3 => card.clip(
                        ClipShape::path(|s| {
                            let mut p = Path::rect(Rect::new(0.0, 0.0, s.width, s.height));
                            p.move_to(Point::new(75.0, 75.0))
                                .line_to(Point::new(s.width - 75.0, 75.0))
                                .line_to(Point::new(s.width - 75.0, s.height - 75.0))
                                .line_to(Point::new(75.0, s.height - 75.0))
                                .close();
                            p
                        })
                        .fill_rule(FillRule::EvenOdd),
                    ),
                    _ => card,
                };
                stack().size(400.0).bg(Color::WHITE).child(card)
            },
            UiConfig {
                size: Size::new(400.0, 400.0),
                scale: 1.0,
                ..UiConfig::default()
            },
        )
    };
    let names = ["unclipped", "circle_shape", "pentagon_path", "hole_path"];
    let mut r = CpuRenderer::new();
    let mut px = vec![0u32; 400 * 400];
    for (mode, name) in names.iter().enumerate() {
        let ui = build(mode as u8);
        let scene = ui.ui.scene();
        // Warmup
        r.render(
            scene,
            &Damage::Full,
            &mut NoGlyphs,
            &mut Target::new(&mut px, 400, 400),
        );
        let mut samples = Vec::new();
        for _ in 0..5 {
            let t0 = Instant::now();
            for _ in 0..50 {
                r.render(
                    scene,
                    &Damage::Full,
                    &mut NoGlyphs,
                    &mut Target::new(&mut px, 400, 400),
                );
            }
            samples.push(t0.elapsed().as_secs_f64() * 1e3 / 50.0);
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "{name:14} median {:.4} ms  min {:.4} ms  max {:.4} ms (n=5, 50 frames/run)",
            samples[2], samples[0], samples[4]
        );
    }
}
