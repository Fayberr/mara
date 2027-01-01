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
