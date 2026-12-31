//! Transitions, springs, enter and exit, gliding lists, animated values and
//! keyframes, driven by a fake clock.

mod common;

use common::{Harness, rect_of, rects};
use mara_reactive::Runtime;
use mara_scene::host::{Wakeup, WindowContent};
use mara_scene::{Brush, Op};
use mara_ui::prelude::*;
use mara_ui::{Rect, UiConfig};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const BLACK: Color = Color::BLACK;
const WHITE: Color = Color::WHITE;
const RED: Color = Color::hex(0xff0000);

fn linear(props: impl IntoIterator<Item = Prop>) -> Transition {
    Transition::new(props, ms(100), Ease::LINEAR)
}

/// Sets up a view around one signal and hands the signal back.
fn with_signal<T: Clone + PartialEq + 'static>(
    initial: T,
    view: impl FnOnce(Scope, Signal<T>) -> Element,
) -> (Harness, Signal<T>) {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let ui = Harness::new(move |cx| {
        let signal = cx.signal(initial);
        handle.set(Some(signal));
        view(cx, signal)
    });
    (ui, out.get().expect("mounted"))
}

/// Draws a frame `millis` later.
fn step(ui: &mut Harness, millis: u64) {
    ui.advance(millis);
    ui.frame();
}

/// The first solid rectangle of the scene.
fn first_rect(ui: &Harness) -> (Rect, Color) {
    rects(ui.ui.scene())[0]
}

fn red_of(ui: &Harness) -> f32 {
    first_rect(ui).1.r
}

fn moved_x(ui: &Harness) -> f32 {
    ui.ui
        .scene()
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Rect(rect) => Some(rect.transform.0[4]),
            _ => None,
        })
        .expect("a rectangle")
}

#[test]
fn a_paint_transition_runs_without_layout_and_ends_on_target() {
    let (mut ui, on) = with_signal(false, |_, on| {
        column().child(
            row()
                .size(20.0)
                .transition(linear([Prop::Bg]))
                .bg_rx(move || if on.get() { WHITE } else { BLACK }),
        )
    });
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    let layouts = ui.ui.stats().layout_passes;
    on.set(true);
    ui.frame();
    assert_eq!(red_of(&ui), 0.0, "starts where it was");
    assert_eq!(ui.ui.next_wakeup(), Wakeup::NextFrame);
    step(&mut ui, 25);
    assert!((red_of(&ui) - 0.25).abs() < 0.01, "{}", red_of(&ui));
    step(&mut ui, 50);
    assert!((red_of(&ui) - 0.75).abs() < 0.01, "{}", red_of(&ui));
    step(&mut ui, 25);
    assert_eq!(first_rect(&ui).1, WHITE, "exactly the target");
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    assert_eq!(ui.ui.stats().layout_passes, layouts);
    let before = ui.ui.stats();
    step(&mut ui, 100);
    assert_eq!(before, ui.ui.stats(), "nothing left to do");
}

#[test]
fn lengths_animate_through_layout() {
    let (mut ui, wide) = with_signal(false, |_, wide| {
        column().align(Align::Start).child(
            row()
                .height(10.0)
                .width_rx(move || if wide.get() { 200.0 } else { 100.0 })
                .transition(linear([Prop::Width]))
                .test_id("bar"),
        )
    });
    wide.set(true);
    ui.frame();
    step(&mut ui, 50);
    assert_eq!(ui.bounds("bar").width, 150.0);
    step(&mut ui, 60);
    assert_eq!(ui.bounds("bar").width, 200.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn what_cannot_be_blended_snaps() {
    let (mut ui, on) = with_signal(false, |_, on| {
        column()
            .align(Align::Start)
            .child(
                row()
                    .height(10.0)
                    .width_rx(move || {
                        if on.get() {
                            Length::from(50.0)
                        } else {
                            pct(100.0)
                        }
                    })
                    .transition(linear([Prop::All]))
                    .test_id("bar"),
            )
            .child(
                row()
                    .size(10.0)
                    .transition(linear([Prop::Bg]))
                    .bg_rx(move || {
                        if on.get() {
                            linear_gradient(90.0, [RED, BLACK, WHITE])
                        } else {
                            linear_gradient(90.0, [WHITE, BLACK])
                        }
                    }),
            )
    });
    on.set(true);
    ui.frame();
    assert_eq!(ui.bounds("bar").width, 50.0, "percent to pixels");
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle, "stop counts differ");
}

#[test]
fn gradients_shadows_radius_and_opacity_blend_by_component() {
    let (mut ui, on) = with_signal(false, |_, on| {
        column().align(Align::Start).child(
            row()
                .size(40.0)
                .transition(linear([
                    Prop::Bg,
                    Prop::Shadow,
                    Prop::Radius,
                    Prop::Opacity,
                ]))
                .bg_rx(move || linear_gradient(if on.get() { 180.0 } else { 90.0 }, [BLACK, WHITE]))
                .shadow_rx(move || {
                    let list: Vec<Shadow> = on
                        .get()
                        .then(|| Shadow::new(0.0, 10.0, 20.0, BLACK))
                        .into_iter()
                        .collect();
                    list
                })
                .radius_rx(move || if on.get() { 20.0 } else { 0.0 })
                .opacity_rx(move || if on.get() { 0.5 } else { 1.0 }),
        )
    });
    on.set(true);
    ui.frame();
    step(&mut ui, 50);
    let ops = ui.ui.scene().ops();
    let shadow = ops
        .iter()
        .find_map(|op| match op {
            Op::Shadow(s) => Some(*s),
            _ => None,
        })
        .expect("shadow fading in");
    assert_eq!((shadow.offset.y, shadow.blur), (5.0, 10.0));
    assert!((shadow.color.a - 0.5).abs() < 0.01);
    assert_eq!(shadow.shape.radii.top_left, 10.0);
    let gradient = ops
        .iter()
        .find_map(|op| match op {
            Op::Rect(r) => match &r.brush {
                Brush::Linear(g) => Some(g.clone()),
                _ => None,
            },
            _ => None,
        })
        .expect("gradient");
    // 135 degrees runs from the top left to the bottom right.
    assert!(
        gradient.start.x < 1.0 && gradient.start.y < 1.0,
        "{gradient:?}"
    );
    let opacity = ops.iter().find_map(|op| match op {
        Op::PushLayer(layer) => Some(layer.opacity),
        _ => None,
    });
    assert!((opacity.expect("layer") - 0.75).abs() < 0.01);
}

#[test]
fn hover_transitions_turn_around_without_a_jump() {
    let mut ui = Harness::new(|_| {
        column().align(Align::Start).child(
            row()
                .size(40.0)
                .bg(BLACK)
                .transition(linear([Prop::Bg]))
                .hover(|s| s.bg(WHITE)),
        )
    });
    ui.move_to(10.0, 10.0);
    step(&mut ui, 60);
    let middle = red_of(&ui);
    assert!((middle - 0.6).abs() < 0.02, "{middle}");
    // The pointer leaves: the color goes on a little, then returns.
    ui.move_to(500.0, 500.0);
    assert!((red_of(&ui) - middle).abs() < 0.001, "no jump");
    step(&mut ui, 5);
    assert!(red_of(&ui) > middle, "keeps its speed: {}", red_of(&ui));
    step(&mut ui, 45);
    assert!(red_of(&ui) < middle);
    step(&mut ui, 60);
    assert_eq!(first_rect(&ui).1, BLACK);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn springs_overshoot_keep_speed_and_settle_exactly() {
    let (mut ui, x) = with_signal(0.0_f32, |_, x| {
        column().child(
            row()
                .size(10.0)
                .bg(BLACK)
                .translate_rx(move || (x.get(), 0.0))
                .transition(Transition::spring(
                    [Prop::Transform],
                    Spring::new(400.0, 15.0),
                )),
        )
    });
    x.set(100.0);
    ui.frame();
    let mut positions = vec![0.0];
    for _ in 0..6 {
        step(&mut ui, 16);
        positions.push(moved_x(&ui));
    }
    let speed = positions[6] - positions[5];
    assert!(speed > 0.0);
    // Sent back while moving: it keeps going for a moment.
    x.set(0.0);
    ui.frame();
    assert!((moved_x(&ui) - positions[6]).abs() < 0.001, "no jump");
    step(&mut ui, 1);
    let carried = moved_x(&ui) - positions[6];
    assert!(
        carried > 0.0 && (carried * 16.0 - speed).abs() < speed * 0.6,
        "{carried} {speed}"
    );

    x.set(100.0);
    ui.frame();
    let mut highest: f32 = 0.0;
    let mut frames = 0;
    while ui.ui.next_wakeup() == Wakeup::NextFrame {
        step(&mut ui, 16);
        highest = highest.max(moved_x(&ui));
        frames += 1;
        assert!(frames < 200, "never settles");
    }
    assert!(highest > 101.0, "underdamped: {highest}");
    assert_eq!(moved_x(&ui), 100.0);
}

#[test]
fn delays_sleep_until_they_end() {
    let (mut ui, on) = with_signal(false, |_, on| {
        column().child(
            row()
                .size(20.0)
                .transition(linear([Prop::Bg]).delay(ms(500)))
                .bg_rx(move || if on.get() { WHITE } else { BLACK }),
        )
    });
    on.set(true);
    ui.frame();
    let due = ui.now() + Duration::from_millis(500);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::At(due));
    step(&mut ui, 500);
    assert_eq!(red_of(&ui), 0.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::NextFrame);
    step(&mut ui, 100);
    assert_eq!(red_of(&ui), 1.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn text_color_transitions_reach_the_children_without_layout() {
    let (mut ui, on) = with_signal(false, |_, on| {
        column()
            .color_rx(move || if on.get() { WHITE } else { BLACK })
            .transition(linear([Prop::Color]))
            .child("label")
    });
    let layouts = ui.ui.stats().layout_passes;
    let ink = |ui: &Harness| {
        ui.ui
            .scene()
            .ops()
            .iter()
            .find_map(|op| match op {
                Op::Glyphs(run) => match run.brush {
                    Brush::Solid(c) => Some(c.r),
                    _ => None,
                },
                _ => None,
            })
            .expect("text")
    };
    on.set(true);
    ui.frame();
    step(&mut ui, 50);
    assert!((ink(&ui) - 0.5).abs() < 0.01);
    step(&mut ui, 50);
    assert_eq!(ink(&ui), 1.0);
    assert_eq!(ui.ui.stats().layout_passes, layouts);
}

#[test]
fn elements_enter_from_their_enter_style() {
    let (mut ui, open) = with_signal(false, |_, open| {
        column().child(show(open, |_| {
            row()
                .size(20.0)
                .bg(RED)
                .enter(|s| s.translate(40.0, 0.0).bg(BLACK))
        }))
    });
    open.set(true);
    ui.frame();
    assert_eq!((moved_x(&ui), red_of(&ui)), (40.0, 0.0));
    step(&mut ui, 75);
    assert!(moved_x(&ui) > 0.0 && moved_x(&ui) < 40.0);
    step(&mut ui, 80);
    assert_eq!((moved_x(&ui), red_of(&ui)), (0.0, 1.0));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

fn fading(open: Signal<bool>) -> Element {
    column()
        .child(show(open, move |cx| {
            let clicks = cx.signal(0);
            row()
                .size(20.0)
                .bg(RED)
                .test_id("panel")
                .transition(linear([Prop::Opacity]))
                .exit(|s| s.opacity(0.0))
                .on_click(move || clicks.update(|n| *n += 1))
        }))
        .child(row().height(10.0).test_id("below"))
}

fn opacity(ui: &Harness) -> Option<f32> {
    ui.ui.scene().ops().iter().find_map(|op| match op {
        Op::PushLayer(layer) => Some(layer.opacity),
        _ => None,
    })
}

#[test]
fn exit_styles_delay_removal() {
    let (mut ui, open) = with_signal(true, |_, open| fading(open));
    let nodes = ui.ui.stats().nodes;
    let runtime = Runtime::stats();
    ui.click("panel");
    assert!(ui.ui.focused().is_some());

    open.set(false);
    ui.frame();
    assert!(ui.ui.find("panel").is_some(), "still there");
    assert_eq!(ui.ui.focused(), None, "but it cannot be used");
    assert_eq!(ui.bounds("below").y, 20.0, "and it keeps its place");
    step(&mut ui, 50);
    assert!((opacity(&ui).expect("fading") - 0.5).abs() < 0.01);
    ui.move_to(5.0, 5.0);
    let panel = ui.ui.find("panel").expect("panel");
    assert!(!ui.ui.is_hovered(panel), "input passes it by");
    // Its bindings and signals are already gone.
    assert!(Runtime::stats().nodes < runtime.nodes);

    step(&mut ui, 60);
    assert_eq!(ui.ui.find("panel"), None);
    assert_eq!(ui.bounds("below").y, 0.0);
    assert!(rect_of(ui.ui.scene(), RED).is_none());
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    assert_eq!(ui.ui.stats().nodes, nodes - 1);

    // Nothing piles up over several rounds.
    for _ in 0..3 {
        open.set(true);
        ui.frame();
        step(&mut ui, 200);
        open.set(false);
        ui.frame();
        step(&mut ui, 200);
    }
    assert_eq!(ui.ui.stats().nodes, nodes - 1);
}

#[test]
fn coming_back_turns_the_exit_around() {
    let (mut ui, open) = with_signal(true, |_, open| fading(open));
    let nodes = ui.ui.stats().nodes;
    open.set(false);
    ui.frame();
    step(&mut ui, 60);
    let there = opacity(&ui).expect("fading");
    open.set(true);
    ui.frame();
    assert_eq!(
        ui.ui.find_all("panel").count(),
        1,
        "the old one is replaced"
    );
    assert!(
        (opacity(&ui).expect("layer") - there).abs() < 0.001,
        "no jump"
    );
    step(&mut ui, 50);
    assert!(opacity(&ui).expect("layer") > there);
    step(&mut ui, 80);
    assert_eq!(opacity(&ui), None, "fully opaque needs no layer");
    assert_eq!(ui.ui.stats().nodes, nodes);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn different_row_keys_with_the_same_hash_do_not_share_exit_motion() {
    #[derive(PartialEq, Eq)]
    struct Key(u32);

    impl std::hash::Hash for Key {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            state.write_u8(0);
        }
    }

    let (mut ui, items) = with_signal(vec![1_u32], |_, items| {
        column().child(each(
            items,
            |&item| Key(item),
            |_, item| {
                row()
                    .height(20.0)
                    .bg(RED)
                    .test_id(format!("row-{}", item.get()))
                    .transition(linear([Prop::Opacity]))
                    .exit(|s| s.opacity(0.0))
            },
        ))
    });

    items.set(vec![2]);
    ui.frame();
    assert!(ui.ui.find("row-2").is_some());
    assert!(
        ui.ui.find("row-1").is_some(),
        "the old row must finish its exit"
    );

    step(&mut ui, 110);
    assert!(ui.ui.find("row-1").is_none());
}

fn list(items: Signal<Vec<u32>>) -> Element {
    column().child(each(
        items,
        |i| *i,
        |_, i| {
            let id = i.get();
            row()
                .height(20.0)
                .bg(RED)
                .test_id(format!("row-{id}"))
                .transition(linear([Prop::Position, Prop::Opacity]))
                .exit(|s| s.opacity(0.0))
        },
    ))
}

#[test]
fn moved_rows_glide_from_where_they_were() {
    let (mut ui, items) = with_signal(vec![1, 2, 3], |_, items| list(items));
    let y = |ui: &Harness, id: u32| ui.bounds(&format!("row-{id}")).y;
    items.set(vec![3, 1, 2]);
    ui.frame();
    assert_eq!((y(&ui, 1), y(&ui, 2), y(&ui, 3)), (0.0, 20.0, 40.0));
    let layouts = ui.ui.stats().layout_passes;
    step(&mut ui, 50);
    assert_eq!((y(&ui, 1), y(&ui, 3)), (10.0, 20.0));
    step(&mut ui, 60);
    assert_eq!((y(&ui, 1), y(&ui, 2), y(&ui, 3)), (20.0, 40.0, 0.0));
    assert_eq!(ui.ui.stats().layout_passes, layouts, "transform only");
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn removed_rows_leave_and_the_rest_close_the_gap() {
    let (mut ui, items) = with_signal(vec![1, 2, 3], |_, items| list(items));
    items.set(vec![1, 3]);
    ui.frame();
    assert!(ui.ui.find("row-2").is_some());
    assert_eq!(ui.bounds("row-3").y, 40.0);
    step(&mut ui, 110);
    // Gone, and the last row is now on its way up.
    assert!(ui.ui.find("row-2").is_none());
    assert_eq!(ui.bounds("row-3").y, 40.0);
    step(&mut ui, 50);
    assert_eq!(ui.bounds("row-3").y, 30.0);
    step(&mut ui, 60);
    assert_eq!(ui.bounds("row-3").y, 20.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn hits_follow_what_is_on_screen() {
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let (mut ui, x) = with_signal(0.0_f32, move |_, x| {
        column().align(Align::Start).child(
            row()
                .size(20.0)
                .translate_rx(move || (x.get(), 0.0))
                .transition(linear([Prop::Transform]))
                .on_click(move || count.set(count.get() + 1)),
        )
    });
    x.set(100.0);
    ui.frame();
    step(&mut ui, 50);
    ui.click_at(60.0, 10.0);
    ui.click_at(10.0, 10.0);
    assert_eq!(clicks.get(), 1);
}

/// Every glyph's place in the window as drawn: its own plus the run's shift.
fn letters(ui: &Harness) -> Vec<(f32, f32)> {
    let runs = ui.ui.scene().ops().iter().filter_map(|op| match op {
        Op::Glyphs(run) => Some(run),
        _ => None,
    });
    runs.flat_map(|run| {
        let [.., x, y] = run.transform.0;
        run.glyphs.iter().map(move |g| (g.x + x, g.y + y))
    })
    .collect()
}

/// Checks that `now` is `rest` moved as one piece, in steps a renderer can
/// draw, and returns by how much.
fn moved_as_one(rest: &[(f32, f32)], now: &[(f32, f32)]) -> (f32, f32) {
    assert_eq!(rest.len(), now.len());
    let by = (now[0].0 - rest[0].0, now[0].1 - rest[0].1);
    assert_eq!((by.0 * 4.0).fract(), 0.0, "quarter pixels across: {by:?}");
    assert_eq!(by.1.fract(), 0.0, "whole rows down: {by:?}");
    for (a, b) in rest.iter().zip(now) {
        assert_eq!((b.0 - a.0, b.1 - a.1), by, "a letter drifted");
    }
    by
}

#[test]
fn moving_text_keeps_its_letters_together() {
    let place = |shift: Signal<(f32, f32)>| {
        // A fractional place, where rounding shows, and several lines.
        column().padding(0.4).child(
            text("moving text over a few lines")
                .width(70.0)
                .line_height(1.33)
                .translate_rx(shift)
                .transition(linear([Prop::Transform])),
        )
    };
    let (mut ui, shift) = with_signal((0.0_f32, 0.0_f32), move |_, s| place(s));
    let rest = letters(&ui);
    assert!(rest.iter().any(|g| g.1 > rest[0].1), "several lines");
    shift.set((21.0, 10.5));
    ui.frame();
    let mut seen = Vec::new();
    for _ in 0..9 {
        step(&mut ui, 11);
        seen.push(moved_as_one(&rest, &letters(&ui)));
    }
    assert!(seen.iter().any(|by| by.0.fract() != 0.0), "{seen:?}");
    step(&mut ui, 20);
    // At rest the whole shift is rounded to 11 pixels.
    assert_eq!(moved_as_one(&rest, &letters(&ui)), (21.0, 11.0));
}

/// How far the first rectangle is from where it was laid out, in pixels.
fn shift_of(ui: &Harness) -> (f32, f32) {
    let op = ui.ui.scene().ops().iter().find_map(|op| match op {
        Op::Rect(rect) => Some(rect.transform.0),
        _ => None,
    });
    let [.., x, y] = op.expect("a rectangle");
    (x, y)
}

#[test]
fn scripts_and_followed_values_move_between_pixels_and_rest_on_them() {
    let followed = |on: Signal<bool>| {
        let x = animated(
            move || if on.get() { 33.3 } else { 0.0 },
            (ms(100), Ease::LINEAR),
        );
        // Through a memo, which hides the animated value from the setter.
        let far = memo(move || (x.get(), 0.0));
        row().size(20.0).bg(RED).translate_rx(far)
    };
    let (mut ui, on) = with_signal(false, |_, on| column().child(followed(on)));
    on.set(true);
    ui.frame();
    step(&mut ui, 50);
    assert!(
        (shift_of(&ui).0 - 16.65).abs() < 0.01,
        "{:?}",
        shift_of(&ui)
    );
    step(&mut ui, 60);
    assert_eq!(shift_of(&ui).0, 33.0, "whole pixels at rest");
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);

    let mut ui = Harness::new(|_| {
        let x = Keyframes::new(ms(100), [(0.0, 0.0), (1.0, 33.3)]).play();
        column().child(
            row()
                .size(20.0)
                .bg(RED)
                .translate_rx(move || (x.get(), 0.0)),
        )
    });
    step(&mut ui, 50);
    assert!(
        (shift_of(&ui).0 - 16.65).abs() < 0.01,
        "{:?}",
        shift_of(&ui)
    );
    step(&mut ui, 60);
    assert_eq!(shift_of(&ui).0, 33.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn an_element_beside_a_running_script_stays_on_whole_pixels() {
    let mut ui = Harness::new(|cx| {
        let long = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 100.0)]).play();
        let short = Keyframes::new(ms(100), [(0.0, 0.0), (1.0, 10.4)]).play();
        let still = cx.signal((5.4_f32, 0.0));
        let block = || row().size(20.0);
        column()
            .child(block().bg(RED).translate_rx(move || (short.get(), 0.0)))
            .child(block().bg(BLACK).translate_rx(still))
            .child(block().bg(WHITE).translate_rx(move || (long.get(), 0.0)))
    });
    let shift = |ui: &Harness, color: Color| {
        let mut ops = ui.ui.scene().ops().iter();
        ops.find_map(|op| match op {
            Op::Rect(r) if r.brush == Brush::Solid(color) => Some(r.transform.0[4]),
            _ => None,
        })
        .expect("drawn")
    };
    step(&mut ui, 55);
    assert!((shift(&ui, RED) - 5.72).abs() < 0.01);
    assert_eq!(shift(&ui, BLACK), 5.0, "nothing moves it");
    // Its own script ends while the other one goes on.
    step(&mut ui, 50);
    step(&mut ui, 16);
    assert_eq!(shift(&ui, RED), 10.0);
    assert!((shift(&ui, WHITE) - 12.1).abs() < 0.01);
}

#[test]
fn animated_values_follow_their_source() {
    let (mut ui, level) = with_signal(10.0_f32, |_, level| {
        let smooth = animated(level, (ms(100), Ease::LINEAR));
        column()
            .align(Align::Start)
            .child(row().height(8.0).width_rx(smooth).test_id("bar"))
            .child(text_rx(move || format!("{:.0}", smooth.get())))
    });
    assert_eq!(ui.bounds("bar").width, 10.0);
    level.set(110.0);
    ui.frame();
    step(&mut ui, 50);
    assert_eq!(ui.bounds("bar").width, 60.0);
    assert!(ui.ui.find_text("60").is_some());
    step(&mut ui, 60);
    assert_eq!(ui.bounds("bar").width, 110.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn keyframes_play_repeat_and_stop_with_their_view() {
    let (mut ui, open) = with_signal(true, |_, open| {
        column().align(Align::Start).child(show(open, |_| {
            let twice = Keyframes::new(ms(100), [(0.0, 10.0), (0.5, 30.0), (1.0, 20.0)])
                .repeat(2)
                .play();
            let spin = Keyframes::new(ms(100), [(0.0, 0.0), (1.0, 360.0)])
                .forever()
                .play();
            column()
                .child(row().height(5.0).width_rx(twice).test_id("twice"))
                .child(row().size(10.0).rotate_rx(spin))
        }))
    });
    step(&mut ui, 25);
    assert_eq!(ui.bounds("twice").width, 20.0);
    step(&mut ui, 100);
    assert_eq!(ui.bounds("twice").width, 20.0, "second round");
    step(&mut ui, 200);
    assert_eq!(ui.bounds("twice").width, 20.0, "ends on the last stop");
    assert_eq!(
        ui.ui.next_wakeup(),
        Wakeup::NextFrame,
        "one repeats forever"
    );
    open.set(false);
    ui.frame();
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn reduced_motion_applies_everything_at_once() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut ui = Harness::with(
        move |cx| {
            let on = cx.signal(false);
            out.set(Some(on));
            let smooth = animated(
                move || if on.get() { 50.0_f32 } else { 20.0 },
                (ms(100), Ease::LINEAR),
            );
            let spin = Keyframes::new(ms(100), [(0.0, 0.0), (1.0, 360.0)])
                .forever()
                .play();
            column()
                .align(Align::Start)
                .child(row().height(5.0).width_rx(smooth).test_id("bar"))
                .child(row().size(10.0).rotate_rx(spin))
                .child(show(on, |_| {
                    row()
                        .size(10.0)
                        .bg(RED)
                        .transition(linear([Prop::All]))
                        .enter(|s| s.opacity(0.0))
                        .exit(|s| s.opacity(0.0))
                        .test_id("panel")
                }))
        },
        UiConfig {
            reduced_motion: true,
            ..UiConfig::default()
        },
    );
    let on = handle.get().expect("mounted");
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    on.set(true);
    ui.frame();
    assert_eq!(ui.bounds("bar").width, 50.0);
    assert!(rect_of(ui.ui.scene(), RED).is_some() && opacity(&ui).is_none());
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    on.set(false);
    ui.frame();
    assert!(ui.ui.find("panel").is_none());
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn a_list_key_that_comes_back_turns_around() {
    let (mut ui, items) = with_signal(vec![1, 2, 3], |_, items| list(items));
    items.set(vec![1, 3]);
    ui.frame();
    step(&mut ui, 60);
    let there = opacity(&ui).expect("fading");
    items.set(vec![1, 2, 3]);
    ui.frame();
    assert_eq!(ui.ui.find_all("row-2").count(), 1);
    assert!(
        (opacity(&ui).expect("layer") - there).abs() < 0.001,
        "no jump"
    );
    step(&mut ui, 200);
    assert_eq!(opacity(&ui), None);
    let y: Vec<f32> = (1..=3).map(|i| ui.bounds(&format!("row-{i}")).y).collect();
    assert_eq!(y, [0.0, 20.0, 40.0]);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn show_else_runs_both_directions_at_once() {
    let (mut ui, first) = with_signal(true, |_, first| {
        let page = |name: &'static str| {
            row()
                .height(10.0)
                .test_id(name)
                .enter(|s| s.opacity(0.0))
                .exit(|s| s.opacity(0.0))
        };
        column().child(show_else(first, move |_| page("a"), move |_| page("b")))
    });
    step(&mut ui, 200);
    first.set(false);
    ui.frame();
    assert!(ui.ui.find("a").is_some() && ui.ui.find("b").is_some());
    step(&mut ui, 200);
    assert!(ui.ui.find("a").is_none() && ui.ui.find("b").is_some());
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn skew_and_affine_transition_together_without_layout() {
    let (mut ui, active) = with_signal(false, |_, active| {
        column().child(
            row()
                .size(20.0)
                .bg(RED)
                .transform_origin(0.0, 0.0)
                .skew_rx(move || {
                    if active.get() {
                        (40.0, -20.0)
                    } else {
                        (0.0, 0.0)
                    }
                })
                .affine_rx(move || {
                    if active.get() {
                        Affine::new(2.0, 0.0, 0.0, 1.0, 0.0, 0.0)
                    } else {
                        Affine::IDENTITY
                    }
                })
                .transition(Transition::new([Prop::Transform], ms(100), Ease::LINEAR)),
        )
    });
    let layouts = ui.ui.stats().layout_passes;
    let matrix = |ui: &Harness| {
        ui.ui
            .scene()
            .ops()
            .iter()
            .find_map(|op| match op {
                Op::Rect(rect) => Some(rect.transform),
                _ => None,
            })
            .expect("rectangle")
    };
    active.set(true);
    ui.frame();
    step(&mut ui, 50);
    let half = matrix(&ui);
    assert!((half.0[0] - 1.5).abs() < 0.001);
    assert!((half.0[1] - 1.5 * (-10_f32).to_radians().tan()).abs() < 0.001);
    assert!((half.0[2] - 20_f32.to_radians().tan()).abs() < 0.001);
    step(&mut ui, 50);
    assert_eq!(matrix(&ui).0[0], 2.0);
    assert_eq!(ui.ui.stats().layout_passes, layouts);
}
