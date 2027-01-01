//! Hit testing, pointer dispatch, states, focus, keyboard and scrolling.

mod common;

use common::{Harness, rect_of};
use mara_scene::host::{HostRequest, WindowContent};
use mara_types::PointerEventKind;
use mara_ui::prelude::*;
use mara_ui::{Modifiers, Point};
use std::cell::{Cell, RefCell};
use std::f32::consts::FRAC_PI_3;
use std::rc::Rc;

const RED: Color = Color::hex(0xff0000);
const BLUE: Color = Color::hex(0x0000ff);

type Log = Rc<RefCell<Vec<&'static str>>>;

fn note(log: &Log, what: &'static str) -> impl FnMut() + 'static {
    let log = log.clone();
    move || log.borrow_mut().push(what)
}

fn seen(log: &Log, what: &'static str) -> impl FnMut(&mut Event) + 'static {
    let mut note = note(log, what);
    move |_| note()
}

fn clicks_at(ui: &mut Harness, log: &Log, x: f32, y: f32) -> Vec<&'static str> {
    log.borrow_mut().clear();
    ui.advance(1000);
    ui.click_at(x, y);
    log.borrow().clone()
}

#[test]
fn rotation_moves_the_hit_area() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        column().child(
            row()
                .absolute()
                .left(100.0)
                .top(100.0)
                .width(100.0)
                .height(20.0)
                .rotate(90.0)
                .test_id("bar")
                .on_click(note(&inner, "bar")),
        )
    });
    // The center is (150, 110); upright it now reaches from y 60 to 160.
    assert_eq!(clicks_at(&mut ui, &log, 150.0, 65.0), ["bar"]);
    assert_eq!(clicks_at(&mut ui, &log, 150.0, 155.0), ["bar"]);
    assert_eq!(clicks_at(&mut ui, &log, 105.0, 110.0), [""; 0]);
    let b = ui.bounds("bar");
    assert!((b.width - 20.0).abs() < 0.01 && (b.height - 100.0).abs() < 0.01);
}

#[test]
fn hit_testing_follows_a_3d_projection() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        column().child(
            row()
                .absolute()
                .left(100.0)
                .top(100.0)
                .size(200.0)
                .transform(Transform3d::new().perspective(400.0).rotate_y(FRAC_PI_3))
                .on_click(note(&inner, "card"))
                .child(row().size(20.0).on_click(note(&inner, "corner"))),
        )
    });
    // Turned 60 degrees the card is about half as wide, around x = 200.
    assert_eq!(clicks_at(&mut ui, &log, 200.0, 200.0), ["card"]);
    assert_eq!(clicks_at(&mut ui, &log, 105.0, 200.0), [""; 0]);
    assert_eq!(clicks_at(&mut ui, &log, 295.0, 200.0), [""; 0]);
    // The child stays glued to its corner of the projected card. The point
    // comes from the same matrix, computed independently here.
    let corner = |x: f32, y: f32| {
        let m = Transform3d::new()
            .perspective(400.0)
            .rotate_y(FRAC_PI_3)
            .to_homography();
        let p = m
            .transform_point(Point::new(x - 100.0, y - 100.0))
            .expect("in front");
        Point::new(p.x + 200.0, p.y + 200.0)
    };
    let p = corner(10.0, 10.0);
    assert_eq!(clicks_at(&mut ui, &log, p.x, p.y), ["corner", "card"]);
}

#[test]
fn rounded_clips_cut_off_the_corners() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        column().align(Align::Start).child(
            column()
                .size(100.0)
                .radius(50.0)
                .overflow(Overflow::Hidden)
                .child(
                    row()
                        .height(100.0)
                        .shrink(0.0)
                        .bg(RED)
                        .on_click(note(&inner, "child")),
                )
                .child(
                    row()
                        .height(50.0)
                        .shrink(0.0)
                        .on_click(note(&inner, "cut off")),
                ),
        )
    });
    assert_eq!(clicks_at(&mut ui, &log, 50.0, 50.0), ["child"]);
    assert_eq!(clicks_at(&mut ui, &log, 4.0, 4.0), [""; 0]);
    assert_eq!(clicks_at(&mut ui, &log, 50.0, 120.0), [""; 0]);
}

#[test]
fn z_index_orders_hits_and_respects_clips() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        let tile = |name| {
            row()
                .absolute()
                .top(0.0)
                .left(0.0)
                .size(50.0)
                .on_click(note(&inner, name))
        };
        // With a z_index the column is a stacking context, so its negative
        // children stay above its own box, as in CSS.
        column()
            .z_index(0)
            .child(tile("raised").z_index(2))
            .child(tile("later"))
            .child(tile("below").z_index(-1).left(30.0))
            .child(
                // Raised content still cannot leave a clipping box.
                column()
                    .absolute()
                    .top(100.0)
                    .left(0.0)
                    .size(40.0)
                    .overflow(Overflow::Hidden)
                    .child(
                        row()
                            .size(80.0)
                            .shrink(0.0)
                            .z_index(5)
                            .on_click(note(&inner, "clipped")),
                    ),
            )
    });
    assert_eq!(clicks_at(&mut ui, &log, 10.0, 10.0), ["raised"]);
    assert_eq!(clicks_at(&mut ui, &log, 40.0, 10.0), ["raised"]);
    assert_eq!(clicks_at(&mut ui, &log, 60.0, 10.0), ["below"]);
    assert_eq!(clicks_at(&mut ui, &log, 20.0, 120.0), ["clipped"]);
    assert_eq!(clicks_at(&mut ui, &log, 60.0, 120.0), [""; 0]);
}

#[test]
fn pointer_events_and_visibility() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        stack()
            .child(row().on_click(note(&inner, "under")))
            .child(
                row()
                    .pointer_events(false)
                    .on_click(note(&inner, "veil"))
                    .child(
                        row()
                            .width(50.0)
                            .pointer_events(true)
                            .on_click(note(&inner, "hole")),
                    ),
            )
            .child(row().visible(false).on_click(note(&inner, "hidden")))
    });
    assert_eq!(clicks_at(&mut ui, &log, 400.0, 10.0), ["under"]);
    assert_eq!(clicks_at(&mut ui, &log, 10.0, 10.0), ["hole", "veil"]);
}

#[test]
fn events_capture_down_and_bubble_up() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        column()
            .on_pointer_down_capture(seen(&inner, "outer capture"))
            .on_pointer_down(seen(&inner, "outer"))
            .on_click(note(&inner, "outer click"))
            .child(
                row()
                    .height(40.0)
                    .on_pointer_down(seen(&inner, "inner"))
                    .on_click(note(&inner, "inner click")),
            )
            .child(row().height(40.0).on_click_event({
                let mut n = note(&inner, "stopper");
                move |e| {
                    n();
                    e.stop_propagation();
                }
            }))
    });
    assert_eq!(
        clicks_at(&mut ui, &log, 10.0, 10.0),
        [
            "outer capture",
            "inner",
            "outer",
            "inner click",
            "outer click"
        ]
    );
    assert_eq!(
        clicks_at(&mut ui, &log, 10.0, 50.0),
        ["outer capture", "outer", "stopper"]
    );
}

#[test]
fn press_and_release_must_share_a_target() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        column()
            .child(row().height(40.0).on_click(note(&inner, "a")))
            .child(row().height(40.0).on_click(note(&inner, "b")))
    });
    ui.down(10.0, 10.0);
    ui.up(10.0, 50.0);
    assert!(log.borrow().is_empty());
}

#[test]
fn double_click_needs_two_quick_clicks() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        column().child(
            row()
                .height(40.0)
                .on_click(note(&inner, "one"))
                .on_double_click(note(&inner, "two")),
        )
    });
    ui.click_at(10.0, 10.0);
    ui.advance(100);
    ui.click_at(11.0, 10.0);
    assert_eq!(*log.borrow(), ["one", "one", "two"]);
    log.borrow_mut().clear();
    ui.advance(600);
    ui.click_at(11.0, 10.0);
    assert_eq!(*log.borrow(), ["one"]);
}

#[test]
fn a_captured_pointer_keeps_reporting_outside() {
    let moves = Rc::new(RefCell::new(Vec::new()));
    let out = moves.clone();
    let mut ui = Harness::new(move |_| {
        column().align(Align::Start).padding(10.0).child(
            row()
                .size(20.0)
                .on_pointer_down(|e| e.capture_pointer())
                .on_pointer_move(move |e| out.borrow_mut().push(e.local_position())),
        )
    });
    ui.down(15.0, 15.0);
    ui.move_to(300.0, 200.0);
    ui.up(300.0, 200.0);
    ui.move_to(301.0, 200.0);
    assert_eq!(*moves.borrow(), [Point::new(290.0, 190.0)]);
}

#[test]
fn hover_and_active_styles_cursor_and_enter_leave() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        column().align(Align::Start).child(
            row()
                .size(40.0)
                .bg(RED)
                .cursor(CursorIcon::Pointer)
                .hover(|s| s.bg(BLUE))
                .active(|s| s.bg(Color::BLACK))
                .on_pointer_enter(seen(&inner, "enter"))
                .on_pointer_leave(seen(&inner, "leave"))
                .child(row().size(10.0)),
        )
    });
    let color = |ui: &Harness| {
        [RED, BLUE, Color::BLACK]
            .into_iter()
            .find(|&c| rect_of(ui.ui.scene(), c).is_some())
    };
    assert_eq!(color(&ui), Some(RED));
    ui.move_to(20.0, 20.0);
    assert_eq!(color(&ui), Some(BLUE));
    assert_eq!(
        ui.ui.take_requests(),
        [HostRequest::SetCursor(CursorIcon::Pointer)]
    );
    // Moving onto a child is not leaving.
    ui.move_to(5.0, 5.0);
    ui.down(5.0, 5.0);
    assert_eq!(color(&ui), Some(Color::BLACK));
    ui.up(5.0, 5.0);
    assert_eq!(color(&ui), Some(BLUE));
    ui.pointer(PointerEventKind::Leave, 0.0, 0.0);
    assert_eq!(color(&ui), Some(RED));
    assert_eq!(
        ui.ui.take_requests(),
        [HostRequest::SetCursor(CursorIcon::Default)]
    );
    assert_eq!(*log.borrow(), ["enter", "leave"]);
}

#[test]
fn hover_follows_content_that_moves_under_the_pointer() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let pushed = cx.signal(false);
        out.set(Some(pushed));
        column()
            .child(show(pushed, |_| row().height(40.0)))
            .child(row().height(40.0).bg(RED).hover(|s| s.bg(BLUE)))
    });
    ui.move_to(10.0, 10.0);
    assert!(rect_of(ui.ui.scene(), BLUE).is_some());
    handles.get().expect("mounted").set(true);
    ui.frame();
    assert!(rect_of(ui.ui.scene(), RED).is_some() && rect_of(ui.ui.scene(), BLUE).is_none());
}

#[test]
fn tab_order_focus_visible_and_keyboard_clicks() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |_| {
        let button = |name: &'static str| {
            row()
                .height(20.0)
                .test_id(name)
                .focus(|s| s.bg(RED))
                .focus_visible(|s| s.border(2.0, BLUE))
                .on_click(note(&inner, name))
        };
        column()
            .on_key_down(seen(&inner, "shortcut"))
            .child(button("a"))
            .child(button("skipped").disabled(true))
            .child(button("b"))
    });
    let id = |ui: &Harness, name: &str| ui.ui.find(name);
    let tab = |ui: &mut Harness| ui.key(Key::Tab, Modifiers::NONE);
    tab(&mut ui);
    assert_eq!(ui.ui.focused(), id(&ui, "a"));
    let keyboard_ring = |ui: &Harness| {
        ui.ui
            .scene()
            .ops()
            .iter()
            .any(|op| matches!(op, mara_scene::Op::Border(_)))
    };
    assert!(keyboard_ring(&ui));
    // The disabled button is skipped, and the column that only listens for
    // shortcuts is no stop.
    tab(&mut ui);
    assert_eq!(ui.ui.focused(), id(&ui, "b"));
    ui.key(Key::Tab, Modifiers::SHIFT);
    assert_eq!(ui.ui.focused(), id(&ui, "a"));

    log.borrow_mut().clear();
    ui.key(Key::Enter, Modifiers::NONE);
    ui.key(Key::Space, Modifiers::NONE);
    assert_eq!(*log.borrow(), ["shortcut", "a", "shortcut", "a"]);

    // Focus from the pointer shows no keyboard ring.
    ui.click("b");
    assert_eq!(ui.ui.focused(), id(&ui, "b"));
    assert!(rect_of(ui.ui.scene(), RED).is_some() && !keyboard_ring(&ui));
    ui.click_at(500.0, 500.0);
    assert_ne!(ui.ui.focused(), id(&ui, "b"));
}

#[test]
fn autofocus_blur_and_unmount_release_focus() {
    let log = Log::default();
    let inner = log.clone();
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let open = cx.signal(true);
        out.set(Some(open));
        column().child(show(open, move |_| {
            row()
                .height(20.0)
                .focusable(true)
                .autofocus()
                .on_focus(note(&inner, "focus"))
                .on_blur(note(&inner, "blur"))
                .test_id("field")
        }))
    });
    assert_eq!(ui.ui.focused(), ui.ui.find("field"));
    assert_eq!(*log.borrow(), ["focus"]);
    handles.get().expect("mounted").set(false);
    ui.frame();
    assert_eq!(ui.ui.focused(), None);
}

#[test]
fn signals_created_in_handlers_die_with_their_element() {
    let made: Rc<Cell<Option<Signal<i32>>>> = Rc::default();
    let out = made.clone();
    let handles = Rc::new(Cell::new(None));
    let open_out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let open = cx.signal(true);
        open_out.set(Some(open));
        column().child(show(open, move |_| {
            let out = out.clone();
            row()
                .height(20.0)
                .on_click(move || out.set(Some(mara_reactive::signal(1))))
        }))
    });
    ui.click_at(5.0, 5.0);
    let signal = made.get().expect("clicked");
    assert_eq!(signal.try_get(), Some(1));
    handles.get().expect("mounted").set(false);
    ui.frame();
    assert_eq!(signal.try_get(), None);
}

#[test]
fn a_handler_may_remove_its_own_element() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = Harness::new(move |cx| {
        let open = cx.signal(true);
        column().on_click(note(&inner, "outer")).child(show(open, {
            let inner = inner.clone();
            move |_| {
                let mut n = note(&inner, "close");
                row().height(20.0).test_id("close").on_click(move || {
                    n();
                    open.set(false);
                })
            }
        }))
    });
    ui.click_at(5.0, 5.0);
    assert_eq!(*log.borrow(), ["close", "outer"]);
    assert_eq!(ui.ui.find("close"), None);
}

#[test]
fn unhandled_wheel_scrolls_the_nearest_container_then_its_parent() {
    let mut ui = Harness::new(|_| {
        let block = |h: f32| row().height(h).shrink(0.0);
        column()
            .height(100.0)
            .align_self(Align::Start)
            .width(100.0)
            .overflow(Overflow::Scroll)
            .test_id("outer")
            .child(
                column()
                    .height(60.0)
                    .shrink(0.0)
                    .overflow(Overflow::Scroll)
                    .test_id("inner")
                    .child(block(100.0)),
            )
            .child(block(30.0).on_wheel(|e| e.prevent_default()))
            .child(block(200.0))
    });
    let offset = |ui: &Harness, id| {
        ui.ui
            .scroll_offset(ui.ui.find(id).expect("node"))
            .map(|p| p.y)
    };
    // Negative y is scrolling down.
    ui.wheel(10.0, 10.0, -25.0);
    assert_eq!(
        (offset(&ui, "inner"), offset(&ui, "outer")),
        (Some(25.0), Some(0.0))
    );
    ui.wheel(10.0, 10.0, -25.0);
    assert_eq!(offset(&ui, "inner"), Some(40.0));
    ui.wheel(10.0, 10.0, -25.0);
    assert_eq!(offset(&ui, "outer"), Some(25.0));
    // The handler that prevents the default keeps everything still.
    ui.wheel(10.0, 40.0, -25.0);
    assert_eq!(offset(&ui, "outer"), Some(25.0));
    ui.wheel(10.0, 90.0, 1000.0);
    assert_eq!(offset(&ui, "outer"), Some(0.0));
}

#[test]
fn state_styles_can_be_reactive_and_cursors_can_change_under_the_pointer() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let accent = cx.signal(BLUE);
        let busy = cx.signal(false);
        out.set(Some((accent, busy)));
        column().align(Align::Start).child(
            row()
                .size(40.0)
                .bg(RED)
                .hover(|s| s.bg_rx(accent))
                .cursor_rx(move || {
                    if busy.get() {
                        CursorIcon::Wait
                    } else {
                        CursorIcon::Pointer
                    }
                }),
        )
    });
    let (accent, busy) = handles.get().expect("mounted");
    ui.move_to(10.0, 10.0);
    assert!(rect_of(ui.ui.scene(), BLUE).is_some());
    ui.ui.take_requests();
    accent.set(Color::BLACK);
    busy.set(true);
    ui.frame();
    assert!(rect_of(ui.ui.scene(), Color::BLACK).is_some());
    assert_eq!(
        ui.ui.take_requests(),
        [HostRequest::SetCursor(CursorIcon::Wait)]
    );
}

#[test]
fn links_in_rich_text_can_be_clicked() {
    let log = Log::default();
    let inner = log.clone();
    let opened = Rc::new(Cell::new(None));
    let link = opened.clone();
    let mut ui = Harness::new(move |_| {
        column()
            .align(Align::Start)
            .on_link(move |id| link.set(Some(id)))
            .child(
                // The link is the second half of the line.
                rich_text([span("plain words "), span("linked words").link(7)])
                    .padding(10.0)
                    .test_id("line")
                    .on_click(note(&inner, "line")),
            )
    });
    let line = ui.bounds("line");
    let y = line.center().y;
    ui.move_to(line.x + 30.0, y);
    assert!(
        ui.ui.take_requests().is_empty(),
        "no link cursor on plain text"
    );
    ui.click_at(line.x + 30.0, y);
    assert_eq!(opened.get(), None);

    ui.advance(1000);
    ui.move_to(line.right() - 30.0, y);
    assert_eq!(
        ui.ui.take_requests(),
        [HostRequest::SetCursor(CursorIcon::Pointer)]
    );
    ui.click_at(line.right() - 30.0, y);
    assert_eq!(opened.get(), Some(7));
    assert_eq!(*log.borrow(), ["line", "line"], "clicks still happen");

    // Pressing elsewhere and releasing on the link opens nothing.
    opened.set(None);
    ui.advance(1000);
    ui.down(line.x + 30.0, y);
    ui.up(line.right() - 30.0, y);
    assert_eq!(opened.get(), None);
}

#[test]
fn keys_without_focus_reach_the_first_listener_inside_plain_wrappers() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    let mut ui = Harness::new(move |_| {
        let (root, field) = (log.clone(), log.clone());
        // Two boxes around the view, as `themed` and an app's own frame put there.
        column().child(show(
            || true,
            move |_| {
                let (root, field) = (root.clone(), field.clone());
                column().child(
                    column()
                        .on_key_down(move |_| root.borrow_mut().push("view"))
                        .child(
                            row()
                                .size(20.0)
                                .focusable(true)
                                .on_key_down(move |_| field.borrow_mut().push("field")),
                        ),
                )
            },
        ))
    });
    ui.key(Key::Escape, Modifiers::default());
    assert_eq!(*seen.borrow(), ["view"]);
}

#[test]
fn keys_without_focus_are_not_put_into_what_could_be_focused() {
    let heard = Rc::new(Cell::new(0));
    let count = heard.clone();
    let mut ui = Harness::new(move |_| {
        column().child(
            row()
                .size(20.0)
                .focusable(true)
                .on_key_down(move |_| count.set(count.get() + 1)),
        )
    });
    ui.key(Key::Escape, Modifiers::default());
    assert_eq!(heard.get(), 0);
}
