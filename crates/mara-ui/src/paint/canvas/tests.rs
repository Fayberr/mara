use super::*;
use crate::style::{linear_gradient, radial_gradient};
use mara_scene::{BlendMode, Brush, Filter, ImageId, Sampling, Scene};
use mara_types::Color;

fn drawn(draw: impl FnOnce(&mut Painter)) -> Drawing {
    let mut painter = Painter::default();
    draw(&mut painter);
    painter.finish()
}

fn assert_balanced(drawing: &Drawing) {
    let scene = Scene::from_ops((1, 1), Color::WHITE, drawing.ops.clone());
    assert_eq!(scene.validate(), Ok(()));
}

fn near(a: Rect, b: Rect) -> bool {
    [a.x - b.x, a.y - b.y, a.width - b.width, a.height - b.height]
        .iter()
        .all(|d| d.abs() < 1e-3)
}

const BOX: Rect = Rect::new(10.0, 20.0, 30.0, 40.0);

#[test]
fn a_plain_drawing_has_no_layers_and_no_transforms() {
    let drawing = drawn(|p| {
        p.fill_rect(BOX, Color::BLACK);
        p.group(DrawGroup::new(), |p| p.fill_rect(BOX, Color::BLACK));
        p.transform(Affine::IDENTITY, |p| p.fill_rect(BOX, Color::BLACK));
    });
    assert_eq!(drawing.ops.len(), 3);
    for op in &drawing.ops {
        assert!(matches!(op, Op::Rect(r) if r.transform == Affine::IDENTITY));
    }
    assert_eq!(drawing.area, BOX);
    assert!(!drawing.text);
}

#[test]
fn transforms_nest_and_end_with_their_closure() {
    let drawing = drawn(|p| {
        let inner = p.translate(Point::new(100.0, 0.0), |p| {
            p.scale(2.0, |p| p.fill_rect(BOX, Color::BLACK));
            7
        });
        assert_eq!(inner, 7);
        p.fill_rect(BOX, Color::BLACK);
    });
    let transforms: Vec<_> = drawing
        .ops
        .iter()
        .map(|op| match op {
            Op::Rect(r) => r.transform,
            other => panic!("{other:?}"),
        })
        .collect();
    let outer = Affine::translate(100.0, 0.0) * Affine::scale(2.0, 2.0);
    assert_eq!(transforms, [outer, Affine::IDENTITY]);
    assert_eq!(drawing.area, BOX.union(Rect::new(120.0, 40.0, 60.0, 80.0)));
}

#[test]
fn a_clip_stays_a_shape_until_it_is_turned() {
    let clip_of = |transform| {
        let drawing = drawn(|p| {
            p.transform(transform, |p| {
                p.clip_rounded(BOX, 5.0, |p| {
                    p.fill_rect(Rect::new(0.0, 0.0, 500.0, 500.0), Color::BLACK);
                });
            });
        });
        assert_balanced(&drawing);
        let Op::PushLayer(layer) = &drawing.ops[0] else {
            panic!("a layer");
        };
        assert_eq!(layer.bounds, drawing.area);
        layer.clone()
    };
    let scaled = clip_of(Affine::scale(2.0, 2.0));
    let Some(Clip::Shape(shape)) = scaled.clip else {
        panic!("a shape");
    };
    assert_eq!(shape.rect, Rect::new(20.0, 40.0, 60.0, 80.0));
    assert_eq!(shape.radii, Corners::from(10.0));
    let turned = clip_of(Affine::rotate(std::f32::consts::FRAC_PI_2));
    assert!(matches!(
        turned.clip,
        Some(Clip::Path(_, FillRule::NonZero))
    ));
    assert!(near(turned.bounds, Rect::new(-60.0, 10.0, 40.0, 30.0)));
    // Stretched, round corners become ovals, which only a path can be.
    let stretched = clip_of(Affine::scale(2.0, 1.0));
    assert!(matches!(stretched.clip, Some(Clip::Path(..))));
}

#[test]
fn what_shows_nothing_leaves_nothing() {
    let far = Rect::new(1000.0, 0.0, 10.0, 10.0);
    let drawing = drawn(|p| {
        p.clip_rect(BOX, |p| p.fill_rect(far, Color::BLACK));
        p.clip_rect(Rect::ZERO, |p| p.fill_rect(BOX, Color::BLACK));
        p.clip_path(Path::new(), FillRule::EvenOdd, |p| {
            p.fill_rect(BOX, Color::BLACK);
        });
        p.clip_rect(BOX, |_| {});
        p.group(0.0, |p| p.fill_rect(BOX, Color::BLACK));
        p.group(f32::NAN, |p| p.fill_rect(BOX, Color::BLACK));
        p.group(BlendMode::Multiply, |p| p.group(0.5, |_| {}));
    });
    assert!(drawing.ops.is_empty());
    assert!(drawing.area.is_empty());
}

#[test]
fn a_group_scales_its_filters_and_reaches_as_far_as_they_do() {
    let drawing = drawn(|p| {
        p.scale(2.0, |p| {
            let shadow = Filter::DropShadow {
                offset: Point::new(10.0, 0.0),
                blur: 1.0,
                color: Color::BLACK,
            };
            let group = DrawGroup::new()
                .filter([Filter::Blur(3.0), shadow])
                .opacity(0.5);
            p.group(group, |p| p.fill_rect(BOX, Color::BLACK));
        });
    });
    assert_balanced(&drawing);
    let Op::PushLayer(layer) = &drawing.ops[0] else {
        panic!("a layer");
    };
    assert_eq!(layer.opacity, 0.5);
    assert_eq!(layer.filters[0], Filter::Blur(6.0));
    assert!(
        matches!(layer.filters[1], Filter::DropShadow { offset, blur, .. }
        if offset == Point::new(20.0, 0.0) && blur == 2.0)
    );
    // Three sigma of the blur, and the offset with three sigma of the shadow.
    let reached = Rect::new(20.0, 40.0, 60.0, 80.0).outset(18.0 + 26.0);
    assert_eq!(drawing.area.union(reached), drawing.area);
    // A quarter turn takes the offset along.
    let turned = drawn(|p| {
        p.rotate(90.0, Point::ZERO, |p| {
            let shadow = Filter::DropShadow {
                offset: Point::new(10.0, 0.0),
                blur: 0.0,
                color: Color::BLACK,
            };
            p.group(shadow, |p| p.fill_rect(BOX, Color::BLACK));
        });
    });
    assert!(matches!(&turned.ops[0], Op::PushLayer(layer)
        if matches!(layer.filters[0], Filter::DropShadow { offset, .. }
            if offset.x.abs() < 1e-4 && (offset.y - 10.0).abs() < 1e-4)));
}

#[test]
fn a_clip_cuts_the_area_of_a_blur() {
    let drawing = drawn(|p| {
        p.clip_rect(BOX, |p| {
            p.group(Filter::Blur(10.0), |p| p.fill_rect(BOX, Color::BLACK));
        });
    });
    assert_eq!(drawing.area, BOX);
}

#[test]
fn a_fixed_line_undoes_the_scale_but_not_the_shape() {
    let line = |transform| {
        let drawing = drawn(|p| {
            p.transform(transform, |p| {
                let mut stroke = Stroke::new(3.0);
                stroke.dashes = [6.0, 3.0].into();
                stroke.dash_offset = 1.5;
                let path = Path::rect(BOX);
                p.stroke_fixed(
                    path,
                    stroke,
                    linear_gradient(90.0, [Color::BLACK, Color::WHITE]),
                );
            });
        });
        let Some(Op::Path(op)) = drawing.ops.into_iter().next() else {
            panic!("a path");
        };
        let PathPaint::Stroke(stroke) = op.paint.clone() else {
            panic!("a stroke");
        };
        (op, stroke, drawing.area)
    };
    let (op, stroke, area) = line(Affine::rotate(0.3) * Affine::scale(4.0, 4.0));
    assert!((stroke.width - 0.75).abs() < 1e-5);
    assert!((stroke.dashes[0] - 1.5).abs() < 1e-5 && (stroke.dash_offset - 0.375).abs() < 1e-5);
    assert_ne!(op.transform, Affine::IDENTITY);
    assert!(area.width > 120.0);
    let (op, stroke, area) = line(Affine::scale(4.0, 1.0));
    assert_eq!((stroke.width, &stroke.dashes[..]), (3.0, &[6.0, 3.0][..]));
    assert_eq!(op.transform, Affine::IDENTITY);
    assert_eq!(op.path.bounds(), Some(Rect::new(40.0, 20.0, 120.0, 40.0)));
    assert!(area.x <= 38.5 && area.right() >= 161.5);
}

#[test]
fn fills_fit_their_shape_and_patterns_the_drawing() {
    let image = Image::new(ImageId(1), (4, 4), 0, vec![0xff00_0000; 16]);
    let pattern = Pattern::new(image.clone())
        .transform(Affine::scale(2.0, 2.0))
        .sharp();
    let drawing = drawn(|p| {
        p.fill_rect(BOX, pattern.clone());
        p.fill_rounded(BOX.translate(Point::new(3.0, 0.0)), 4.0, pattern.clone());
        p.line(BOX.origin(), Point::new(40.0, 20.0), 4.0, image.clone());
        p.stroke_rect(BOX, 0.0, 2.0, radial_gradient([Color::BLACK, Color::WHITE]));
    });
    for op in &drawing.ops[..2] {
        let Op::Rect(rect) = op else {
            panic!("a box");
        };
        let Brush::Image(brush) = &rect.brush else {
            panic!("a pattern");
        };
        assert_eq!(brush.transform, Affine::scale(2.0, 2.0));
        assert_eq!(brush.quality, Sampling::Nearest);
    }
    // Covering the line with its width, not only its path.
    assert!(matches!(&drawing.ops[2], Op::Path(op)
        if matches!(&op.brush, Brush::Image(b) if b.transform.0[0] == 34.0 / 4.0)));
    assert!(matches!(&drawing.ops[3], Op::Border(op)
        if matches!(op.brushes[0], Brush::Radial(_))));
}

#[test]
fn a_part_of_a_picture_is_kept_to_the_picture() {
    let image = Image::new(ImageId(1), (10, 10), 0, vec![0xff00_0000; 100]);
    let drawing = drawn(|p| {
        let dest = Rect::new(0.0, 0.0, 100.0, 100.0);
        let part = |x| DrawImage::new().part(Rect::new(x, 0.0, 4.0, 4.0));
        p.image_with(
            image.clone(),
            dest,
            part(2.0).sharp().opacity(0.5).radius(3.0),
        );
        p.image_with(image.clone(), dest, part(8.0));
        p.image_with(image.clone(), dest, part(20.0));
    });
    let [Op::Image(whole), Op::Image(half)] = &drawing.ops[..] else {
        panic!("two pictures");
    };
    assert_eq!(whole.src, Some(Rect::new(2.0, 0.0, 4.0, 4.0)));
    assert_eq!((whole.quality, whole.opacity), (Sampling::Nearest, 0.5));
    assert_eq!(whole.dest.radii, Corners::from(3.0));
    assert_eq!(half.src, Some(Rect::new(8.0, 0.0, 2.0, 4.0)));
    assert_eq!(half.dest.rect, Rect::new(0.0, 0.0, 50.0, 100.0));
}

#[test]
fn a_painter_put_in_place_of_another_leaves_no_layer_open() {
    let mut outer = Painter::default();
    let mut kept = Painter::default();
    outer.fill_rect(BOX, Color::BLACK);
    outer.group(0.5, |p| {
        p.fill_rect(BOX, Color::BLACK);
        std::mem::swap(p, &mut kept);
        p.fill_rect(BOX, Color::BLACK);
    });
    assert_balanced(&outer.finish());
    assert_balanced(&kept.finish());
}

#[test]
fn a_canvas_is_no_larger_in_the_tree_than_a_text() {
    use crate::tree::NodeKind;
    // Every node pays for the largest kind.
    let canvas = size_of::<(Signal<CanvasBox>, Arc<[Op]>, Rect, bool)>();
    assert!(canvas <= size_of::<crate::text::TextNode>());
    assert!(size_of::<NodeKind>() <= size_of::<crate::text::TextNode>() + 8);
}
