//! Gliding to and from the size of the content.

mod common;

use common::Harness;
use mara_reactive::Signal;
use mara_scene::host::{Wakeup, WindowContent};
use mara_types::WindowEvent;
use mara_ui::Size;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

fn linear(props: impl IntoIterator<Item = Prop>) -> Transition {
    Transition::new(props, ms(100), Ease::LINEAR)
}

fn with_signals<A: Copy + 'static>(view: impl FnOnce(Scope) -> (Element, A)) -> (Harness, A) {
    let out: Rc<Cell<Option<A>>> = Rc::default();
    let handle = out.clone();
    let ui = Harness::new(move |cx| {
        let (element, signals) = view(cx);
        handle.set(Some(signals));
        element
    });
    (ui, out.get().expect("mounted"))
}

fn step(ui: &mut Harness, millis: u64) {
    ui.advance(millis);
    ui.frame();
}

fn block(height: impl Reactive<f32>) -> Element {
    row().shrink(0.0).width(50.0).height_rx(height)
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.1, "{a}, expected {b}");
}

/// A box that is 20 high or as high as `content`.
fn fold(cx: Scope, open: bool, content: f32) -> (Element, (Signal<bool>, Signal<f32>)) {
    let (open, content) = (cx.signal(open), cx.signal(content));
    let folding = column()
        .test_id("fold")
        .shrink(0.0)
        .overflow(Overflow::Hidden)
        .height_rx(move || if open.get() { auto() } else { px(20.0) })
        .transition(linear([Prop::Height]))
        .child(block(content));
    let below = row().size(10.0).shrink(0.0).test_id("below");
    let page = column().align(Align::Start).child(folding).child(below);
    (page, (open, content))
}

#[test]
fn a_height_glides_to_auto_and_back() {
    let (mut ui, (open, _)) = with_signals(|cx| fold(cx, false, 120.0));
    open.set(true);
    ui.frame();
    near(ui.bounds("fold").height, 20.0);
    step(&mut ui, 50);
    near(ui.bounds("fold").height, 70.0);
    near(ui.bounds("below").y, 70.0);
    step(&mut ui, 60);
    assert_eq!(ui.bounds("fold").height, 120.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    open.set(false);
    ui.frame();
    near(ui.bounds("fold").height, 120.0);
    step(&mut ui, 25);
    near(ui.bounds("fold").height, 95.0);
    // Turning around keeps the place, and with it the speed.
    open.set(true);
    ui.frame();
    near(ui.bounds("fold").height, 95.0);
    step(&mut ui, 5);
    assert!(ui.bounds("fold").height < 95.0, "still on its way down");
    step(&mut ui, 100);
    assert_eq!(ui.bounds("fold").height, 120.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn content_that_changes_on_the_way_moves_the_goal() {
    let (mut ui, (open, content)) = with_signals(|cx| fold(cx, false, 120.0));
    open.set(true);
    ui.frame();
    step(&mut ui, 90);
    near(ui.bounds("fold").height, 110.0);
    content.set(220.0);
    ui.frame();
    near(ui.bounds("fold").height, 110.0);
    let mut last = 110.0;
    for _ in 0..10 {
        step(&mut ui, 10);
        let height = ui.bounds("fold").height;
        assert!(height - last < 25.0, "jumped from {last} to {height}");
        last = height;
    }
    assert_eq!(last, 220.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    // Once there it is plain `auto` again and follows at once.
    content.set(60.0);
    ui.frame();
    assert_eq!(ui.bounds("fold").height, 60.0);
}

#[test]
fn content_that_keeps_moving_does_not_hold_up_the_arrival() {
    let (mut ui, open) = with_signals(|cx| {
        let open = cx.signal(false);
        let breath = Keyframes::new(ms(400), [(0.0, 100.0), (1.0, 180.0)])
            .forever()
            .alternate()
            .play();
        let folding = column()
            .test_id("fold")
            .shrink(0.0)
            .overflow(Overflow::Hidden)
            .height_rx(move || if open.get() { auto() } else { px(20.0) })
            .transition(linear([Prop::Height]))
            .child(block(breath).test_id("content"));
        (column().align(Align::Start).child(folding), open)
    });
    open.set(true);
    ui.frame();
    let mut last = 20.0;
    for _ in 0..12 {
        step(&mut ui, 10);
        let height = ui.bounds("fold").height;
        assert!((height - last).abs() < 25.0, "from {last} to {height}");
        last = height;
    }
    for _ in 0..5 {
        step(&mut ui, 10);
        assert_eq!(ui.bounds("fold").height, ui.bounds("content").height);
    }
}

#[test]
fn layout_runs_once_more_only_when_a_goal_is_looked_up() {
    let (mut ui, (open, content)) = with_signals(|cx| fold(cx, false, 120.0));
    let mut passes = |ui: &mut Harness, millis| {
        let before = ui.ui.stats().layout_passes;
        step(ui, millis);
        ui.ui.stats().layout_passes - before
    };
    content.set(110.0);
    assert_eq!(passes(&mut ui, 10), 1, "nothing glides");
    open.set(true);
    assert_eq!(passes(&mut ui, 10), 2, "the goal, then the frame");
    for _ in 0..4 {
        assert_eq!(passes(&mut ui, 10), 1, "on the way");
    }
    content.set(150.0);
    assert_eq!(passes(&mut ui, 10), 2, "a new goal");
    assert_eq!(passes(&mut ui, 10), 1);
    step(&mut ui, 200);
    assert_eq!(passes(&mut ui, 10), 0, "there");
    content.set(90.0);
    assert_eq!(passes(&mut ui, 10), 1, "nothing glides any more");
}

#[test]
fn widths_stretched_and_grown_sizes_land_where_layout_has_them() {
    let (mut ui, open) = with_signals(|cx| {
        let open = cx.signal(false);
        let side = move |s: Element| {
            s.width_rx(move || if open.get() { auto() } else { px(40.0) })
                .transition(linear([Prop::Size]))
        };
        let page = column()
            .width(400.0)
            .child(side(row().height(10.0)).test_id("stretched"))
            .child(
                row()
                    .child(side(row().height(10.0)).grow(1.0).test_id("grown"))
                    .child(row().size(100.0).shrink(0.0)),
            )
            .child(row().child(side(column()).test_id("text").child(text("some words"))));
        (page, open)
    });
    // `grow` fills the row whatever the width says.
    let grown = ui.bounds("grown").width;
    near(grown, 300.0);
    open.set(true);
    ui.frame();
    step(&mut ui, 50);
    near(ui.bounds("stretched").width, 220.0);
    near(ui.bounds("grown").width, 300.0);
    let words = ui.bounds("text").width;
    step(&mut ui, 40);
    let almost = ui.bounds("text").width;
    step(&mut ui, 20);
    assert_eq!(ui.bounds("stretched").width, 400.0);
    let full = ui.bounds("text").width;
    assert!(
        40.0 < words && words < almost && almost < full,
        "{words} {almost} {full}"
    );
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn folds_inside_folds_open_together() {
    let (mut ui, open) = with_signals(|cx| {
        let open = cx.signal(false);
        let fold = move |id: &'static str, inside: Element| {
            column()
                .test_id(id)
                .shrink(0.0)
                .overflow(Overflow::Hidden)
                .height_rx(move || if open.get() { auto() } else { px(0.0) })
                .transition(linear([Prop::Height]))
                .child(inside)
        };
        let inner = fold("inner", block(|| 100.0));
        (
            column().align(Align::Start).child(fold("outer", inner)),
            open,
        )
    });
    open.set(true);
    ui.frame();
    for i in 1..10 {
        step(&mut ui, 10);
        near(ui.bounds("inner").height, 10.0 * i as f32);
        near(ui.bounds("outer").height, 10.0 * i as f32);
    }
    step(&mut ui, 20);
    assert_eq!(ui.bounds("outer").height, 100.0);
}

#[test]
fn enter_and_exit_may_start_and_end_at_nothing() {
    let (mut ui, open) = with_signals(|cx| {
        let open = cx.signal(false);
        let panel = show(open, |_| {
            column()
                .test_id("panel")
                .shrink(0.0)
                .overflow(Overflow::Hidden)
                .transition(linear([Prop::Height]))
                .enter(|s| s.height(0.0))
                .exit(|s| s.height(0.0))
                .child(block(|| 80.0))
        });
        let below = row().size(10.0).shrink(0.0).test_id("below");
        (column().align(Align::Start).child(panel).child(below), open)
    });
    open.set(true);
    ui.frame();
    near(ui.bounds("panel").height, 0.0);
    step(&mut ui, 50);
    near(ui.bounds("below").y, 40.0);
    step(&mut ui, 60);
    assert_eq!(ui.bounds("panel").height, 80.0);
    open.set(false);
    ui.frame();
    step(&mut ui, 50);
    near(ui.bounds("below").y, 40.0);
    // Back while leaving: on from where it is.
    open.set(true);
    ui.frame();
    near(ui.bounds("below").y, 40.0);
    step(&mut ui, 110);
    assert_eq!(ui.bounds("panel").height, 80.0);
    open.set(false);
    ui.frame();
    step(&mut ui, 110);
    assert!(ui.ui.find("panel").is_none(), "gone");
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn a_box_that_follows_its_content_glides_with_every_change() {
    let (mut ui, lines) = with_signals(|cx| {
        let lines = cx.signal(1);
        let field = |id, transition| {
            column()
                .test_id(id)
                .shrink(0.0)
                .width(200.0)
                .overflow(Overflow::Hidden)
                .transition(transition)
                .child(block(move || lines.get() as f32 * 20.0))
        };
        let page = column()
            .align(Align::Start)
            .child(field("follows", linear([Prop::Content])))
            // Without the position, which would glide along with the box above.
            .child(field("all", linear([Prop::All])).absolute().left(300.0));
        (page, lines)
    });
    assert_eq!(ui.bounds("follows").height, 20.0);
    lines.set(3);
    ui.frame();
    near(ui.bounds("follows").height, 20.0);
    assert_eq!(ui.bounds("all").height, 60.0, "not part of all");
    step(&mut ui, 50);
    near(ui.bounds("follows").height, 40.0);
    lines.set(4);
    ui.frame();
    near(ui.bounds("follows").height, 40.0);
    step(&mut ui, 110);
    assert_eq!(ui.bounds("follows").height, 80.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    lines.set(1);
    ui.frame();
    step(&mut ui, 50);
    near(ui.bounds("follows").height, 50.0);
}

#[test]
fn a_resized_window_starts_nothing() {
    let (mut ui, _) = with_signals(|_| {
        let bar = row()
            .test_id("bar")
            .height(10.0)
            .transition(linear([Prop::Content, Prop::Width]));
        (column().child(bar), ())
    });
    ui.send(WindowEvent::Resized(Size::new(500.0, 300.0)));
    assert_eq!(ui.bounds("bar").width, 500.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn with_reduced_motion_sizes_arrive_at_once() {
    let (mut ui, (open, content)) = with_signals(|cx| fold(cx, false, 120.0));
    open.set(true);
    ui.frame();
    step(&mut ui, 50);
    ui.send(WindowEvent::ReducedMotionChanged(true));
    assert_eq!(ui.bounds("fold").height, 120.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    open.set(false);
    ui.frame();
    assert_eq!(ui.bounds("fold").height, 20.0);
    content.set(50.0);
    open.set(true);
    ui.frame();
    assert_eq!(ui.bounds("fold").height, 50.0);
}
