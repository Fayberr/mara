//! Pointer events on nodes, the camera in people's hands, and windows without a graphics card.

mod common;

use common::Stage;
use mara_3d::{Camera, Material, Mesh, Orbit, Turn, Vec3, View, group, node, scene3d};
use mara_scene::{Op, host::Wakeup, host::WindowContent};
use mara_testing::TestApp;
use mara_types::WindowEvent;
use mara_ui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type Log = Rc<RefCell<Vec<String>>>;

fn front() -> Camera {
    Camera::new((0.0, 0.0, 10.0), Vec3::ZERO).flat(5.0)
}

fn said(log: &Log) -> Vec<String> {
    log.take()
}

#[test]
fn nodes_hear_of_the_pointer_from_the_inside_out() {
    let log: Log = Rc::default();
    let write = Rc::clone(&log);
    let mut app = TestApp::builder().size(200.0, 100.0).build(move |_| {
        let say = move |what: &'static str| {
            let log = Rc::clone(&write);
            move || log.borrow_mut().push(what.to_owned())
        };
        let (enter, leave, place) = (say("enter"), say("leave"), say(""));
        let box_ = node(Mesh::cube(1.0))
            .at((1.0, 0.0, 0.0))
            .turn(Turn::y(180.0))
            .cursor(CursorIcon::Pointer)
            .on_pointer_enter(move |_| enter())
            .on_pointer_leave(leave)
            .on_click_event(move |hit| {
                let Vec3 { x, y, z } = hit.local;
                let _ = &place;
                LOCAL.set((x, y, z));
                if hit.modifiers.shift {
                    hit.stop_propagation();
                }
            })
            .on_click(say("box"));
        scene3d()
            .camera(front())
            .node(group().on_click(say("group")).child(box_))
            // Nearer, and deaf: it hides what is behind it.
            .node(node(Mesh::cube(0.4)).at((1.4, 0.0, 2.0)))
            .width(200.0)
            .height(100.0)
            .child(
                row()
                    .absolute()
                    .left(0.0)
                    .top(0.0)
                    .size(20.0)
                    .on_click(say("button")),
            )
            .into_element()
    });
    // The box spans 110 to 130 by 40 to 60; its own x runs to the left after the half turn.
    app.click_at(115.0, 45.0);
    assert_eq!(said(&log), ["enter", "box", "group"]);
    let (x, y, z) = LOCAL.get();
    assert!((x - 0.25).abs() < 1e-3 && (y - 0.25).abs() < 1e-3 && (z + 0.5).abs() < 1e-3);
    app.click_at(128.0, 50.0);
    assert_eq!(said(&log), ["leave"], "something in front of it");
    app.move_to(112.0, 50.0);
    app.move_to(50.0, 50.0);
    assert_eq!(said(&log), ["enter", "leave"]);
    app.click_at(10.0, 10.0);
    assert_eq!(said(&log), ["button"], "elements on top come first");
}

thread_local! {
    static LOCAL: Cell<(f32, f32, f32)> = const { Cell::new((0.0, 0.0, 0.0)) };
}

fn orbiting(clicks: Rc<Cell<u32>>, out: Rc<Cell<Option<Orbit>>>) -> TestApp {
    TestApp::builder().size(200.0, 100.0).build(move |_| {
        let orbit = Orbit::new(Camera::new((0.0, 0.0, 4.0), Vec3::ZERO)).zoom(2.0, 8.0);
        out.set(Some(orbit));
        let add = move || clicks.set(clicks.get() + 1);
        scene3d()
            .orbit(orbit)
            .test_id("scene")
            .node(node(Mesh::cube(1.0)).on_click(add))
            .width(200.0)
            .height(100.0)
            .into_element()
    })
}

#[test]
fn hands_and_keys_move_the_camera_and_a_drag_is_no_click() {
    let (clicks, out) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(None)));
    let mut app = orbiting(Rc::clone(&clicks), Rc::clone(&out));
    let orbit = out.get().expect("mounted");
    let at = || orbit.camera().at;
    let near = |a: Vec3, b: (f32, f32, f32)| {
        assert!((a - Vec3::from(b)).length() < 0.02, "{a:?} {b:?}");
    };
    app.click_at(100.0, 50.0);
    assert_eq!(clicks.get(), 1);
    near(at(), (0.0, 0.0, 4.0));

    // Half the height to the right is a quarter turn: the left side comes to the front.
    app.drag((100.0, 50.0), (150.0, 50.0));
    near(at(), (-4.0, 0.0, 0.0));
    assert_eq!(clicks.get(), 1);
    orbit.reset();
    // Down shows the top, and never more than that.
    app.drag((100.0, 30.0), (100.0, 95.0));
    assert!(at().y > 3.99 && at().z > 0.0, "{:?}", at());
    orbit.reset();

    app.key("Left");
    near(
        at(),
        (
            -4.0 * 15f32.to_radians().sin(),
            0.0,
            4.0 * 15f32.to_radians().cos(),
        ),
    );
    app.key("Home");
    near(at(), (0.0, 0.0, 4.0));
    app.key("Shift+Right");
    let moved = orbit.camera();
    assert!(
        moved.target.x > 0.2 && moved.target.x == moved.at.x,
        "{moved:?}"
    );
    orbit.reset();
    for _ in 0..9 {
        app.key("-");
    }
    near(at(), (0.0, 0.0, 8.0));
    for _ in 0..20 {
        app.scroll(mara_testing::test_id("scene"), (0.0, 50.0));
    }
    near(at(), (0.0, 0.0, 2.0));
    app.settle();
    assert_eq!(app.ui().next_wakeup(), Wakeup::Idle);
}

#[test]
fn a_flat_camera_zooms_by_the_height_it_sees() {
    let cx = Scope::new_root();
    mara_reactive::with_owner(cx, || {
        let orbit = Orbit::new(front());
        orbit.zoom_by(2.0);
        assert_eq!(orbit.camera().view, View::Flat(2.5));
        orbit.move_by(1.0, 0.0);
        assert!((orbit.camera().target.x - 2.5).abs() < 1e-5);
        orbit.zoom_by(f32::NAN);
        assert_eq!(orbit.camera().view, View::Flat(2.5));
    });
}

fn with_stand_in(given: bool) -> TestApp {
    TestApp::builder().size(200.0, 100.0).build(move |_| {
        let scene = scene3d()
            .node(node(Mesh::cube(1.0)).material(Material::default()))
            .size(100.0);
        if given {
            scene.stand_in(|_| text("no 3D here")).into_element()
        } else {
            scene.into_element()
        }
    })
}

fn has_space(app: &TestApp) -> bool {
    app.scene()
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Space(_)))
}

#[test]
fn without_a_graphics_card_the_stand_in_shows_or_a_gray_box() {
    let mut app = with_stand_in(true);
    app.settle();
    assert!(app.find("no 3D here").is_some() && !has_space(&app));
    app.assert_idle();
    // The window moves to the card, and loses it again.
    app.window_event(WindowEvent::GraphicsCard(true));
    app.settle();
    assert!(app.find("no 3D here").is_none() && has_space(&app));
    app.window_event(WindowEvent::GraphicsCard(false));
    app.settle();
    assert!(app.find("no 3D here").is_some() && !has_space(&app));

    let mut app = with_stand_in(false);
    app.settle();
    let box_ = app.pixels().rgb_at(50, 50);
    assert!(
        box_[0] < 230 && box_[0] == box_[1] && box_[1] == box_[2],
        "{box_:?}"
    );
    app.assert_idle();
}

#[test]
fn a_hovered_node_can_change_its_look() {
    let mut stage = Stage::new((200.0, 100.0), 1.0, |cx| {
        let over = cx.signal(false);
        let color = move || Color::hex(if over.get() { 0xdc2626 } else { 0x2563eb });
        scene3d()
            .camera(front())
            .node(
                node(Mesh::cube(2.0))
                    .material_rx(move || Material::new(color()).unlit())
                    .on_pointer_enter(move |_| over.set(true))
                    .on_pointer_leave(move || over.set(false)),
            )
            .width(200.0)
            .height(100.0)
            .into_element()
    });
    assert_eq!(stage.draw().rgb_at(100, 50), [0x25, 0x63, 0xeb]);
    stage.app.move_to(100.0, 50.0);
    assert_eq!(stage.draw().rgb_at(100, 50), [0xdc, 0x26, 0x26]);
    stage.app.move_to(20.0, 50.0);
    assert_eq!(stage.draw().rgb_at(100, 50), [0x25, 0x63, 0xeb]);
}
