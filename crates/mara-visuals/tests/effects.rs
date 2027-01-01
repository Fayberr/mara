//! What the effects of an app do besides their picture, which the cases compare.

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{Effect, Keyframes, Prop};
use mara_visuals::cases::effects::{invert, sweep, wave};

const RED: [u8; 4] = [255, 0, 0, 255];

fn flat(color: Color) -> Effect {
    Effect::new("fn paint(at: Place) -> vec4<f32> { return params.color; }")
        .param("color", color)
        .cpu(|at| at.color("color"))
}

fn app(view: impl FnOnce(Scope) -> Element) -> TestApp {
    TestApp::builder()
        .size(60.0, 60.0)
        .verify_damage(true)
        .build(view)
}

#[test]
fn only_what_an_effect_can_change_is_painted_again() {
    let mut app = app(|cx| {
        let strength = cx.signal(0.0);
        let wave = wave(0.0);
        stack().full().bg(Color::WHITE).child(
            row()
                .absolute()
                .left(20.0)
                .top(20.0)
                .size(20.0)
                .bg(Color::BLACK)
                .test_id("box")
                .effect_rx(move || wave.with("strength", strength.get()))
                .on_click(move || strength.set(4.0)),
        )
    });
    app.render();
    app.click(test_id("box"));
    let rects: Vec<_> = app.last_damage().rects((60, 60)).collect();
    assert_eq!(rects.len(), 1, "{rects:?}");
    // The box and its reach of 6.
    let r = rects[0];
    assert!(
        r.x >= 14 && r.y >= 14 && r.right() <= 46 && r.bottom() <= 46,
        "{r:?}"
    );
    app.assert_idle();
}

#[test]
fn transitions_and_scripts_move_parameters() {
    let mut app = app(|cx| {
        let on = cx.signal(false);
        let paint = flat(Color::BLACK);
        let script = flat(Color::BLACK);
        let playback = cx.playback();
        let light = Keyframes::new(ms(100), [(0.0, 0.0), (1.0, 1.0)])
            .ease(Ease::LINEAR)
            .play_on(playback);
        playback.pause();
        row()
            .child(
                row()
                    .size(20.0)
                    .test_id("box")
                    .transition(Transition::new([Prop::Effect], ms(100), Ease::LINEAR))
                    .bg_effect_rx(move || {
                        let color = if on.get() { Color::WHITE } else { Color::BLACK };
                        paint.with("color", color)
                    })
                    .on_click(move || {
                        on.set(true);
                        playback.resume();
                    }),
            )
            .child(row().size(20.0).bg_effect_rx(move || {
                let light = light.get();
                script.with("color", Color::new(light, light, light, 1.0))
            }))
    });
    app.render();
    app.click(test_id("box"));
    app.advance(48);
    let half = |x| app.pixels().rgba_at(x, 10)[0];
    assert!((90..=160).contains(&half(10)), "{}", half(10));
    assert!((90..=160).contains(&half(30)), "{}", half(30));
    app.settle();
    assert_eq!(app.pixels().rgba_at(10, 10), [255; 4]);
    app.assert_idle();
}

#[test]
fn a_wrong_parameter_changes_nothing() {
    let effect = flat(Color::WHITE);
    assert_eq!(effect.with("colour", Color::BLACK), effect);
    assert_eq!(effect.with("color", 1.0), effect);
    assert_ne!(effect.with("color", Color::BLACK), effect);
    assert_eq!(
        effect.with("color", Color::BLACK),
        effect.with("color", Color::BLACK)
    );
}

#[test]
fn without_a_function_the_element_stays_or_the_stand_in_shows() {
    const NOTHING: &str = "fn paint(at: Place) -> vec4<f32> { return vec4<f32>(0.0); }";
    let red = Color::new(1.0, 0.0, 0.0, 1.0);
    let mut app = app(move |_| {
        let bare = || Effect::new(NOTHING).reach(4.0);
        let tile = || row().size(20.0);
        column()
            .full()
            .bg(red)
            .child(
                row()
                    .child(tile().bg(Color::BLACK).effect(bare()))
                    .child(tile().backdrop_effect(bare()))
                    .child(tile().bg(Color::BLACK).bg_effect(bare())),
            )
            .child(
                row()
                    .child(tile().effect(bare().stand_in(Color::WHITE)))
                    .child(tile().backdrop_effect(bare().stand_in(Color::WHITE)))
                    .child(tile().bg_effect(
                        bare().stand_in(linear_gradient(90.0, [Color::WHITE, Color::WHITE])),
                    )),
            )
    });
    let pixels = app.render();
    assert_eq!(pixels.rgba_at(10, 10), [0, 0, 0, 255]);
    assert_eq!(pixels.rgba_at(30, 10), RED);
    assert_eq!(pixels.rgba_at(50, 10), [0, 0, 0, 255]);
    for x in [10, 30, 50] {
        assert_eq!(pixels.rgba_at(x, 30), [255; 4], "at {x}");
    }
}

#[test]
fn arrays_reach_the_function() {
    let bars = Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            return vec4<f32>(params.levels[i32(at.uv.x * 3.0)].x, params.at[1].y, 0.0, 1.0);
        }",
    )
    .param("levels", [0.0, 1.0, 0.0])
    .param("at", [Point::new(0.0, 0.0), Point::new(0.5, 1.0)])
    .cpu(|at| {
        let index = (at.uv.x * 3.0) as usize;
        Color::new(
            at.number_at("levels", index),
            at.point_at("at", 1).y,
            0.0,
            1.0,
        )
    });
    let mut app = app(|_| row().width(60.0).height(20.0).bg_effect(bars.clone()));
    let pixels = app.render();
    assert_eq!(pixels.rgba_at(10, 10), [0, 255, 0, 255]);
    assert_eq!(pixels.rgba_at(30, 10), [255, 255, 0, 255]);
}

#[test]
fn a_clicked_element_is_where_it_was_before_the_effect() {
    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = hits.clone();
    let mut app = app(move |_| {
        row()
            .size(20.0)
            .effect(wave(6.0))
            .bg_effect(sweep())
            .backdrop_effect(invert())
            .on_click(move || count.set(count.get() + 1))
    });
    app.render();
    app.click_at(19.0, 10.0);
    app.click_at(23.0, 10.0);
    assert_eq!(hits.get(), 1);
}

/// Lighter with every second, and with the pointer over it its place.
fn clock() -> Effect {
    Effect::new("fn paint(at: Place) -> vec4<f32> { return vec4<f32>(vec3<f32>(at.time), 1.0); }")
        .timed()
        .cpu(|at| Color::new(at.time, at.time, at.time, 1.0))
}

fn light(app: &TestApp, x: u32, y: u32) -> i32 {
    i32::from(app.pixels().rgba_at(x, y)[0])
}

#[test]
fn time_runs_only_while_somebody_sees_it() {
    use mara_scene::host::Wakeup;
    use mara_types::WindowEvent;

    let mut app = TestApp::builder()
        .size(60.0, 60.0)
        .verify_damage(true)
        .build(|cx| {
            let shown = cx.signal(true);
            stack()
                .full()
                .child(
                    column()
                        .absolute()
                        .size(40.0)
                        .overflow(Overflow::Scroll)
                        .scrollbar(false)
                        .test_id("list")
                        .child(
                            row()
                                .size(20.0)
                                .shrink(0.0)
                                .opacity_rx(move || if shown.get() { 1.0 } else { 0.0 })
                                .child(row().full().bg_effect(clock())),
                        )
                        .child(row().width(20.0).height(200.0).shrink(0.0)),
                )
                .child(
                    row()
                        .absolute()
                        .left(40.0)
                        .top(40.0)
                        .size(20.0)
                        .test_id("switch")
                        .on_click(move || shown.update(|on| *on = !*on)),
                )
        });
    app.render();
    assert_eq!(app.wakeup(), Wakeup::NextFrame);
    let start = light(&app, 10, 10);
    app.advance(200);
    let after = light(&app, 10, 10);
    assert!((after - start - 51).abs() <= 6, "{start} to {after}");

    // Hidden in each of these ways it asks for nothing, and it goes on where it stopped.
    type Step = fn(&mut TestApp);
    let ways: [(&str, Step, Step); 4] = [
        (
            "covered window",
            |app| app.window_event(WindowEvent::Occluded(true)),
            |app| app.window_event(WindowEvent::Occluded(false)),
        ),
        (
            "reduced motion",
            |app| app.window_event(WindowEvent::ReducedMotionChanged(true)),
            |app| app.window_event(WindowEvent::ReducedMotionChanged(false)),
        ),
        (
            "scrolled away",
            |app| app.scroll(test_id("list"), -100.0),
            |app| app.scroll(test_id("list"), 100.0),
        ),
        (
            "transparent",
            |app| app.click(test_id("switch")),
            |app| app.click(test_id("switch")),
        ),
    ];
    for (name, hide, show) in ways {
        let before = light(&app, 10, 10);
        hide(&mut app);
        app.render();
        app.advance(16);
        app.settle();
        assert_eq!(app.wakeup(), Wakeup::Idle, "{name}");
        app.advance(300);
        show(&mut app);
        app.render();
        let back = light(&app, 10, 10);
        assert!(
            (0..=30).contains(&(back - before)),
            "{name}: {before} to {back}"
        );
        assert_eq!(app.wakeup(), Wakeup::NextFrame, "{name}");
    }
}

#[test]
fn the_pointer_is_measured_in_the_turned_box_and_wakes_only_over_it() {
    let spot = Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            return vec4<f32>(at.pointer / 40.0, at.hover, 1.0);
        }",
    )
    .follows_pointer()
    .cpu(|at| Color::new(at.pointer.x / 40.0, at.pointer.y / 40.0, at.hover, 1.0));
    let mut app = app(move |_| {
        stack().full().child(
            row()
                .absolute()
                .left(10.0)
                .top(10.0)
                .size(40.0)
                .rotate(90.0)
                .bg_effect(spot),
        )
    });
    app.render();
    let seen = |app: &TestApp| app.pixels().rgba_at(30, 30);
    assert_eq!(seen(&app), [0, 0, 0, 255]);
    app.move_to(2.0, 2.0);
    assert_eq!(seen(&app), [0, 0, 0, 255]);
    // A quarter turn puts the corner at the upper right, and x runs down.
    app.move_to(40.0, 26.0);
    assert_eq!(seen(&app), [102, 64, 255, 255]);
    app.assert_idle();
    app.move_to(2.0, 2.0);
    assert_eq!(seen(&app), [102, 64, 0, 255]);
    app.assert_idle();
}

#[test]
fn a_swapped_picture_shows_at_once() {
    let plain = |pixel: u32| {
        mara_ui::Image::from_premul_bgra8(1, 1, vec![pixel].into()).expect("one pixel")
    };
    let (red, blue) = (plain(0xffff_0000), plain(0xff00_00ff));
    let mut app = app(move |cx| {
        let swapped = cx.signal(false);
        let effect = Effect::new("fn paint(at: Place) -> vec4<f32> { return image(0, at.uv); }")
            .image(red)
            .cpu(|at| at.image(0, at.uv));
        row()
            .size(20.0)
            .test_id("box")
            .bg_effect_rx(move || match swapped.get() {
                true => effect.with_image(0, blue.clone()),
                false => effect.clone(),
            })
            .on_click(move || swapped.set(true))
    });
    assert_eq!(app.render().rgba_at(10, 10), RED);
    app.click(test_id("box"));
    assert_eq!(app.pixels().rgba_at(10, 10), [0, 0, 255, 255]);
}

#[test]
fn a_dissolving_element_is_whole_at_first_and_gone_at_the_end() {
    use mara_ui::effects;

    for (amount, drawn) in [(0.0, 400), (0.5, 0), (1.0, 0)] {
        let mut app = app(move |_| {
            row()
                .size(20.0)
                .bg(Color::BLACK)
                .effect(effects::dissolve().with("amount", amount))
        });
        let black = |p: &&u32| **p == 0xff00_0000;
        let pixels = app.render().raw().to_vec();
        let whole = pixels.iter().filter(black).count();
        let white = pixels.iter().filter(|p| **p == u32::MAX).count();
        if amount == 0.5 {
            assert!((40..360).contains(&whole), "{whole}");
        } else {
            assert_eq!((whole, white), (drawn, 3600 - drawn), "at {amount}");
        }
    }
}

#[test]
fn a_border_and_odd_corners_do_not_move_the_place_in_the_box() {
    // The color tells the place: red across, green down.
    let place = || {
        Effect::new("fn paint(at: Place) -> vec4<f32> { return vec4<f32>(at.uv, 0.0, 1.0); }")
            .cpu(|at| Color::new(at.uv.x, at.uv.y, 0.0, 1.0))
    };
    let tile = move || row().size(40.0).radius(12.0).bg_effect(place());
    let at = |element: Element, x: u32, y: u32| {
        let mut app = app(move |_| element);
        app.render().rgba_at(x, y)
    };
    let expected = at(tile(), 20, 14);
    assert_eq!(expected, [131, 92, 0, 255]);
    let bordered = tile().border(4.0, Color::BLACK);
    assert_eq!(at(bordered, 20, 14), expected);
    let cut = || tile().corner_shape(CornerShape::Cut);
    assert_eq!(at(cut(), 20, 14), expected);
    assert_eq!(at(cut(), 3, 3), [255; 4], "the corner is cut off");
    assert_eq!(at(tile().ellipse(), 20, 14), expected);
}

#[test]
fn a_picture_exported_larger_shows_the_effect_as_a_larger_window_does() {
    use mara_ui::{UiConfig, export::Options};

    let view = |_: Scope| {
        let box_ = || row().absolute().size(30.0);
        stack()
            .full()
            .bg(linear_gradient(
                90.0,
                [Color::hex(0xb74546), Color::hex(0xedf0e9)],
            ))
            .child(
                box_()
                    .left(10.0)
                    .top(10.0)
                    .bg(Color::hex(0x2f6091))
                    .effect(wave(6.0)),
            )
            .child(box_().left(50.0).top(10.0).backdrop_effect(wave(6.0)))
            .child(
                box_()
                    .left(50.0)
                    .top(50.0)
                    .rotate(20.0)
                    .backdrop_effect(invert()),
            )
            .child(box_().left(10.0).top(50.0).bg_effect(sweep()))
    };
    let config = |scale| UiConfig {
        size: mara_types::Size::new(90.0, 90.0),
        scale,
        system_fonts: false,
        ..UiConfig::default()
    };
    let direct = mara_ui::export::element(view, config(2.0)).expect("drawn at 2");
    let mut ui = mara_ui::Ui::new(view, config(1.0));
    mara_scene::host::WindowContent::frame(&mut ui, std::time::Instant::now());
    let enlarged = ui
        .export_picture(Options {
            scale: 2.0,
            clear: None,
        })
        .expect("drawn at 1 and enlarged");
    assert_eq!(enlarged.size, direct.size);
    let far = enlarged
        .pixels
        .iter()
        .zip(direct.pixels.iter())
        .filter(|(a, b)| {
            let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
            a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 2)
        })
        .count();
    assert_eq!(far, 0);
}

/// How many pixels of a row have more than half of a color that is not the ground.
fn wide(app: &TestApp, y: u32, channel: usize) -> usize {
    (0..60)
        .filter(|&x| app.pixels().rgba_at(x, y)[channel] < 128)
        .count()
}

#[test]
fn a_silhouette_grows_and_shrinks_by_what_it_is_told() {
    use mara_ui::effects;

    let mut app = app(|cx| {
        let by = cx.signal(0.0);
        let grow = effects::grow(6.0, Color::BLACK);
        stack().full().bg(Color::WHITE).child(
            row()
                .absolute()
                .left(20.0)
                .top(20.0)
                .size(20.0)
                .bg(Color::hex(0xff0000))
                .test_id("box")
                .effect_rx(move || grow.with("by", by.get()))
                .transition(Transition::new([Prop::Effect], ms(100), Ease::LINEAR))
                .on_click(move || by.update(|by| *by = if *by > 0.0 { -6.0 } else { 6.0 })),
        )
    });
    app.render();
    // Nothing of it shows at 0, and red has no green.
    assert_eq!((wide(&app, 30, 0), wide(&app, 30, 1)), (0, 20));
    app.click(test_id("box"));
    app.advance(50);
    let middle = wide(&app, 30, 1);
    assert!((24..=28).contains(&middle), "{middle}");
    app.settle();
    assert_eq!((wide(&app, 30, 0), wide(&app, 30, 1)), (12, 32));
    // Six above, and the corner is round.
    assert_eq!(app.pixels().rgba_at(30, 14), [0, 0, 0, 255]);
    assert_eq!(app.pixels().rgba_at(30, 13), [255; 4]);
    assert_eq!(app.pixels().rgba_at(14, 14), [255; 4]);
    // Shrunk, the outline is within the box.
    app.click(test_id("box"));
    app.settle();
    assert_eq!((wide(&app, 30, 0), wide(&app, 30, 1)), (12, 20));
    app.assert_idle();
}

#[test]
fn a_translucent_element_stays_as_translucent_when_it_shrinks() {
    use mara_ui::effects;

    let mut app = app(|_| {
        stack().full().bg(Color::WHITE).child(
            row()
                .absolute()
                .left(20.0)
                .top(20.0)
                .size(20.0)
                .bg(Color::new(0.0, 0.0, 0.0, 0.5))
                .effect(effects::grow(-4.0, Color::TRANSPARENT)),
        )
    });
    let pixels = app.render();
    assert!((126..=129).contains(&pixels.rgba_at(30, 30)[0]));
    assert!((126..=129).contains(&pixels.rgba_at(25, 30)[0]));
    assert_eq!(pixels.rgba_at(22, 30), [255; 4]);
}

#[test]
fn light_falls_on_the_edges_that_face_it_and_moves_with_a_signal() {
    use mara_ui::effects;

    let mut app = app(|cx| {
        let angle = cx.signal(180.0);
        let relief = effects::relief(4.0, 1.0).with("shine", 0.0);
        stack().full().bg(Color::WHITE).child(
            row()
                .absolute()
                .left(10.0)
                .top(10.0)
                .size(40.0)
                .bg(Color::new(0.4, 0.4, 0.4, 1.0))
                .test_id("plate")
                .effect_rx(move || relief.with("angle", angle.get()))
                .transition(Transition::new([Prop::Effect], ms(100), Ease::LINEAR))
                .on_click(move || angle.set(360.0)),
        )
    });
    app.render();
    let red = |app: &TestApp, x, y| app.pixels().rgba_at(x, y)[0];
    // Flat parts keep their color, the left edge is lit and the right one in the shade.
    assert_eq!(red(&app, 30, 30), 102);
    assert!(red(&app, 10, 30) > 130, "{}", red(&app, 10, 30));
    assert!(red(&app, 49, 30) < 30, "{}", red(&app, 49, 30));
    app.click(test_id("plate"));
    app.advance(50);
    // Halfway around the light comes from above.
    assert!(red(&app, 30, 10) > 130 && red(&app, 30, 49) < 30);
    app.settle();
    assert!(red(&app, 49, 30) > 130 && red(&app, 10, 30) < 30);
    assert_eq!(red(&app, 30, 30), 102);
    // Nothing is painted beside it.
    assert_eq!(app.pixels().rgba_at(8, 30), [255; 4]);
    app.assert_idle();
}

#[test]
fn a_lamp_is_brightest_under_it_and_follows_a_signal() {
    use mara_ui::effects;

    let mut app = app(|cx| {
        let light = cx.signal(Point::new(10.0, 20.0));
        let lamp = effects::lamp(2.0, 0.0, 12.0);
        stack().full().bg(Color::WHITE).child(
            row()
                .absolute()
                .left(10.0)
                .top(10.0)
                .size(40.0)
                .bg(Color::new(0.4, 0.4, 0.4, 0.5))
                .test_id("plate")
                .effect_rx(move || lamp.with("light", light.get()))
                .on_click(move || light.set(Point::new(30.0, 20.0))),
        )
    });
    app.render();
    let red = |app: &TestApp, x| app.pixels().rgba_at(x, 30)[0];
    let (near, far) = (red(&app, 20), red(&app, 40));
    assert!(near > far + 30, "{near} {far}");
    // It stays half transparent: black and white on white are 127 and 255.
    assert!(far >= 127);
    app.click(test_id("plate"));
    app.settle();
    assert!(red(&app, 20).abs_diff(far) <= 2 && red(&app, 40).abs_diff(near) <= 2);
    app.assert_idle();
}
