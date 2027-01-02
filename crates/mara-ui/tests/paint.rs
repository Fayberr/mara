//! What ends up in the scene: snapping, layers, culling, order and transforms.

mod common;

use common::{Harness, rect_of, rects};
use mara_scene::host::WindowContent;
use mara_scene::{Brush, Clip, Filter, Op, Scene};
use mara_types::Affine;
use mara_ui::prelude::*;
use mara_ui::{Point, Rect, UiConfig};

const RED: Color = Color::hex(0xff0000);
const GREEN: Color = Color::hex(0x00ff00);
const BLUE: Color = Color::hex(0x0000ff);

fn scaled(root: impl FnOnce(Scope) -> Element, scale: f32) -> Harness {
    Harness::with(
        root,
        UiConfig {
            size: Size::new(200.0, 100.0),
            scale,
            ..UiConfig::default()
        },
    )
}

fn layers(scene: &Scene) -> Vec<&mara_scene::Layer> {
    scene
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::PushLayer(layer) => Some(layer),
            _ => None,
        })
        .collect()
}

#[test]
fn edges_snap_without_gaps_at_scale_1_25() {
    let ui = scaled(
        |_| {
            column()
                .padding(1.0)
                .child(row().height(10.0).bg(RED))
                .child(row().height(10.0).bg(GREEN))
                .child(row().height(10.0).bg(BLUE))
        },
        1.25,
    );
    let scene = ui.ui.scene();
    assert_eq!(scene.size, (250, 125));
    // Logical 1..11, 11..21, 21..31 and x 1..199.
    assert_eq!(rect_of(scene, RED), Some(Rect::new(1.0, 1.0, 248.0, 13.0)));
    assert_eq!(
        rect_of(scene, GREEN),
        Some(Rect::new(1.0, 14.0, 248.0, 12.0))
    );
    assert_eq!(
        rect_of(scene, BLUE),
        Some(Rect::new(1.0, 26.0, 248.0, 13.0))
    );
}

#[test]
fn borders_are_whole_pixels_and_never_vanish() {
    let ui = scaled(
        |_| {
            column()
                .child(row().height(10.0).border(0.2, RED))
                .child(row().height(10.0).border(2.0, GREEN))
        },
        1.25,
    );
    let widths: Vec<f32> = ui
        .ui
        .scene()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Border(border) => Some(border.widths.top),
            _ => None,
        })
        .collect();
    // 2 logical pixels are 2.5 physical ones, which browsers round down.
    assert_eq!(widths, [1.0, 2.0]);
}

#[test]
fn baselines_land_on_whole_pixels() {
    let ui = scaled(
        |_| column().padding(3.3).font_size(13.0).child("abc def"),
        1.25,
    );
    let run = ui
        .ui
        .scene()
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Glyphs(run) => Some(run),
            _ => None,
        })
        .expect("glyphs");
    assert_eq!(run.size, 16.25);
    assert!(run.glyphs.len() >= 6);
    for glyph in run.glyphs.iter() {
        assert_eq!(glyph.y.fract(), 0.0, "baseline");
    }
}

#[test]
fn layers_appear_only_when_an_effect_needs_one() {
    let ui = scaled(
        |_| {
            column()
                .child(row().height(10.0).bg(RED).radius(4.0).shadow(Shadow::new(
                    0.0,
                    2.0,
                    4.0,
                    Color::BLACK,
                )))
                .child(row().height(10.0).bg(RED).translate(3.0, 0.0).rotate(5.0))
        },
        1.0,
    );
    assert!(layers(ui.ui.scene()).is_empty());

    let ui = scaled(
        |_| {
            column()
                .child(row().height(10.0).bg(RED).opacity(0.5))
                .child(row().height(10.0).bg(GREEN).blend(BlendMode::Multiply))
                .child(row().height(10.0).bg(BLUE).filter(Filter::Blur(2.0)))
                .child(row().height(10.0).backdrop_blur(8.0))
        },
        2.0,
    );
    let scene = ui.ui.scene();
    assert_eq!(scene.validate(), Ok(()));
    let all = layers(scene);
    assert_eq!(all.len(), 4);
    assert_eq!(all[0].opacity, 0.5);
    assert_eq!(all[0].bounds, Rect::new(0.0, 0.0, 400.0, 20.0));
    assert_eq!(all[1].blend, BlendMode::Multiply);
    assert_eq!(&all[2].filters[..], [Filter::Blur(4.0)]);
    // A blur spreads three sigma past the content on every side.
    assert_eq!(all[2].bounds, Rect::new(-12.0, 28.0, 424.0, 44.0));
    let backdrop = all[3].backdrop.as_ref().expect("backdrop");
    assert_eq!(&backdrop.filters[..], [Filter::Blur(16.0)]);
    assert_eq!(backdrop.shape.rect, Rect::new(0.0, 60.0, 400.0, 20.0));
}

#[test]
fn clips_follow_rounded_corners_and_rotation() {
    let child = || row().height(100.0).shrink(0.0).bg(RED);
    let ui = scaled(
        |_| {
            column()
                .align(Align::Start)
                .child(
                    column()
                        .size(40.0)
                        .radius(10.0)
                        .border(2.0, BLUE)
                        .overflow(Overflow::Hidden)
                        .child(child()),
                )
                .child(
                    column()
                        .size(40.0)
                        .rotate(45.0)
                        .overflow(Overflow::Hidden)
                        .child(child()),
                )
        },
        1.0,
    );
    let all = layers(ui.ui.scene());
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|l| !l.requires_offscreen()));
    match &all[0].clip {
        Some(Clip::Shape(shape)) => {
            // At the middle of the border, which is painted over it.
            assert_eq!(shape.rect, Rect::new(1.0, 1.0, 38.0, 38.0));
            assert_eq!(shape.radii.top_left, 9.0);
        }
        other => panic!("rounded clip expected, got {other:?}"),
    }
    let ops = ui.ui.scene().ops();
    let end = ops.iter().position(|op| matches!(op, Op::PopLayer));
    let border = ops.iter().position(|op| matches!(op, Op::Border(_)));
    assert!(end.is_some() && end < border);
    assert!(matches!(all[1].clip, Some(Clip::Path(..))));
}

#[test]
fn transforms_reach_every_op_and_compose() {
    let ui = scaled(
        |_| {
            column().align(Align::Start).child(
                row()
                    .size(20.0)
                    .translate(10.0, 0.0)
                    .child(row().size(10.0).scale(2.0).bg(RED)),
            )
        },
        2.0,
    );
    let transform = ui
        .ui
        .scene()
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Rect(rect) => Some(rect.transform),
            _ => None,
        })
        .expect("rect");
    // Scale 2 around the child's center (5, 5), then 10 logical px right,
    // in physical pixels.
    let expected = Affine::new(2.0, 0.0, 0.0, 2.0, 10.0, -10.0);
    for (a, b) in transform.0.iter().zip(expected.0) {
        assert!((a - b).abs() < 0.001, "{transform:?}");
    }
}

#[test]
fn perspective_becomes_a_projected_layer() {
    let ui = scaled(
        |_| {
            column().child(
                row()
                    .size(40.0)
                    .bg(RED)
                    .transform(Transform3d::new().perspective(300.0).rotate_x(0.5)),
            )
        },
        1.0,
    );
    let all = layers(ui.ui.scene());
    assert_eq!(all.len(), 1);
    let projection = all[0].projection.expect("projection");
    let mapped = projection
        .transform_point(Point::new(20.0, 20.0))
        .expect("visible");
    assert!((mapped.x - 20.0).abs() < 0.001 && (mapped.y - 20.0).abs() < 0.001);
    assert_eq!(all[0].bounds, Rect::new(0.0, 0.0, 40.0, 40.0));
}

#[test]
fn off_screen_nodes_are_culled() {
    let mut ui = scaled(
        |_| {
            column()
                .height(100.0)
                .overflow(Overflow::Scroll)
                .test_id("list")
                .children((0..1000).map(|_| row().height(20.0).shrink(0.0).bg(RED)))
        },
        1.0,
    );
    assert_eq!(rects(ui.ui.scene()).len(), 5);
    assert_eq!(ui.ui.stats().fragments_built, 5 + 2);
    let list = ui.ui.find("list").expect("list");
    ui.ui.set_scroll_offset(list, Point::new(0.0, 10_010.0));
    ui.frame();
    // Six rows are in view; the other rectangle is the scrollbar.
    let rows = rects(ui.ui.scene());
    assert_eq!(rows.iter().filter(|(_, c)| *c == RED).count(), 6);
    assert_eq!(rows.len(), 7);
}

#[test]
fn paint_order_follows_z_index() {
    let ui = scaled(
        |_| {
            stack()
                .child(row().bg(RED).z_index(1))
                .child(row().bg(GREEN))
                .child(row().bg(BLUE).z_index(-1))
        },
        1.0,
    );
    let order: Vec<Color> = rects(ui.ui.scene()).iter().map(|(_, c)| *c).collect();
    assert_eq!(order, [BLUE, GREEN, RED]);
}

#[test]
fn shadows_backgrounds_and_borders_stack_as_in_css() {
    let ui = scaled(
        |_| {
            column().child(
                row()
                    .size(20.0)
                    .bg(linear_gradient(90.0, [RED, BLUE]))
                    .border(1.0, GREEN)
                    .shadow([
                        Shadow::new(0.0, 1.0, 2.0, Color::BLACK),
                        Shadow::new(0.0, 2.0, 4.0, RED).inset(),
                        Shadow::new(0.0, 3.0, 6.0, BLUE),
                    ]),
            )
        },
        1.0,
    );
    let kinds: Vec<String> = ui
        .ui
        .scene()
        .ops()
        .iter()
        .map(|op| match op {
            Op::Shadow(s) => format!("shadow {} {}", s.blur, s.inset),
            Op::Rect(r) => match &r.brush {
                Brush::Linear(g) => format!("gradient {} {}", g.start.x, g.end.x),
                _ => "rect".to_string(),
            },
            Op::Border(_) => "border".to_string(),
            _ => "other".to_string(),
        })
        .collect();
    // The first listed shadow is on top, so it is drawn last of its kind.
    assert_eq!(
        kinds,
        [
            "shadow 6 false",
            "shadow 2 false",
            "gradient 0 20",
            "shadow 4 true",
            "border"
        ]
    );
}

#[test]
fn group_opacity_of_zero_draws_nothing_but_keeps_hits() {
    let mut ui = scaled(
        |_| {
            column().child(
                row()
                    .height(20.0)
                    .opacity(0.0)
                    .test_id("ghost")
                    .child(row().width(5.0).bg(RED)),
            )
        },
        1.0,
    );
    assert!(ui.ui.scene().ops().is_empty());
    ui.move_to(2.0, 2.0);
    assert!(ui.ui.is_hovered(ui.ui.find("ghost").expect("ghost")));
}

#[test]
fn icons_scale_into_their_box_with_the_text_color() {
    let ui = scaled(
        |_| {
            column().align(Align::Start).color(GREEN).child(
                svg_path("M0 0h24v24H0z")
                    .view_box(0.0, 0.0, 24.0, 24.0)
                    .size(48.0),
            )
        },
        1.0,
    );
    let path = ui
        .ui
        .scene()
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Path(path) => Some(path),
            _ => None,
        })
        .expect("path");
    assert_eq!(path.brush, Brush::Solid(GREEN));
    assert_eq!(path.transform, Affine::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0));
}

#[test]
fn bad_path_data_is_reported_not_drawn() {
    let ui = scaled(|_| column().child(svg_path("M 1 nonsense").size(10.0)), 1.0);
    assert!(ui.ui.scene().ops().is_empty());
    assert_eq!(ui.ui.diagnostics().len(), 1);
}

#[test]
fn the_frame_can_rasterize_its_glyphs() {
    let mut ui = scaled(|_| column().child("x"), 1.0);
    let frame = ui.ui.frame(std::time::Instant::now());
    let run = frame
        .scene
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Glyphs(run) => Some(run.clone()),
            _ => None,
        })
        .expect("glyphs");
    let key = run.glyph_key(
        run.glyphs[0].id,
        run.size.into(),
        0,
        mara_scene::GlyphMode::Gray,
    );
    let bitmap = frame.glyphs.rasterize(&key).expect("bitmap");
    assert!(bitmap.data.iter().any(|&coverage| coverage > 200));
}

#[test]
fn hidden_elements_do_not_blur_their_backdrop() {
    let ui = scaled(
        |_| column().child(row().height(20.0).backdrop_blur(8.0).visible(false)),
        1.0,
    );
    assert!(ui.ui.scene().ops().is_empty());
}

#[test]
fn a_canvas_without_area_keeps_no_old_drawing() {
    let width = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = width.clone();
    let mut ui = scaled(
        move |cx| {
            let w = cx.signal(50.0_f32);
            out.set(Some(w));
            column().align(Align::Start).child(
                canvas(|p, _| p.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), RED))
                    .height(10.0)
                    .width_rx(w),
            )
        },
        1.0,
    );
    assert!(rect_of(ui.ui.scene(), RED).is_some());
    width.get().expect("mounted").set(0.0);
    ui.frame();
    assert!(rect_of(ui.ui.scene(), RED).is_none());
}

#[test]
fn tasks_run_on_the_ui_thread() {
    let ui = scaled(
        |cx| {
            let status = cx.signal("loading");
            cx.spawn(async move {
                status.set("ready");
            });
            text_rx(status)
        },
        1.0,
    );
    assert!(ui.ui.find_text("ready").is_some());
}

#[test]
fn hairlines_are_equally_thick_wherever_they_land() {
    let ui = scaled(
        |_| {
            column()
                .gap(1.3)
                .children((0..6).map(|_| divider().bg(RED)))
        },
        1.25,
    );
    let heights: Vec<f32> = rects(ui.ui.scene()).iter().map(|(r, _)| r.height).collect();
    assert_eq!(heights, [1.0; 6]);
}

#[test]
fn skewed_clip_and_affine_focus_ring_follow_hit_geometry() {
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let clicked = count.clone();
    let mut ui = scaled(
        move |_| {
            stack().child(
                row()
                    .absolute()
                    .left(20.0)
                    .top(20.0)
                    .size(40.0)
                    .transform_origin(0.0, 0.0)
                    .skew(30.0, 0.0)
                    .overflow(Overflow::Hidden)
                    .child(
                        row()
                            .width(60.0)
                            .height(28.0)
                            .shrink(0.0)
                            .transform_origin(0.0, 0.0)
                            .affine(Affine::translate(8.0, 0.0))
                            .bg(RED)
                            .focus_visible(|s| s.border(2.0, BLUE))
                            .on_click(move || clicked.set(clicked.get() + 1)),
                    ),
            )
        },
        1.25,
    );
    ui.key(mara_types::Key::Tab, mara_types::Modifiers::NONE);
    let border = ui
        .ui
        .scene()
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Border(border) => Some(border.transform),
            _ => None,
        })
        .expect("keyboard focus ring");
    assert!((border.0[2] - 30_f32.to_radians().tan()).abs() < 0.001);
    let image = ui.render();
    assert_eq!(image.logical(62.0, 40.0, 1.25), [255, 0, 0]);
    assert_eq!(image.logical(74.0, 40.0, 1.25), [255, 255, 255]);
    ui.click_at(62.0, 40.0);
    ui.click_at(74.0, 40.0);
    assert_eq!(count.get(), 1);
}

#[test]
fn backface_is_removed_from_paint_and_pointer_targets() {
    use std::{cell::RefCell, rc::Rc};

    let state = Rc::new(RefCell::new(None));
    let out = state.clone();
    let mut ui = scaled(
        move |cx| {
            let turn = cx.signal(30.0);
            let clicks = cx.signal(0);
            *out.borrow_mut() = Some((turn, clicks));
            stack().child(
                row()
                    .size(80.0)
                    .rotate_y_rx(turn)
                    .perspective(200.0)
                    .perspective_origin(0.2, 0.3)
                    .backface_hidden(true)
                    .child(
                        row()
                            .size(80.0)
                            .bg(RED)
                            .on_click(move || clicks.update(|n| *n += 1)),
                    ),
            )
        },
        1.25,
    );
    let (turn, clicks) = state.borrow().expect("mounted");
    ui.click_at(40.0, 40.0);
    assert_eq!(clicks.get(), 1);
    assert_eq!(ui.render().logical(40.0, 40.0, 1.25), [255, 0, 0]);
    turn.set(150.0);
    ui.frame();
    ui.click_at(40.0, 40.0);
    assert_eq!(clicks.get(), 1);
    assert_eq!(ui.render().logical(40.0, 40.0, 1.25), [255, 255, 255]);
    turn.set(30.0);
    ui.frame();
    ui.click_at(40.0, 40.0);
    assert_eq!(clicks.get(), 2);
}
