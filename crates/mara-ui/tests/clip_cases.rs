//! C1b tests: clip_cache cleanup, invalid/empty shapes, filter/backdrop ordering,
//! scrolling (whole and fractional), overlays/tooltips, and focus rings.

mod common;

use common::Harness;
use mara_cpu::{CpuRenderer, Target};
use mara_scene::{Damage, DamageTracker, Filter, GlyphBitmap, GlyphKey, GlyphSource, Op};
use mara_types::{Color, Point, Rect, Size};
use mara_ui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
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

fn bgra(c: Color) -> u32 {
    c.to_premul_bgra8()
}

#[test]
fn invalid_and_empty_clips_hide_content_instead_of_drawing_uncut() {
    let cases: Vec<(&str, Size, ClipShape)> = vec![
        (
            "zero_size_pct_circle",
            Size::new(0.0, 0.0),
            ClipShape::circle(pct(50.0)),
        ),
        (
            "circle_radius_zero",
            Size::new(80.0, 80.0),
            ClipShape::circle(0.0),
        ),
        (
            "circle_radius_nan",
            Size::new(80.0, 80.0),
            ClipShape::circle(f32::NAN),
        ),
        (
            "circle_radius_inf",
            Size::new(80.0, 80.0),
            ClipShape::circle(f32::INFINITY),
        ),
        (
            "circle_center_nan",
            Size::new(80.0, 80.0),
            ClipShape::circle(20.0).at(f32::NAN, 40.0),
        ),
        (
            "ellipse_rx_inf",
            Size::new(80.0, 80.0),
            ClipShape::ellipse(f32::INFINITY, 20.0),
        ),
        (
            "inset_larger_than_box",
            Size::new(80.0, 80.0),
            ClipShape::inset(50.0),
        ),
        (
            "inset_nan",
            Size::new(80.0, 80.0),
            ClipShape::inset(f32::NAN),
        ),
        (
            "inset_neg_inf",
            Size::new(80.0, 80.0),
            ClipShape::inset(f32::NEG_INFINITY),
        ),
        (
            "inset_radius_nan",
            Size::new(80.0, 80.0),
            ClipShape::inset(4.0).radius(f32::NAN),
        ),
        (
            "poly_0",
            Size::new(80.0, 80.0),
            ClipShape::polygon(Vec::<(f32, f32)>::new()),
        ),
        (
            "poly_1",
            Size::new(80.0, 80.0),
            ClipShape::polygon([(0.0, 0.0)]),
        ),
        (
            "poly_2",
            Size::new(80.0, 80.0),
            ClipShape::polygon([(0.0, 0.0), (80.0, 80.0)]),
        ),
        (
            "poly_nan",
            Size::new(80.0, 80.0),
            ClipShape::polygon([(f32::NAN, 0.0), (80.0, 0.0), (40.0, 80.0)]),
        ),
        (
            "poly_inf",
            Size::new(80.0, 80.0),
            ClipShape::polygon([(f32::INFINITY, 0.0), (80.0, 0.0), (40.0, 80.0)]),
        ),
        (
            "path_nan",
            Size::new(80.0, 80.0),
            ClipShape::path(|_| {
                let mut p = Path::rect(Rect::new(0.0, 0.0, 80.0, 80.0));
                p.line_to(Point::new(f32::NAN, 10.0));
                p
            }),
        ),
    ];

    let mut r = CpuRenderer::new();
    let white = bgra(Color::WHITE);
    for (name, box_size, shape) in cases {
        let ui = Harness::with(
            move |_| {
                stack().size(120.0).bg(Color::WHITE).child(
                    row()
                        .absolute()
                        .left(20.0)
                        .top(20.0)
                        .width(box_size.width)
                        .height(box_size.height)
                        .bg(Color::hex(0xef4444))
                        .clip(shape)
                        .child(
                            row()
                                .absolute()
                                .left(0.0)
                                .top(0.0)
                                .size(40.0)
                                .bg(Color::hex(0xef4444)),
                        ),
                )
            },
            UiConfig {
                size: Size::new(120.0, 120.0),
                scale: 1.0,
                ..UiConfig::default()
            },
        );
        let px = render_full(ui.ui.scene(), &mut r);
        assert!(
            px.iter().all(|&p| p == white),
            "case {name} leaked uncut pixels"
        );
    }
}

#[test]
fn removing_clip_drops_cached_path_and_renders_uncut() {
    let toggle: Rc<Cell<Option<Signal<bool>>>> = Rc::default();
    let out = toggle.clone();
    let mut ui = Harness::with(
        move |cx| {
            let clipped = cx.signal(true);
            out.set(Some(clipped));
            stack().size(120.0).bg(Color::WHITE).child(
                row()
                    .absolute()
                    .left(10.0)
                    .top(10.0)
                    .size(80.0)
                    .bg(Color::hex(0x2563eb))
                    .clip_rx(move || {
                        if clipped.get() {
                            ClipShape::polygon([
                                (pct(50.0), pct(0.0)),
                                (pct(100.0), pct(100.0)),
                                (pct(0.0), pct(100.0)),
                            ])
                        } else {
                            ClipShape::none()
                        }
                    }),
            )
        },
        UiConfig {
            size: Size::new(120.0, 120.0),
            scale: 1.0,
            ..UiConfig::default()
        },
    );
    let first_arc = ui
        .ui
        .scene()
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::PushLayer(l) => match &l.clip {
                Some(mara_scene::Clip::Path(p, _)) => Some(std::sync::Arc::downgrade(p)),
                _ => None,
            },
            _ => None,
        })
        .expect("cached path arc");
    let px_clipped = {
        let mut r = CpuRenderer::new();
        render_full(ui.ui.scene(), &mut r)
    };
    // Top-left corner (12, 12) is outside triangle -> white.
    assert_eq!(px_clipped[12 * 120 + 12], bgra(Color::WHITE));

    toggle.get().unwrap().set(false);
    ui.frame();
    // Both scene op and Tree::clip_cache must have released the path (CpuRenderer dropped above).
    assert!(
        first_arc.upgrade().is_none(),
        "Tree::clip_cache retained path after removing clip"
    );
    let mut r = CpuRenderer::new();
    let px_uncut = render_full(ui.ui.scene(), &mut r);
    assert_eq!(px_uncut[12 * 120 + 12], bgra(Color::hex(0x2563eb)));
    // Re-enabling clip works cleanly.
    toggle.get().unwrap().set(true);
    ui.frame();
    let px_again = render_full(ui.ui.scene(), &mut r);
    assert_eq!(px_again, px_clipped);
}

#[test]
fn clip_applies_after_blur_filter() {
    let ui = Harness::with(
        |_| {
            stack().size(160.0).bg(Color::WHITE).child(
                row()
                    .absolute()
                    .left(30.0)
                    .top(30.0)
                    .size(100.0)
                    .bg(Color::hex(0xef4444))
                    .filter(Filter::Blur(8.0))
                    .clip(ClipShape::inset(10.0)),
            )
        },
        UiConfig {
            size: Size::new(160.0, 160.0),
            scale: 1.0,
            ..UiConfig::default()
        },
    );
    let mut r = CpuRenderer::new();
    let px = render_full(ui.ui.scene(), &mut r);
    let white = bgra(Color::WHITE);
    // Outside the inset clip (40..120), pixels must be pure white even though blur sigma=8 spreads past the edge.
    assert_eq!(px[35 * 160 + 80], white, "blur leaked outside clip");
    assert_eq!(px[80 * 160 + 35], white, "blur leaked outside clip");
    // Center stays solid red (or nearly solid red).
    let center = px[80 * 160 + 80];
    let red = (center >> 16) & 0xff;
    let green = (center >> 8) & 0xff;
    assert!(
        red > 220 && green < 80,
        "expected red center, got {center:#x}"
    );
}

#[test]
fn clip_cuts_backdrop_blur_to_shape() {
    let ui = Harness::with(
        |_| {
            stack()
                .size(160.0)
                .bg(Color::WHITE)
                // Sharp vertical stripe behind the glass card.
                .child(
                    row()
                        .absolute()
                        .left(76.0)
                        .top(0.0)
                        .width(8.0)
                        .height(160.0)
                        .bg(Color::BLACK),
                )
                .child(
                    row()
                        .absolute()
                        .left(30.0)
                        .top(30.0)
                        .size(100.0)
                        .backdrop_blur(10.0)
                        .clip(ClipShape::circle(pct(50.0))),
                )
        },
        UiConfig {
            size: Size::new(160.0, 160.0),
            scale: 1.0,
            ..UiConfig::default()
        },
    );
    let mut r = CpuRenderer::new();
    let px = render_full(ui.ui.scene(), &mut r);
    let white = bgra(Color::WHITE);
    // Inside the 100x100 box (30..130) and within 3*sigma=30px of the stripe (76..84),
    // but strictly outside the circle (center 80,80 r=50): dx=-20, dy=-48 -> dist=52.0 > 50.
    assert_eq!(
        px[32 * 160 + 60],
        white,
        "backdrop blur leaked outside circle"
    );
    // Inside the circle next to the stripe (y=80, x=72) must be darkened by the blur.
    let inside = px[80 * 160 + 72];
    let r_ch = (inside >> 16) & 0xff;
    assert!(
        r_ch < 250,
        "expected blurred stripe inside circle, got {inside:#x}"
    );
}

#[test]
fn clip_on_scroll_container_and_child_matches_full_frame_whole_and_fractional() {
    let handle_cell: Rc<RefCell<Option<ScrollHandle>>> = Rc::default();
    let out = handle_cell.clone();
    let mut ui = Harness::with(
        move |cx| {
            let scroll = cx.scroll_handle();
            *out.borrow_mut() = Some(scroll.clone());
            stack().size(200.0).bg(Color::WHITE).child(
                column()
                    .absolute()
                    .left(20.0)
                    .top(20.0)
                    .size(160.0)
                    .overflow(Overflow::Scroll)
                    .scroll_handle(scroll)
                    .bg(Color::hex(0xf1f5f9))
                    .clip(ClipShape::circle(pct(50.0)))
                    .children((0..10).map(|i| {
                        row()
                            .height(40.0)
                            .shrink(0.0)
                            .bg(if i % 2 == 0 {
                                Color::hex(0x2563eb)
                            } else {
                                Color::hex(0xf59e0b)
                            })
                            .clip(ClipShape::inset(4.0).radius(8.0))
                    })),
            )
        },
        UiConfig {
            size: Size::new(200.0, 200.0),
            scale: 1.25,
            ..UiConfig::default()
        },
    );
    let mut tracker = DamageTracker::new();
    let mut r_full = CpuRenderer::new();
    let mut r_part = CpuRenderer::new();
    let s0 = ui.ui.scene().clone();
    tracker.update(&s0);
    let mut part = render_full(&s0, &mut r_full);

    let scroll = handle_cell.borrow().clone().unwrap();
    for offset in [24.0f32, 37.5, 64.0, 91.25] {
        scroll.jump_to(Point::new(0.0, offset));
        ui.frame();
        let scene = ui.ui.scene().clone();
        let update = tracker.update_scrolling(&scene);
        let (w, h) = scene.size;
        if let Some(m) = update.moved {
            mara_cpu::shift(&mut Target::new(&mut part, w, h), &m);
        }
        r_part.render(
            &scene,
            &update.damage,
            &mut NoGlyphs,
            &mut Target::new(&mut part, w, h),
        );
        let full = render_full(&scene, &mut r_full);
        assert_eq!(part, full, "partial != full at scroll offset {offset}");
    }
}

#[test]
fn tooltip_or_overlay_on_clipped_element_is_not_cut() {
    let mut ui = Harness::with(
        |cx| {
            let open = cx.signal(true);
            let anchor = cx.node_ref();
            stack().size(240.0).bg(Color::WHITE).child(
                row()
                    .absolute()
                    .left(20.0)
                    .top(20.0)
                    .size(40.0)
                    .bg(Color::hex(0x2563eb))
                    .clip(ClipShape::circle(pct(50.0)))
                    .node_ref(anchor.clone())
                    .child(overlay(open, Overlay::popover().anchor(anchor), |_| {
                        row().size(120.0).bg(Color::hex(0x16a34a))
                    })),
            )
        },
        UiConfig {
            size: Size::new(240.0, 240.0),
            scale: 1.0,
            ..UiConfig::default()
        },
    );
    ui.frame();
    // Overlay popup renders in its own layer outside the parent's PushLayer clip.
    let mut depth = 0usize;
    let mut green_depth = None;
    for op in ui.ui.scene().ops() {
        match op {
            Op::PushLayer(l) if l.clip.is_some() => depth += 1,
            Op::PopLayer if depth > 0 => depth -= 1,
            Op::Rect(r) if r.brush == mara_scene::Brush::Solid(Color::hex(0x16a34a)) => {
                green_depth = Some(depth);
            }
            _ => {}
        }
    }
    assert_eq!(green_depth, Some(0), "overlay was drawn inside parent clip");
}

#[test]
fn focus_ring_shadow_is_clipped_by_element_clip() {
    let mut ui = Harness::with(
        |_| {
            stack().size(160.0).bg(Color::WHITE).child(
                row()
                    .absolute()
                    .left(40.0)
                    .top(40.0)
                    .size(80.0)
                    .bg(Color::hex(0x2563eb))
                    .focusable(true)
                    .autofocus()
                    .shadow(Shadow::new(0.0, 0.0, 0.0, Color::hex(0xfacc15)).spread(8.0))
                    .clip(ClipShape::inset(0.0)),
            )
        },
        UiConfig {
            size: Size::new(160.0, 160.0),
            scale: 1.0,
            ..UiConfig::default()
        },
    );
    ui.frame();
    let mut r = CpuRenderer::new();
    let px = render_full(ui.ui.scene(), &mut r);
    // Outset focus ring outside the clip (x=36, y=80) is cut away, matching CSS clip-path.
    assert_eq!(px[80 * 160 + 36], bgra(Color::WHITE));
}
