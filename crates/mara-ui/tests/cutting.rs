//! Modes that go by coverage, on elements, in drawings and between backgrounds.

use mara_testing::TestApp;
use mara_ui::DrawGroup;
use mara_ui::prelude::*;

const WHITE: [u8; 3] = [255; 3];
const BLUE: [u8; 3] = [0, 0, 255];
const RED: [u8; 3] = [255, 0, 0];

fn app(scale: f32, view: impl FnOnce(Scope) -> Element + 'static) -> TestApp {
    TestApp::builder()
        .size(120.0, 80.0)
        .scale(scale)
        .verify_damage(true)
        .build(move |cx| stack().bg(Color::WHITE).child(view(cx)))
}

fn pixel(app: &mut TestApp, x: f32, y: f32) -> [u8; 3] {
    let image = app.render();
    let scale = image.width as f32 / 120.0;
    let at = |v: f32| (v * scale) as u32;
    image.rgb_at(at(x), at(y))
}

fn at(x: f32, y: f32, size: f32) -> Element {
    row().absolute().left(x).top(y).size(size)
}

fn blue() -> Color {
    Color::hex(0x0000ff)
}

fn red() -> Color {
    Color::hex(0xff0000)
}

/// A blue square with a red one on it, which `cut` changes, in a group of their own.
fn pair(cut: impl FnOnce(Element) -> Element) -> Element {
    at(0.0, 0.0, 80.0)
        .isolate(true)
        .child(at(0.0, 0.0, 40.0).bg(blue()))
        .child(cut(at(20.0, 20.0, 40.0).bg(red())))
}

#[test]
fn an_element_cuts_all_of_its_group_and_nothing_behind_it() {
    for scale in [1.0, 1.25] {
        for (mode, only_below, both, only_top) in [
            (BlendMode::In, WHITE, RED, WHITE),
            (BlendMode::Out, WHITE, WHITE, RED),
            (BlendMode::Atop, BLUE, RED, WHITE),
            (BlendMode::Xor, BLUE, WHITE, RED),
            (BlendMode::Erase, BLUE, WHITE, WHITE),
            (BlendMode::Keep, WHITE, BLUE, WHITE),
            (BlendMode::PlusLighter, BLUE, [255, 0, 255], RED),
        ] {
            let mut app = app(scale, move |_| pair(|top| top.blend(mode)));
            let found =
                [(8.0, 8.0), (30.0, 30.0), (50.0, 50.0)].map(|(x, y)| pixel(&mut app, x, y));
            assert_eq!(found, [only_below, both, only_top], "{mode:?} at {scale}");
            assert_eq!(pixel(&mut app, 100.0, 70.0), WHITE, "{mode:?}");
        }
    }
}

#[test]
fn an_element_that_draws_nothing_or_is_out_of_view_still_clears() {
    let gone: [fn(Element) -> Element; 5] = [
        |top| top.opacity(0.0),
        |top| top.bg(Color::TRANSPARENT),
        |top| top.left(300.0),
        |top| top.left(300.0).overflow(Overflow::Hidden),
        |top| top.clip(ClipShape::circle(0.0)),
    ];
    for (i, gone) in gone.into_iter().enumerate() {
        let mut app = app(1.0, move |_| pair(|top| gone(top).blend(BlendMode::In)));
        assert_eq!(pixel(&mut app, 8.0, 8.0), WHITE, "{i}");
    }
}

#[test]
fn a_moving_cut_leaves_no_traces_through_clips_scrolling_and_z_order() {
    for scale in [1.0, 1.25] {
        for mode in [
            BlendMode::In,
            BlendMode::Out,
            BlendMode::Keep,
            BlendMode::Xor,
        ] {
            for z in [None, Some(1), Some(-1)] {
                let step = std::rc::Rc::new(std::cell::Cell::new(None));
                let out = step.clone();
                let mut app = app(scale, move |cx| {
                    let x = cx.signal(0.0_f32);
                    out.set(Some(x));
                    pair(|top| {
                        let top = top.left_rx(move || x.get()).radius(7.0).blend(mode);
                        let top = match z {
                            Some(z) => top.z_index(z),
                            None => top,
                        };
                        at(0.0, 0.0, 70.0)
                            .overflow(Overflow::Hidden)
                            .radius(9.0)
                            .child(top)
                    })
                });
                let x = step.get().unwrap();
                // `verify_damage` compares every frame with a whole one.
                for left in [10.5, 33.0, 66.0, 200.0, 40.0, -50.0, 0.0] {
                    x.set(left);
                    app.render();
                }
            }
        }
    }
}

#[test]
fn a_drawing_cuts_itself_and_not_the_page() {
    for grouped in [false, true] {
        let mut app = app(1.0, move |_| {
            canvas(move |p, _| {
                let part = |p: &mut Painter| {
                    p.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), blue());
                    p.group(BlendMode::In, |p| {
                        p.fill_rect(Rect::new(20.0, 20.0, 40.0, 40.0), red());
                    });
                };
                p.fill_rect(Rect::new(60.0, 0.0, 20.0, 20.0), blue());
                if grouped {
                    p.group(DrawGroup::new(), part);
                } else {
                    part(p);
                }
            })
            .size(80.0)
            .bg(Color::hex(0x00ff00))
        });
        assert_eq!(pixel(&mut app, 8.0, 8.0), [0, 255, 0]);
        assert_eq!(pixel(&mut app, 30.0, 30.0), RED);
        let beside = if grouped { BLUE } else { [0, 255, 0] };
        assert_eq!(pixel(&mut app, 70.0, 10.0), beside, "outside the group");
    }
}

#[test]
fn an_empty_group_in_a_drawing_still_clears() {
    let mut app = app(1.0, |_| {
        canvas(|p, _| {
            p.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), blue());
            p.group(DrawGroup::new().blend(BlendMode::Keep).opacity(0.0), |p| {
                p.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), red());
            });
        })
        .size(80.0)
    });
    assert_eq!(pixel(&mut app, 8.0, 8.0), WHITE);
}

#[test]
fn backgrounds_mix_with_each_other_and_not_with_the_page() {
    let one = |mode| BgLayer::new(red()).blend(mode);
    let mut app = app(1.0, move |_| {
        row()
            .size(80.0)
            .bg(blue())
            .child(
                row()
                    .size(20.0)
                    .bg([one(BlendMode::Multiply), BgLayer::new(red())]),
            )
            .child(row().size(20.0).bg([
                one(BlendMode::PlusLighter),
                BgLayer::new(Color::hex(0x00ff00)),
            ]))
            // The last one has nothing below it.
            .child(row().size(20.0).bg([one(BlendMode::In)]))
    });
    assert_eq!(pixel(&mut app, 10.0, 10.0), RED);
    assert_eq!(pixel(&mut app, 30.0, 10.0), [255, 255, 0]);
    assert_eq!(pixel(&mut app, 50.0, 10.0), RED);
}
