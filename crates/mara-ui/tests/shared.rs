//! Elements that take the place of others with the same name, and elements that glide to a new
//! place, driven by a fake clock.

mod common;

use common::{Harness, Pixels};
use mara_scene::host::{Wakeup, WindowContent};
use mara_scene::{Brush, Op};
use mara_testing::TestApp;
use mara_types::WindowEvent;
use mara_ui::prelude::*;
use mara_ui::{Rect, UiConfig};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const TEAL: Color = Color::hex(0x0f766e);
const RED: Color = Color::hex(0xdc2626);
const BLUE: Color = Color::hex(0x2563eb);
const LINEAR: (std::time::Duration, Ease) = (ms(100), Ease::LINEAR);

fn with_signal<T: Clone + PartialEq + 'static>(
    initial: T,
    config: UiConfig,
    view: impl FnOnce(Scope, Signal<T>) -> Element,
) -> (Harness, Signal<T>) {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let ui = Harness::with(
        move |cx| {
            let signal = cx.signal(initial);
            handle.set(Some(signal));
            view(cx, signal)
        },
        config,
    );
    (ui, out.get().expect("mounted"))
}

fn window(width: f32, height: f32, scale: f32) -> UiConfig {
    UiConfig {
        size: Size::new(width, height),
        scale,
        clear: Color::WHITE,
        ..UiConfig::default()
    }
}

fn step(ui: &mut Harness, millis: u64) {
    ui.advance(millis);
    ui.frame();
}

/// Where a solid rectangle of this color stands on screen.
fn place_of(ui: &Harness, color: Color) -> Option<Rect> {
    ui.ui.scene().ops().iter().find_map(|op| match op {
        Op::Rect(rect) => match rect.brush {
            Brush::Solid(c) if near(c, color) => {
                Some(rect.transform.transform_rect(rect.shape.rect))
            }
            _ => None,
        },
        _ => None,
    })
}

fn near(a: Color, b: Color) -> bool {
    [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)]
        .iter()
        .all(|(a, b)| (a - b).abs() < 0.01)
}

#[track_caller]
fn assert_rect(got: Option<Rect>, want: Rect) {
    let got = got.expect("the box is painted");
    let off = [
        got.x - want.x,
        got.y - want.y,
        got.width - want.width,
        got.height - want.height,
    ];
    assert!(off.iter().all(|d| d.abs() < 0.02), "{got:?}, not {want:?}");
}

/// A small box at the bottom right, or a large one at the top left.
fn boxes(open: Signal<bool>) -> Element {
    show_else(
        move || open.get(),
        |_| {
            row()
                .absolute()
                .left(10.0)
                .top(20.0)
                .width(200.0)
                .height(100.0)
                .radius(20.0)
                .bg(TEAL)
                .test_id("large")
                .shared("box", LINEAR)
        },
        |_| {
            row()
                .absolute()
                .left(200.0)
                .top(150.0)
                .width(40.0)
                .height(30.0)
                .radius(4.0)
                .bg(TEAL)
                .test_id("small")
                .shared("box", LINEAR)
        },
    )
    .into_element()
}

#[test]
fn the_new_element_starts_at_the_old_one_and_arrives_at_its_place() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| boxes(open));
    open.set(true);
    ui.frame();
    assert_rect(place_of(&ui, TEAL), Rect::new(200.0, 150.0, 40.0, 30.0));
    step(&mut ui, 50);
    assert_rect(place_of(&ui, TEAL), Rect::new(105.0, 85.0, 120.0, 65.0));
    let radius = ui.ui.scene().ops().iter().find_map(|op| match op {
        Op::Rect(r) => Some(r.shape.radii.top_left),
        _ => None,
    });
    assert!((radius.expect("a box") - 12.0).abs() < 0.01, "{radius:?}");
    step(&mut ui, 50);
    assert_rect(place_of(&ui, TEAL), Rect::new(10.0, 20.0, 200.0, 100.0));
}

#[test]
fn nothing_runs_or_stays_once_it_has_arrived() {
    for scale in [1.0, 1.25] {
        let (mut ui, open) = with_signal(false, window(300.0, 200.0, scale), |_, open| cards(open));
        open.set(true);
        ui.frame();
        step(&mut ui, 50);
        step(&mut ui, 50);
        assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
        let (mut fresh, _) = with_signal(true, window(300.0, 200.0, scale), |_, open| cards(open));
        let (moved, fresh) = (ui.render(), fresh.render());
        let all = Rect::new(0.0, 0.0, 300.0, 200.0);
        assert_eq!(differing(&moved, &fresh, all, scale, 0), 0);
    }
}

/// A card in a list that scrolls, and the page about it. Text, colors and sizes differ.
fn cards(open: Signal<bool>) -> Element {
    show_else(
        move || open.get(),
        |_| {
            column().size(pct(100.0)).padding(10.0).child(
                column()
                    .width(260.0)
                    .padding(12.0)
                    .gap(6.0)
                    .radius(16.0)
                    .bg(Color::hex(0xdbeafe))
                    .test_id("page")
                    .shared("card", LINEAR)
                    .child(
                        text("Lake in the morning")
                            .font_size(24.0)
                            .shared("title", LINEAR),
                    )
                    .child(text("Taken from the eastern shore, before the wind.")),
            )
        },
        |_| {
            column()
                .size(pct(100.0))
                .padding(10.0)
                .overflow(Overflow::Scroll)
                .gap(8.0)
                .children((0..6).map(|i| {
                    let card = column()
                        .width(120.0)
                        .shrink(0.0)
                        .padding(8.0)
                        .radius(6.0)
                        .bg(Color::hex(0xfef3c7));
                    match i {
                        2 => card.test_id("card").shared("card", LINEAR).child(
                            text("Lake in the morning")
                                .font_size(12.0)
                                .shared("title", LINEAR),
                        ),
                        _ => card.child(text(format!("Card {i}"))),
                    }
                }))
        },
    )
    .into_element()
}

fn differing(a: &Pixels, b: &Pixels, area: Rect, scale: f32, by: i32) -> usize {
    let area = Rect::new(
        area.x * scale,
        area.y * scale,
        area.width * scale,
        area.height * scale,
    )
    .round_out();
    let mut off = 0;
    for y in area.y.max(0)..area.bottom().min(a.height as i32) {
        for x in area.x.max(0)..area.right().min(a.width as i32) {
            let (p, q) = (a.at(x as u32, y as u32), b.at(x as u32, y as u32));
            off += usize::from((0..3).any(|i| (i32::from(p[i]) - i32::from(q[i])).abs() > by));
        }
    }
    off
}

fn differing_green(a: &Pixels, b: &Pixels, area: Rect, scale: f32) -> usize {
    let (left, top) = ((area.x * scale) as u32, (area.y * scale) as u32);
    let (right, bottom) = (
        (area.right() * scale) as u32,
        (area.bottom() * scale) as u32,
    );
    (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter(|&(x, y)| a.at(x, y)[1].abs_diff(b.at(x, y)[1]) > 40)
        .count()
}

#[test]
fn the_first_frame_still_looks_like_the_old_element() {
    for scale in [1.0, 1.25] {
        let (mut ui, open) = with_signal(false, window(300.0, 200.0, scale), |_, open| cards(open));
        let before = ui.render();
        let card = ui.bounds("card");
        open.set(true);
        let first = ui.render();
        // Green alone: in a group letters are smoothed in gray, not per color.
        let off = differing_green(&before, &first, card, scale);
        assert!(off <= 6, "{off} pixels differ at scale {scale}");
    }
}

#[test]
fn a_change_halfway_goes_back_from_there() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| boxes(open));
    open.set(true);
    ui.frame();
    step(&mut ui, 50);
    let there = place_of(&ui, TEAL).expect("painted");
    open.set(false);
    ui.frame();
    assert_rect(place_of(&ui, TEAL), there);
    step(&mut ui, 100);
    assert_rect(place_of(&ui, TEAL), Rect::new(200.0, 150.0, 40.0, 30.0));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn changing_every_frame_does_not_pile_up_pictures() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| cards(open));
    let mut most = 0;
    for i in 0..40 {
        open.set(i % 2 == 0);
        ui.frame();
        step(&mut ui, 10);
        let ops = ui.ui.scene().ops().len();
        if i == 10 {
            most = ops;
        }
        assert!(i <= 10 || ops <= most + 40, "{ops} operations after {most}");
    }
}

#[test]
fn a_moving_element_lies_above_the_edges_it_passes() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| {
        column()
            .child(row().height(60.0).overflow(Overflow::Hidden).child(show(
                move || !open.get(),
                |_| row().size(40.0).shrink(0.0).bg(TEAL).shared("box", LINEAR),
            )))
            .child(
                row()
                    .width(300.0)
                    .height(100.0)
                    .overflow(Overflow::Hidden)
                    .child(show(
                        move || open.get(),
                        |_| row().size(40.0).shrink(0.0).bg(TEAL).shared("box", LINEAR),
                    )),
            )
            .child(
                row()
                    .absolute()
                    .left(0.0)
                    .top(30.0)
                    .width(300.0)
                    .height(50.0)
                    .bg(RED),
            )
    });
    open.set(true);
    ui.frame();
    step(&mut ui, 50);
    let seen = ui.render();
    // From 0 to 60: halfway it covers 30 to 70, under the red bar and across both clips.
    assert_eq!(seen.at(20, 31), [0x0f, 0x76, 0x6e]);
    assert_eq!(seen.at(20, 58), [0x0f, 0x76, 0x6e]);
    assert_eq!(seen.at(20, 68), [0x0f, 0x76, 0x6e]);
    assert_eq!(seen.at(60, 50), [0xdc, 0x26, 0x26]);
    step(&mut ui, 50);
    assert_eq!(ui.render().at(20, 70), [0xdc, 0x26, 0x26]);
}

#[test]
fn a_name_used_twice_is_reported_once_and_the_first_one_moves() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| {
        show_else(
            move || open.get(),
            |_| {
                column()
                    .child(row().size(40.0).bg(RED).shared("same", LINEAR))
                    .child(row().size(40.0).bg(BLUE).shared("same", LINEAR))
            },
            |_| {
                column()
                    .padding(100.0)
                    .child(row().size(20.0).shrink(0.0).bg(RED).shared("same", LINEAR))
            },
        )
        .into_element()
    });
    open.set(true);
    ui.frame();
    assert_rect(place_of(&ui, RED), Rect::new(100.0, 100.0, 20.0, 20.0));
    assert_rect(place_of(&ui, BLUE), Rect::new(0.0, 40.0, 40.0, 40.0));
    for _ in 0..5 {
        step(&mut ui, 30);
    }
    let said: Vec<_> = ui
        .ui
        .diagnostics()
        .iter()
        .filter(|d| d.contains("same"))
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
}

#[test]
fn several_names_move_at_once_and_later_ones_lie_above() {
    let tile = |color, x: f32, name: &'static str| {
        row()
            .absolute()
            .top(0.0)
            .left(x)
            .size(50.0)
            .bg(color)
            .shared(name, LINEAR)
    };
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), move |_, open| {
        show_else(
            move || open.get(),
            move |_| {
                stack()
                    .child(tile(RED, 100.0, "a"))
                    .child(tile(BLUE, 0.0, "b"))
            },
            move |_| {
                stack()
                    .child(tile(RED, 0.0, "a"))
                    .child(tile(BLUE, 100.0, "b"))
            },
        )
        .into_element()
    });
    open.set(true);
    ui.frame();
    assert_rect(place_of(&ui, RED), Rect::new(0.0, 0.0, 50.0, 50.0));
    assert_rect(place_of(&ui, BLUE), Rect::new(100.0, 0.0, 50.0, 50.0));
    step(&mut ui, 50);
    assert_eq!(ui.render().at(75, 25), [0x25, 0x63, 0xeb]);
}

#[test]
fn nothing_moves_where_motion_is_reduced() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| boxes(open));
    ui.send(WindowEvent::ReducedMotionChanged(true));
    open.set(true);
    ui.frame();
    assert_rect(place_of(&ui, TEAL), Rect::new(10.0, 20.0, 200.0, 100.0));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn clicks_go_to_the_final_place() {
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), move |_, open| {
        let count = count.clone();
        show_else(
            move || open.get(),
            move |_| {
                let count = count.clone();
                row()
                    .absolute()
                    .left(10.0)
                    .top(10.0)
                    .size(40.0)
                    .bg(TEAL)
                    .shared("box", LINEAR)
                    .on_click(move || count.set(count.get() + 1))
            },
            |_| {
                row()
                    .absolute()
                    .left(200.0)
                    .top(100.0)
                    .size(40.0)
                    .bg(TEAL)
                    .shared("box", LINEAR)
            },
        )
        .into_element()
    });
    open.set(true);
    ui.frame();
    step(&mut ui, 1);
    ui.click_at(220.0, 120.0);
    assert_eq!(clicks.get(), 0);
    ui.click_at(30.0, 30.0);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn readers_see_only_the_new_element() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| cards(open));
    open.set(true);
    ui.frame();
    step(&mut ui, 50);
    let (mut fresh, _) = with_signal(true, window(300.0, 200.0, 1.0), |_, open| cards(open));
    fresh.frame();
    let labels = |ui: &Harness| {
        let tree = format!("{:?}", ui.ui.access_tree());
        tree.matches("Lake in the morning").count()
    };
    assert_eq!(labels(&ui), labels(&fresh));
    assert_eq!(ui.bounds("page"), fresh.bounds("page"));
}

#[test]
fn an_old_element_on_its_way_out_hands_over_at_once() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| {
        stack()
            .child(show(
                move || !open.get(),
                |_| {
                    column()
                        .size(pct(100.0))
                        .exit(|s| s.opacity(0.0))
                        .child(row().size(40.0).bg(TEAL).shared("box", LINEAR))
                },
            ))
            .child(show(
                move || open.get(),
                |_| {
                    column()
                        .size(pct(100.0))
                        .padding(100.0)
                        .child(row().size(40.0).bg(TEAL).shared("box", LINEAR))
                },
            ))
    });
    open.set(true);
    ui.frame();
    step(&mut ui, 50);
    let boxes = ui
        .ui
        .scene()
        .ops()
        .iter()
        .filter(|op| matches!(op, Op::Rect(_)))
        .count();
    assert_eq!(boxes, 1);
    assert_rect(place_of(&ui, TEAL), Rect::new(50.0, 50.0, 40.0, 40.0));
}

#[test]
fn turn_and_opacity_come_along() {
    let (mut ui, open) = with_signal(false, window(300.0, 300.0, 1.0), |_, open| {
        let plate = || row().absolute().size(40.0).bg(TEAL).shared("box", LINEAR);
        show_else(
            move || open.get(),
            move |_| plate().left(200.0).top(200.0),
            move |_| plate().left(20.0).top(20.0).rotate(40.0).opacity(0.5),
        )
        .into_element()
    });
    open.set(true);
    ui.frame();
    step(&mut ui, 50);
    let (turn, opacity) = ui
        .ui
        .scene()
        .ops()
        .iter()
        .fold((0.0, 1.0), |(turn, o), op| match op {
            Op::Rect(r) => (r.transform.0[1].atan2(r.transform.0[0]).to_degrees(), o),
            Op::PushLayer(layer) => (turn, layer.opacity),
            _ => (turn, o),
        });
    assert!((turn - 20.0).abs() < 0.1, "{turn}");
    assert!((opacity - 0.75).abs() < 0.01, "{opacity}");
}

#[test]
fn a_sorted_list_and_a_changed_grid_glide_without_names() {
    let (mut ui, wide) = with_signal(false, window(300.0, 200.0, 1.0), |_, wide| {
        row()
            .width(300.0)
            .wrap(true)
            .child(
                row()
                    .height(20.0)
                    .bg(RED)
                    .glide(LINEAR)
                    .width_rx(move || if wide.get() { 300.0 } else { 100.0 }),
            )
            .child(row().width(100.0).height(20.0).bg(BLUE).glide(LINEAR))
    });
    wide.set(true);
    ui.frame();
    assert_rect(place_of(&ui, RED), Rect::new(0.0, 0.0, 100.0, 20.0));
    assert_rect(place_of(&ui, BLUE), Rect::new(100.0, 0.0, 100.0, 20.0));
    step(&mut ui, 50);
    assert_rect(place_of(&ui, RED), Rect::new(0.0, 0.0, 200.0, 20.0));
    let blue = place_of(&ui, BLUE).expect("painted");
    step(&mut ui, 50);
    let end = place_of(&ui, BLUE).expect("painted");
    assert!(
        (blue.x - (100.0 + end.x) * 0.5).abs() < 0.02,
        "{blue:?} {end:?}"
    );
    assert!((blue.y - end.y * 0.5).abs() < 0.02, "{blue:?} {end:?}");
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    ui.send(WindowEvent::Resized(Size::new(250.0, 200.0)));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn repainting_what_changed_equals_painting_everything() {
    for scale in [1.0, 1.25] {
        let out = Rc::new(Cell::new(None));
        let handle = out.clone();
        let mut app = TestApp::builder()
            .size(300.0, 200.0)
            .scale(scale)
            .verify_damage(true)
            .build(move |cx| {
                let open = cx.signal(false);
                handle.set(Some(open));
                cards(open)
            });
        let open: Signal<bool> = out.get().expect("mounted");
        // Panics where a repaired frame differs from a full one.
        for i in 0..24 {
            if i == 2 || i == 9 {
                open.set(i == 2);
            }
            app.advance(13);
        }
    }
}

#[test]
fn right_to_left_text_moves_from_its_own_side() {
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| {
        column()
            .width(300.0)
            .direction(Direction::RightToLeft)
            .child(show_else(
                move || open.get(),
                |_| {
                    text("שלום")
                        .font_size(40.0)
                        .width(280.0)
                        .shared("word", LINEAR)
                },
                |_| {
                    text("שלום")
                        .font_size(20.0)
                        .width(200.0)
                        .test_id("old")
                        .shared("word", LINEAR)
                },
            ))
    });
    let before = ui.render();
    let area = ui.bounds("old");
    open.set(true);
    let first = ui.render();
    let off = differing_green(&before, &first, area, 1.0);
    assert!(off <= 6, "{off} pixels differ");
}

#[test]
fn old_pictures_are_let_go() {
    let held: Rc<RefCell<Vec<std::sync::Weak<[u32]>>>> = Rc::default();
    let out = held.clone();
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), move |_, open| {
        let out = out.clone();
        let picture = move |shade: u32| {
            let pixels = vec![0xff00_0000 | shade; 16 * 16];
            let picture = Image::new(ImageId(shade.into()), (16, 16), 1, pixels);
            out.borrow_mut()
                .push(std::sync::Arc::downgrade(&picture.pixels));
            image(picture).shared("photo", LINEAR)
        };
        let other = picture.clone();
        show_else(
            move || open.get(),
            move |_| picture(90).size(100.0),
            move |_| other(200).size(50.0),
        )
        .into_element()
    });
    open.set(true);
    ui.frame();
    step(&mut ui, 50);
    assert!(held.borrow()[0].upgrade().is_some(), "it is still fading");
    step(&mut ui, 50);
    step(&mut ui, 50);
    assert!(held.borrow()[0].upgrade().is_none(), "nothing keeps it");
}

#[test]
fn pages_on_their_way_out_hand_over_each_time_one_goes_back_and_forth() {
    let held: Rc<RefCell<Vec<std::sync::Weak<[u32]>>>> = Rc::default();
    let out = held.clone();
    let view = move |open: Signal<bool>| {
        let page = move |inset: f32, size: f32| {
            let pixels = vec![0xff00_0000 | size as u32; 16 * 16];
            let picture = Image::new(ImageId(size as u64), (16, 16), 1, pixels);
            out.borrow_mut()
                .push(std::sync::Arc::downgrade(&picture.pixels));
            column()
                .absolute()
                .left(0.0)
                .top(0.0)
                .size(pct(100.0))
                .padding(inset)
                .transition(Transition::new([Prop::Opacity], ms(300), Ease::LINEAR))
                .exit(|s| s.opacity(0.0))
                .child(row().size(size).shrink(0.0).bg(TEAL).shared("box", LINEAR))
                .child(image(picture).size(size).shared("photo", LINEAR))
        };
        let other = page.clone();
        stack()
            .size(pct(100.0))
            .child(show(move || !open.get(), move |_| page(0.0, 40.0)))
            .child(show(move || open.get(), move |_| other(100.0, 20.0)))
    };
    let fresh = view.clone();
    let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| view(open));
    let boxes = |ui: &Harness| {
        let teal = |op: &&Op| match op {
            Op::Rect(rect) => {
                matches!(rect.brush, Brush::Solid(c) if near(c.with_alpha(1.0), TEAL))
            }
            _ => false,
        };
        ui.ui.scene().ops().iter().filter(teal).count()
    };
    let ends = [
        Rect::new(0.0, 0.0, 40.0, 40.0),
        Rect::new(100.0, 100.0, 20.0, 20.0),
    ];
    let mut from = ends[0];
    assert_rect(place_of(&ui, TEAL), from);
    // There and back twice, each time long before the page that goes is gone.
    for (turn, to_second) in [true, false, true, false].into_iter().enumerate() {
        open.set(to_second);
        ui.frame();
        assert_rect(place_of(&ui, TEAL), from);
        assert_eq!(boxes(&ui), 1, "at the start of turn {turn}");
        step(&mut ui, 30);
        // It keeps its speed for a moment when it turns around, so only the way is known.
        let now = place_of(&ui, TEAL).expect("painted");
        assert!((now.x - from.x).abs() > 1.0, "{now:?} after {from:?}");
        assert!((0.0..=100.0).contains(&now.x), "{now:?}");
        from = now;
        assert_eq!(boxes(&ui), 1, "during turn {turn}");
    }
    for _ in 0..40 {
        step(&mut ui, 10);
        assert_eq!(boxes(&ui), 1);
    }
    assert_rect(place_of(&ui, TEAL), ends[0]);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    let alive = |held: &[std::sync::Weak<[u32]>]| {
        let alive = held.iter().map(|p| p.upgrade().is_some());
        alive.collect::<Vec<_>>()
    };
    assert_eq!(alive(&held.borrow()), [false, false, false, false, true]);
    let (mut fresh, _) = with_signal(false, window(300.0, 200.0, 1.0), |_, open| fresh(open));
    let all = Rect::new(0.0, 0.0, 300.0, 200.0);
    assert_eq!(differing(&ui.render(), &fresh.render(), all, 1.0, 0), 0);
}

/// A box that is made larger, with a label in its middle that is in a box of its own.
fn labeled(large: Signal<bool>) -> Element {
    row()
        .height_rx(move || if large.get() { 120.0 } else { 40.0 })
        .width_rx(move || if large.get() { 240.0 } else { 80.0 })
        .bg(TEAL)
        .glide(LINEAR)
        .test_id("tile")
        .child(
            row()
                .grow(1.0)
                .center()
                .child(row().size(20.0).bg(RED).test_id("label")),
        )
}

fn count_of(ui: &Harness, color: Color) -> usize {
    let hit = |op: &&Op| match op {
        Op::Rect(r) => matches!(r.brush, Brush::Solid(c) if near(c.with_alpha(1.0), color)),
        _ => false,
    };
    ui.ui.scene().ops().iter().filter(hit).count()
}

#[test]
fn what_is_in_a_gliding_box_stands_where_it_belongs_and_keeps_its_size() {
    let (mut ui, large) = with_signal(false, window(300.0, 200.0, 1.0), |_, large| {
        column().align(Align::Start).child(labeled(large))
    });
    large.set(true);
    ui.frame();
    let want = [
        (
            Rect::new(0.0, 0.0, 80.0, 40.0),
            Rect::new(30.0, 10.0, 20.0, 20.0),
        ),
        (
            Rect::new(0.0, 0.0, 160.0, 80.0),
            Rect::new(70.0, 30.0, 20.0, 20.0),
        ),
        (
            Rect::new(0.0, 0.0, 240.0, 120.0),
            Rect::new(110.0, 50.0, 20.0, 20.0),
        ),
    ];
    for (i, (tile, label)) in want.into_iter().enumerate() {
        if i > 0 {
            step(&mut ui, 50);
        }
        assert_rect(place_of(&ui, TEAL), tile);
        assert_rect(place_of(&ui, RED), label);
        assert_eq!(count_of(&ui, RED), 1, "seen once");
        // Found, and so clicked, where it is seen.
        assert_rect(Some(ui.bounds("label")), label);
    }
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn a_glide_that_turns_around_goes_on_from_what_was_seen() {
    let (mut ui, large) = with_signal(false, window(300.0, 200.0, 1.0), |_, large| {
        column().align(Align::Start).child(labeled(large))
    });
    large.set(true);
    ui.frame();
    step(&mut ui, 50);
    let there = (place_of(&ui, TEAL), place_of(&ui, RED));
    large.set(false);
    ui.frame();
    assert_rect(place_of(&ui, TEAL), there.0.expect("painted"));
    assert_rect(place_of(&ui, RED), there.1.expect("painted"));
    step(&mut ui, 100);
    assert_rect(place_of(&ui, RED), Rect::new(30.0, 10.0, 20.0, 20.0));
}

#[test]
fn a_box_that_glides_in_a_gliding_one_goes_its_own_way_once() {
    let (mut ui, large) = with_signal(false, window(300.0, 200.0, 1.0), |_, large| {
        column().align(Align::Start).child(
            row()
                .width_rx(move || if large.get() { 240.0 } else { 80.0 })
                .height(40.0)
                .justify(Justify::End)
                .bg(TEAL)
                .glide(LINEAR)
                .child(row().width(20.0).bg(RED).glide(LINEAR)),
        )
    });
    large.set(true);
    ui.frame();
    assert_rect(place_of(&ui, RED), Rect::new(60.0, 0.0, 20.0, 40.0));
    step(&mut ui, 50);
    assert_rect(place_of(&ui, RED), Rect::new(140.0, 0.0, 20.0, 40.0));
    step(&mut ui, 50);
    assert_rect(place_of(&ui, RED), Rect::new(220.0, 0.0, 20.0, 40.0));
}

#[test]
fn shared_boxes_with_the_same_content_show_it_once() {
    let plate = |size: f32| {
        row()
            .size(size)
            .center()
            .bg(TEAL)
            .shared("plate", LINEAR)
            .child(row().size(20.0).bg(RED))
            .child(text("12"))
    };
    for other in [false, true] {
        let (mut ui, open) = with_signal(false, window(300.0, 200.0, 1.0), move |_, open| {
            show_else(
                move || open.get(),
                move |_| match other {
                    true => plate(160.0).child(text("more")),
                    false => plate(160.0),
                },
                move |_| plate(80.0),
            )
            .into_element()
        });
        open.set(true);
        ui.frame();
        step(&mut ui, 50);
        // Other content still fades from the one picture to the other.
        assert_eq!(count_of(&ui, RED), if other { 2 } else { 1 });
        let label = place_of(&ui, RED).expect("painted");
        assert_eq!(label.width == 20.0, !other, "{label:?}");
    }
}

#[test]
fn after_a_glide_everything_is_as_if_it_had_always_been_there() {
    let view = |large: Signal<bool>| {
        row()
            .width_rx(move || if large.get() { 280.0 } else { 90.0 })
            .padding(6.0)
            .gap(6.0)
            .bg(Color::hex(0xdbeafe))
            .glide(LINEAR)
            .child(
                text("Lines that break where the box ends right now, and not before")
                    .grow(1.0)
                    .min_width(0.0),
            )
            .child(
                canvas(|p, size| p.fill_rect(Rect::new(0.0, 0.0, size.width, 8.0), BLUE))
                    .width(pct(30.0))
                    .height(8.0),
            )
    };
    for scale in [1.0, 1.25] {
        let config = || window(300.0, 200.0, scale);
        let (mut ui, large) = with_signal(false, config(), |_, large| {
            column().align(Align::Start).child(view(large))
        });
        for to in [true, false, true] {
            large.set(to);
            ui.frame();
            for _ in 0..4 {
                step(&mut ui, 30);
            }
            let (mut fresh, _) = with_signal(to, config(), |_, large| {
                column().align(Align::Start).child(view(large))
            });
            let all = Rect::new(0.0, 0.0, 300.0, 200.0);
            let (moved, fresh) = (ui.render(), fresh.render());
            assert_eq!(differing(&moved, &fresh, all, scale, 0), 0, "{to} {scale}");
            assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
        }
    }
}
