use super::*;
use crate::{
    Backdrop, BorderOp, Brush, Filter, FontId, Glass, Glyph, GlyphRun, Image, ImageId, ImageOp,
    Layer, LineCap, LinearGradient, Mask, MaskMode, Path, PathOp, PathPaint, RectOp, ShaderEffect,
    ShaderOp, ShadowOp, Stroke,
};
use mara_types::{Affine, Homography, IntRect, Point, Rect};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

const SIZE: (u32, u32) = (200, 150);

fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}

fn rect(x: f32, y: f32, color: Color) -> Op {
    Op::Rect(RectOp::new(box_at(x, y, 4.0, 4.0), color))
}

fn scene(ops: impl IntoIterator<Item = Op>) -> Scene {
    let mut scene = Scene::new(SIZE, Color::TRANSPARENT);
    for op in ops {
        scene.push(op);
    }
    scene
}

fn diff(before: &Scene, after: &Scene) -> Damage {
    let mut tracker = DamageTracker::new();
    assert_eq!(tracker.update(before), Damage::Full);
    tracker.update(after)
}

fn covered(damage: Damage, (x, y): (i32, i32), size: (u32, u32)) -> bool {
    damage
        .rects(size)
        .any(|r| r.x <= x && x < r.right() && r.y <= y && y < r.bottom())
}

#[test]
fn first_size_clear_and_invalid_layer_structure_return_full() {
    let mut tracker = DamageTracker::new();
    let mut frame = scene([]);
    assert_eq!(tracker.update(&frame), Damage::Full);
    assert!(tracker.update(&frame).is_none());
    frame.size.0 += 1;
    assert_eq!(tracker.update(&frame), Damage::Full);
    frame.clear = Color::WHITE;
    assert_eq!(tracker.update(&frame), Damage::Full);
    frame.pop_layer();
    assert_eq!(tracker.update(&frame), Damage::Full);
    assert_eq!(tracker.update(&scene([])), Damage::Full);
}

#[test]
fn insertion_and_removal_in_the_middle_preserve_both_anchors() {
    let a = rect(2.0, 2.0, Color::BLACK);
    let b = rect(78.0, 24.0, Color::BLACK);
    let c = rect(170.0, 30.0, Color::BLACK);
    let before = scene([a.clone(), c.clone()]);
    let after = scene([a, b, c]);
    for damage in [diff(&before, &after), diff(&after, &before)] {
        assert_eq!(
            damage.rects(SIZE).collect::<Vec<_>>(),
            [IntRect::new(77, 23, 6, 6)]
        );
    }
}

#[test]
fn bounded_matching_recovers_unchanged_siblings_between_multiple_edits() {
    let a = rect(6.0, 6.0, Color::BLACK);
    let anchor = rect(160.0, 110.0, Color::BLACK);
    let before = scene([
        a.clone(),
        rect(23.0, 7.0, Color::BLACK),
        anchor.clone(),
        rect(80.0, 12.0, Color::BLACK),
    ]);
    let after = scene([
        a,
        rect(30.0, 7.0, Color::WHITE),
        rect(42.0, 8.0, Color::WHITE),
        anchor,
        rect(80.0, 12.0, Color::WHITE),
    ]);
    let damage = diff(&before, &after);
    for point in [(23, 7), (31, 8), (43, 9), (81, 13)] {
        assert!(covered(damage, point, SIZE));
    }
    assert!(!covered(damage, (161, 111), SIZE));
}

#[test]
fn reordering_overlapping_ops_and_reparenting_damage_the_affected_pixels() {
    let a = rect(20.0, 20.0, Color::BLACK);
    let b = rect(22.0, 22.0, Color::WHITE);
    let before = scene([a.clone(), b.clone()]);
    let after = scene([b, a.clone()]);
    assert!(covered(diff(&before, &after), (22, 22), SIZE));

    let mut layer = Layer::new(box_at(10.0, 10.0, 30.0, 30.0));
    layer.opacity = 0.5;
    let before = scene([Op::PushLayer(layer.clone()), a.clone(), Op::PopLayer]);
    let after = scene([Op::PushLayer(layer), Op::PopLayer, a]);
    assert!(covered(diff(&before, &after), (21, 21), SIZE));
}

#[test]
fn changed_flags_do_not_leak_into_future_frames() {
    let mut tracker = DamageTracker::new();
    let remote = rect(160.0, 110.0, Color::WHITE);
    let first = scene([rect(4.0, 4.0, Color::WHITE), remote.clone()]);
    let second = scene([rect(4.0, 4.0, Color::BLACK), remote]);
    let third = scene([
        rect(4.0, 4.0, Color::BLACK),
        rect(160.0, 110.0, Color::BLACK),
    ]);
    tracker.update(&first);
    assert!(covered(tracker.update(&second), (5, 5), SIZE));
    assert!(tracker.update(&second).is_none());
    let damage = tracker.update(&third);
    assert!(covered(damage, (161, 111), SIZE));
    assert!(!covered(damage, (5, 5), SIZE));
}

#[test]
fn arc_content_compares_by_value_and_images_compare_by_revision() {
    fn gradient(color: Color) -> Op {
        Op::Rect(RectOp::new(
            box_at(8.0, 8.0, 12.0, 12.0),
            Brush::Linear(Arc::new(LinearGradient::new(
                Point::ZERO,
                Point::new(12.0, 0.0),
                [
                    crate::GradientStop::new(0.0, Color::BLACK),
                    crate::GradientStop::new(1.0, color),
                ],
            ))),
        ))
    }
    fn image(revision: u64) -> Op {
        Op::Image(ImageOp::new(
            Image::new(ImageId(4), (1, 1), revision, [0xffffffff]),
            box_at(40.0, 25.0, 10.0, 10.0),
        ))
    }
    let before = scene([gradient(Color::WHITE), image(1)]);
    assert!(diff(&before, &scene([gradient(Color::WHITE), image(1)])).is_none());
    let damage = diff(&before, &scene([gradient(Color::BLACK), image(2)]));
    assert!(covered(damage, (10, 10), SIZE));
    assert!(covered(damage, (45, 28), SIZE));

    let opaque_img = Op::Image(ImageOp::new(
        Image::new(ImageId(4), (1, 1), 1, [0xffffffff]).with_opaque(true),
        box_at(40.0, 25.0, 10.0, 10.0),
    ));
    let opaque_damage = diff(&before, &scene([gradient(Color::WHITE), opaque_img]));
    assert!(covered(opaque_damage, (45, 28), SIZE));
}

#[test]
fn visual_inputs_in_shader_uniforms_and_glyph_variations_invalidate() {
    let shader = |uniform| {
        Op::Shader(ShaderOp::new(
            box_at(10.0, 10.0, 5.0, 5.0),
            ShaderEffect::new("source", [uniform]),
        ))
    };
    let glyph = |coord| {
        let mut run = GlyphRun::new(FontId(1), 8.0, Color::BLACK, [Glyph::new(1, 100.0, 90.0)]);
        run.coords = Arc::from([coord]);
        Op::Glyphs(run)
    };
    let before = scene([shader(1), glyph(0)]);
    let after = scene([shader(2), glyph(1)]);
    let damage = diff(&before, &after);
    assert!(covered(damage, (12, 12), SIZE));
    assert!(covered(damage, (100, 90), SIZE));
}

#[test]
fn bounds_include_transforms_miters_shadows_and_glyph_overhang() {
    let mut path = Path::new();
    path.move_to(Point::new(0.0, 0.0))
        .line_to(Point::new(15.0, 0.0))
        .line_to(Point::new(0.0, 4.0));
    let mut stroke = Stroke::new(4.0);
    stroke.cap = LineCap::Square;
    stroke.miter_limit = 5.0;
    let mut stroke = PathOp::new(path, PathPaint::Stroke(stroke), Color::WHITE);
    stroke.transform = Affine::new(0.0, 2.0, -1.0, 0.0, 40.0, 40.0);

    let mut shadow = ShadowOp::new(
        box_at(30.0, 30.0, 8.0, 8.0),
        Color::BLACK,
        Point::new(5.0, -5.0),
        3.0,
    );
    shadow.spread = 4.0;
    shadow.transform = Affine::translate(70.0, 0.0);
    let mut glyphs = GlyphRun::new(FontId(2), 8.0, Color::WHITE, [Glyph::new(1, 35.0, 35.0)]);
    glyphs.skew = 0.5;
    glyphs.transform = Affine::translate(80.0, 70.0);

    let mut border = BorderOp::new(box_at(12.0, 95.0, 6.0, 8.0), 3.0, Color::WHITE);
    border.transform = Affine::scale(2.0, 1.0);
    let damage = diff(
        &scene([]),
        &scene([
            Op::Path(stroke),
            Op::Shadow(shadow),
            Op::Glyphs(glyphs),
            Op::Border(border),
        ]),
    );
    for pixel in [(28, 89), (96, 14), (150, 128), (19, 96)] {
        assert!(covered(damage, pixel, SIZE), "{pixel:?}");
    }
}

#[test]
fn changing_layer_properties_damages_the_layer_bounds() {
    let old = Layer::new(box_at(40.0, 45.0, 20.0, 20.0));
    let mut new = old.clone();
    new.opacity = 0.75;
    let child = rect(46.0, 46.0, Color::WHITE);
    let frame = |layer| scene([Op::PushLayer(layer), child.clone(), Op::PopLayer]);
    let damage = diff(&frame(old), &frame(new));
    assert!(covered(damage, (59, 64), SIZE));
    assert!(!covered(damage, (70, 64), SIZE));
}

#[test]
fn nested_filters_propagate_in_paint_order_and_do_not_reblur_their_output() {
    let mut outer = Layer::new(box_at(10.0, 10.0, 160.0, 100.0));
    outer.filters = Arc::from([Filter::DropShadow {
        offset: Point::new(18.0, 0.0),
        blur: 1.0,
        color: Color::BLACK,
    }]);
    let mut inner = Layer::new(box_at(15.0, 15.0, 100.0, 90.0));
    inner.filters = Arc::from([Filter::Blur(2.0), Filter::Blur(1.0)]);
    let frame = |color| {
        scene([
            Op::PushLayer(outer.clone()),
            Op::PushLayer(inner.clone()),
            rect(30.0, 30.0, color),
            Op::PopLayer,
            Op::PopLayer,
        ])
    };
    let damage = diff(&frame(Color::WHITE), &frame(Color::BLACK));
    assert!(covered(damage, (64, 30), SIZE));
    assert!(!covered(damage, (70, 30), SIZE));
}

#[test]
fn later_spatial_filters_can_read_damage_from_outside_their_bounds() {
    let mut layer = Layer::new(box_at(15.0, 20.0, 30.0, 80.0));
    layer.filters = Arc::from([Filter::Blur(2.0)]);
    let frame = |color| {
        scene([
            rect(8.0, 30.0, color),
            Op::PushLayer(layer.clone()),
            Op::PopLayer,
        ])
    };
    let damage = diff(&frame(Color::WHITE), &frame(Color::BLACK));
    assert!(covered(damage, (17, 30), SIZE));
    assert!(!covered(damage, (25, 30), SIZE));
}

#[test]
fn refraction_outside_a_backdrop_and_its_output_feed_later_backdrops() {
    let mut first = Layer::new(box_at(30.0, 10.0, 45.0, 40.0));
    let mut backdrop = Backdrop::new(box_at(43.0, 20.0, 16.0, 16.0));
    backdrop.filters = Arc::from([Filter::Blur(1.0)]);
    backdrop.glass = Some(Glass {
        refraction: 8.0,
        ..Glass::default()
    });
    first.backdrop = Some(Arc::new(backdrop));

    let mut second = Layer::new(box_at(62.0, 10.0, 50.0, 60.0));
    let mut backdrop = Backdrop::new(box_at(70.0, 21.0, 24.0, 16.0));
    backdrop.filters = Arc::from([Filter::Blur(2.0)]);
    second.backdrop = Some(Arc::new(backdrop));

    let frame = |color| {
        scene([
            rect(28.0, 23.0, color),
            Op::PushLayer(first.clone()),
            Op::PopLayer,
            Op::PushLayer(second.clone()),
            Op::PopLayer,
        ])
    };
    let damage = diff(&frame(Color::WHITE), &frame(Color::BLACK));
    assert!(covered(damage, (57, 34), SIZE));
    assert!(covered(damage, (92, 33), SIZE));
    assert!(!covered(damage, (100, 80), SIZE));
}

#[test]
fn an_unbounded_backdrop_sampler_is_invalidated_by_remote_changes() {
    let area = box_at(120.0, 40.0, 20.0, 20.0);
    let mut layer = Layer::new(area);
    let mut backdrop = Backdrop::new(area);
    backdrop.shader = Some(ShaderEffect::new("remote sampling", []));
    layer.backdrop = Some(Arc::new(backdrop));
    let frame = |color| {
        scene([
            rect(4.0, 4.0, color),
            Op::PushLayer(layer.clone()),
            Op::PopLayer,
        ])
    };
    let damage = diff(&frame(Color::WHITE), &frame(Color::BLACK));
    assert!(covered(damage, (138, 58), SIZE));
}

#[test]
fn projection_and_mask_invalidate_group_output_and_horizon_is_safe() {
    let mut layer = Layer::new(box_at(10.0, 10.0, 20.0, 20.0));
    layer.mask = Some(Mask::new(Color::WHITE, MaskMode::Alpha));
    let frame = |layer, color| scene([Op::PushLayer(layer), rect(14.0, 14.0, color), Op::PopLayer]);
    assert!(covered(
        diff(
            &frame(layer.clone(), Color::BLACK),
            &frame(layer.clone(), Color::WHITE)
        ),
        (28, 28),
        SIZE
    ));
    layer.projection = Some(Affine::translate(60.0, 30.0).into());
    let damage = diff(
        &frame(layer.clone(), Color::BLACK),
        &frame(layer.clone(), Color::WHITE),
    );
    assert!(covered(damage, (89, 59), SIZE));

    layer.projection = Some(Homography::new([
        1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, -20.0,
    ]));
    assert_eq!(
        diff(
            &frame(layer.clone(), Color::BLACK),
            &frame(layer, Color::WHITE)
        ),
        Damage::Full
    );
}

#[test]
fn damage_clips_caps_merges_and_counts_actual_covered_area() {
    let mut region = Region::default();
    for x in [0, 3, 30, 60, 90, 120, 150, 180, 195] {
        region.add(Bounds::from_pixels(IntRect::new(x, 4, 2, 2)));
    }
    let damage = region.finish(Bounds::window(SIZE));
    assert_eq!(damage.rects(SIZE).count(), 8);
    assert!(damage.rects(SIZE).any(|r| r == IntRect::new(0, 4, 5, 2)));
    for x in [0, 3, 30, 60, 90, 120, 150, 180, 195] {
        assert!(covered(damage, (x, 4), SIZE));
    }

    let a = Damage::from_rects([IntRect::new(-8, -8, 15, 15)]);
    let b = Damage::from_rects([IntRect::new(195, 146, 10, 10)]);
    assert_eq!(
        a.union(&b).rects(SIZE).collect::<Vec<_>>(),
        [IntRect::new(0, 0, 7, 7), IntRect::new(195, 146, 5, 4),]
    );
    assert_eq!(a.union(&Damage::Full), Damage::Full);
    assert_eq!(a.union(&Damage::None), a);
    assert_eq!(Damage::Full.rects((0, 150)).count(), 0);

    let mut overlap = Region::default();
    overlap.add(Bounds::from_pixels(IntRect::new(0, 0, 100, 150)));
    overlap.add(Bounds::from_pixels(IntRect::new(20, 0, 100, 150)));
    assert!(matches!(
        overlap.finish(Bounds::window(SIZE)),
        Damage::Rects(_)
    ));
    overlap.add(Bounds::from_pixels(IntRect::new(105, 0, 50, 150)));
    assert_eq!(overlap.finish(Bounds::window(SIZE)), Damage::Full);
}

#[test]
fn unchanged_nested_frame_reuses_scratch_storage() {
    let mut frame = scene([]);
    for index in 0..30 {
        frame.push_layer(Layer::new(box_at(0.0, 0.0, 100.0, 100.0)));
        frame.push(rect(index as f32, 0.0, Color::WHITE));
        frame.pop_layer();
    }
    let mut tracker = DamageTracker::new();
    tracker.update(&frame);
    let pointers = |frame: &Frame| {
        (
            frame.ops.as_ptr(),
            frame.content.as_ptr(),
            frame.layers.as_ptr(),
        )
    };
    let last = pointers(&tracker.previous);
    let scratch = pointers(&tracker.current);
    let compare = tracker.compare.as_ptr();
    for _ in 0..3 {
        assert!(tracker.update(&frame).is_none());
        assert_eq!(pointers(&tracker.previous), scratch);
        assert_eq!(pointers(&tracker.current), last);
        assert_eq!(tracker.compare.as_ptr(), compare);
        assert!(tracker.update(&frame).is_none());
    }
}

#[test]
#[ignore = "run explicitly in release mode to time updates"]
fn benchmark_3000_ops() {
    fn grid(change: bool) -> Scene {
        scene((0..3000).map(|i| {
            rect(
                (i % 60) as f32 * 3.0,
                (i / 60) as f32 * 2.0,
                if change && i == 1500 {
                    Color::WHITE
                } else {
                    Color::BLACK
                },
            )
        }))
    }

    const ITERATIONS: u32 = 2000;
    let baseline = grid(false);
    let edited = grid(true);
    for change in [false, true] {
        let mut tracker = DamageTracker::new();
        tracker.update(&baseline);
        tracker.update(&edited);
        tracker.update(&baseline);
        let start = Instant::now();
        for i in 0..ITERATIONS {
            let frame = if change && i % 2 == 0 {
                &edited
            } else {
                &baseline
            };
            black_box(tracker.update(black_box(frame)));
        }
        let elapsed = start.elapsed() / ITERATIONS;
        eprintln!(
            "3000 rect ops, {} change(s): {elapsed:?} mean ({ITERATIONS} iterations)",
            u8::from(change)
        );
    }
}

mod oracle;

#[test]
fn a_new_video_picture_damages_only_its_own_box() {
    let video = |revision, x: f32| {
        let data = crate::VideoPlane::new(vec![0; 16], 8);
        let frame = Arc::new(crate::VideoFrame::bgra(2, 2, data).unwrap());
        let dest = box_at(x, 20.0, 40.0, 30.0);
        Op::Video(crate::VideoOp::new(
            crate::VideoId(1),
            revision,
            frame,
            dest,
        ))
    };
    let neighbour = rect(150.0, 100.0, Color::BLACK);
    let before = scene([video(1, 10.0), neighbour.clone()]);
    // The same picture again, even from another allocation, is no damage.
    assert!(diff(&before, &scene([video(1, 10.0), neighbour.clone()])).is_none());
    let after = scene([video(2, 10.0), neighbour.clone()]);
    assert_eq!(
        diff(&before, &after).rects(SIZE).collect::<Vec<_>>(),
        [IntRect::new(9, 19, 42, 32)]
    );
    // Moving it damages both places.
    let moved = scene([video(1, 60.0), neighbour]);
    let damage = diff(&before, &moved);
    assert!(covered(damage, (10, 20), SIZE));
    assert!(covered(damage, (99, 49), SIZE));
    assert!(!covered(damage, (150, 100), SIZE));
}

#[test]
fn a_scrolled_cropped_picture_is_copied_with_its_list() {
    let frame = |scroll: f32| {
        let area = box_at(0.0, 0.0, 200.0, 150.0);
        let picture = ImageOp::new(
            Image::new(ImageId(4), (8, 8), 1, [0xffffffff; 64]),
            box_at(20.0, 40.0 - scroll, 120.0, 40.0),
        );
        let mut picture = picture;
        // A cover crop: in the picture's pixels, not on screen.
        picture.src = Some(box_at(0.0, 2.0, 8.0, 4.0));
        scene([
            Op::PushLayer(Layer::new(area)),
            Op::Rect(RectOp::new(area, Color::WHITE)),
            Op::Image(picture),
            Op::Rect(RectOp::new(
                box_at(20.0, 90.0 - scroll, 120.0, 10.0),
                Color::BLACK,
            )),
            Op::PopLayer,
        ])
    };
    let mut tracker = DamageTracker::new();
    tracker.update_scrolling(&frame(0.0));
    let update = tracker.update_scrolling(&frame(10.0));
    assert_eq!(update.moved.map(|m| m.dy), Some(-10));
    // Only the strip that came into view, not the picture.
    assert!(!covered(update.damage, (60, 50), SIZE), "{update:?}");
}

fn repeated_feed(scroll: i32, revision: u64) -> Scene {
    let area = box_at(0.0, 0.0, 200.0, 150.0);
    let mut scene = scene([
        Op::PushLayer(Layer::new(area)),
        Op::Rect(RectOp::new(area, Color::WHITE)),
    ]);
    for row in 0..13 {
        let y = (row * 12 - scroll) as f32;
        scene.push(Op::Rect(RectOp::new(
            box_at(20.0, y + 3.0, 142.0, 5.0),
            Color::BLACK,
        )));
        scene.push(Op::Rect(RectOp::new(
            box_at(30.0, y + 9.0, 102.0, 2.0),
            Color::BLACK,
        )));
    }
    for (id, y) in [(1, 38), (2, 94)] {
        scene.push(Op::Image(ImageOp::new(
            Image::new(
                ImageId(id),
                (1, 1),
                revision,
                [0xff00_0000 | revision as u32],
            ),
            box_at(170.0, (y - scroll) as f32, 12.0, 7.0),
        )));
    }
    scene.push(Op::Rect(RectOp::new(
        box_at(0.0, 0.0, 200.0, 16.0),
        Color::rgb8(35, 40, 45),
    )));
    scene.pop_layer();
    scene
}

#[test]
fn animated_images_in_a_stationary_repeated_feed_only_damage_the_images() {
    let mut tracker = DamageTracker::new();
    tracker.update_scrolling(&repeated_feed(0, 1));
    let update = tracker.update_scrolling(&repeated_feed(0, 2));
    assert_eq!(
        update,
        Update::repaint(Damage::from_rects([
            IntRect::new(169, 37, 14, 9),
            IntRect::new(169, 93, 14, 9),
        ]))
    );
}

#[test]
fn repeated_feed_still_copies_when_scrolling_with_a_sticky_header_and_animating_images() {
    let mut tracker = DamageTracker::new();
    tracker.update_scrolling(&repeated_feed(0, 1));
    let update = tracker.update_scrolling(&repeated_feed(5, 2));
    assert_eq!(update.moved.map(|m| m.dy), Some(-5), "{update:?}");
    let area: i32 = update.damage.rects(SIZE).map(|r| r.width * r.height).sum();
    // The sticky header, exposed strip and changed images need repainting.
    assert!(area <= 4_852, "painted {area} pixels: {update:?}");
}

#[test]
fn small_moving_items_do_not_justify_copying_a_whole_layer() {
    let frame = |by: f32| {
        let area = box_at(0.0, 0.0, 200.0, 150.0);
        scene([
            Op::PushLayer(Layer::new(area)),
            Op::Rect(RectOp::new(area, Color::WHITE)),
            rect(20.0, 40.0 - by, Color::BLACK),
            rect(30.0, 60.0 - by, Color::BLACK),
            Op::PopLayer,
        ])
    };
    let before = frame(0.0);
    let after = frame(4.0);
    let mut tracker = DamageTracker::new();
    tracker.update_scrolling(&before);
    assert_eq!(
        tracker.update_scrolling(&after),
        Update::repaint(diff(&before, &after))
    );
}

#[test]
fn damage_that_overlaps_is_joined_so_no_pixel_is_painted_twice_for_nothing() {
    // A box and the place it moved to, mostly on top of each other.
    let joined = diff(
        &scene([Op::Rect(RectOp::new(
            box_at(20.0, 20.0, 60.0, 60.0),
            Color::BLACK,
        ))]),
        &scene([Op::Rect(RectOp::new(
            box_at(20.0, 30.0, 60.0, 60.0),
            Color::BLACK,
        ))]),
    );
    assert_eq!(joined.rects(SIZE).count(), 1);
    // Far apart, one rectangle around both would cost more than two.
    let apart = diff(
        &scene([rect(10.0, 10.0, Color::BLACK)]),
        &scene([rect(150.0, 100.0, Color::BLACK)]),
    );
    assert_eq!(apart.rects(SIZE).count(), 2);
}
