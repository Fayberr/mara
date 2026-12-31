//! A slider whose every part is the app's own element keeps its behaviour.

mod common;

use common::{Settled, looks, mount_with, mouse, settle, sheet, value};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role};
use mara_types::{PointerButton, PointerEventKind};
use mara_ui::{Color, Element, Styled, column, row, text_rx};
use mara_widgets::{SliderState, slider, use_theme};
use std::cell::Cell;

thread_local! {
    static STATE: Cell<Option<SliderState>> = const { Cell::new(None) };
}

fn state() -> SliderState {
    STATE.get().expect("the thumb was built")
}

const ORANGE: u32 = 0xd9480f;

/// A square thumb on a thin track, with marks and a bubble.
fn own(value: Signal<f32>, vertical: bool) -> mara_widgets::Slider {
    let theme = use_theme();
    let ink = move || theme.with(|t| t.colors.text);
    let mut control = slider(value).range(0.0, 100.0).step(5.0);
    if vertical {
        control = control.vertical();
    }
    control
        .marks([0.0, 25.0, 50.0, 75.0, 100.0, 140.0])
        .thumb_size(16.0)
        .track_view(move |_| {
            let bar = column().border_width(1.0).border_color_rx(move || {
                let c = ink();
                mara_ui::BorderColors([c; 4])
            });
            if vertical {
                bar.width(8.0)
            } else {
                bar.height(8.0)
            }
        })
        .fill_view(move |_| {
            let bar = column().bg(Color::hex(ORANGE));
            if vertical {
                bar.width(8.0)
            } else {
                bar.height(8.0)
            }
        })
        .thumb_view(move |s: SliderState| {
            STATE.set(Some(s));
            column()
                .size(14.0)
                .rotate(45.0)
                .bg_rx(move || {
                    if s.dragging() {
                        Color::hex(ORANGE)
                    } else {
                        ink()
                    }
                })
                .border_width(2.0)
                .border_color_rx(move || {
                    let ring = s.focused();
                    mara_ui::BorderColors(
                        [if ring {
                            Color::hex(ORANGE)
                        } else {
                            Color::TRANSPARENT
                        }; 4],
                    )
                })
        })
        .mark_view(move |mark| {
            column()
                .size(6.0)
                .rounded_full()
                .bg_rx(move || if mark.filled() { Color::WHITE } else { ink() })
        })
        .bubble_view(move |s| {
            column()
                .padding((1.0, 6.0))
                .radius(2.0)
                .bg(Color::hex(ORANGE))
                .color(Color::WHITE)
                .font_size(11.0)
                .opacity_rx(move || {
                    if s.dragging() || s.focused() {
                        1.0
                    } else {
                        0.0
                    }
                })
                .child(text_rx(move || format!("{} %", s.value())).text_wrap(false))
        })
}

#[derive(Clone, Copy)]
struct Signals {
    value: Signal<f32>,
    off: Signal<bool>,
}

fn pair(replaced: bool) -> common::Mounted<Signals> {
    mount_with(TestApp::builder().size(300.0, 160.0), move |cx: Scope| {
        let s = Signals {
            value: cx.signal(50.0),
            off: cx.signal(false),
        };
        let control = if replaced {
            own(s.value, false)
        } else {
            slider(s.value).range(0.0, 100.0).step(5.0)
        };
        let view = column()
            .disabled_rx(move || s.off.get())
            .padding_top(30.0)
            .child(control.width(200.0));
        (s, view)
    })
}

/// What assistive technology sees of a slider.
fn told(app: &TestApp) -> (usize, String, Option<String>) {
    let all = app.find_all(role(Role::Slider));
    let id = all[0];
    (
        all.len(),
        value(app, id),
        app.ui().aria_label(id).map(|s| s.to_string()),
    )
}

#[test]
fn keys_pointer_and_accessibility_are_those_of_the_themed_slider() {
    let (mut plain, mut mine) = (pair(false), pair(true));
    assert_eq!(told(&plain.app), told(&mine.app));
    for m in [&mut plain, &mut mine] {
        m.app.key("Tab");
        for key in [
            "ArrowRight",
            "ArrowRight",
            "ArrowDown",
            "PageUp",
            "End",
            "ArrowLeft",
        ] {
            m.app.key(key);
        }
        assert_eq!(m.state.value.get_untracked(), 95.0);
        m.app.key("Home");
        assert_eq!(m.state.value.get_untracked(), 0.0);
    }
    assert_eq!(told(&plain.app), told(&mine.app));
    // The slider starts at x = 20 and is 200 wide: the thumb travels 28 to 212.
    for x in [21.0, 28.0, 74.0, 120.0, 166.0, 219.0] {
        for m in [&mut plain, &mut mine] {
            m.app.click_at(x, 60.0);
        }
        assert_eq!(
            plain.state.value.get_untracked(),
            mine.state.value.get_untracked(),
            "at {x}"
        );
    }
}

#[test]
fn the_parts_read_dragging_hovering_focus_and_disabled() {
    let mut m = pair(true);
    let s = state();
    assert_eq!((s.value(), s.share()), (50.0, 0.5));
    assert!(!(s.hovered() || s.focused() || s.dragging() || s.disabled() || s.vertical()));

    m.app.move_to(120.0, 60.0);
    assert!(s.hovered());
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        74.0,
        60.0,
    );
    m.app.render();
    assert!(s.dragging(), "held");
    assert!(!s.focused(), "a click leaves no ring");
    assert_eq!(s.value(), 25.0);
    mouse(&mut m.app, PointerEventKind::Move, 250.0, 100.0);
    m.app.render();
    assert_eq!(s.value(), 100.0, "the pointer is captured");
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        250.0,
        100.0,
    );
    m.app.render();
    assert!(!s.dragging());

    m.app.key("ArrowLeft");
    assert!(s.focused(), "a key shows the ring");
    assert_eq!(s.value(), 95.0);
    m.app.move_to(5.0, 5.0);
    assert!(!s.hovered());

    m.state.off.set(true);
    settle(&mut m.app);
    assert!(s.disabled(), "from an ancestor");
    m.app.click_at(74.0, 60.0);
    assert_eq!(s.value(), 95.0);
    m.state.off.set(false);
    settle(&mut m.app);
    assert!(!s.disabled());
    m.app.assert_idle_after_settling();
}

#[test]
fn the_thumb_and_the_filled_part_follow_the_value() {
    let mut m = pair(true);
    let thumb = |app: &TestApp| {
        let id = app.find(role(Role::Slider)).expect("thumb");
        app.ui().bounds(id).expect("laid out").center()
    };
    for (value, x) in [(0.0, 28.0), (50.0, 120.0), (100.0, 212.0)] {
        m.state.value.set(value);
        settle(&mut m.app);
        assert!(
            (thumb(&m.app).x - x).abs() < 1.0,
            "{value}: {:?}",
            thumb(&m.app)
        );
        let y = thumb(&m.app).y as u32;
        let filled = |app: &TestApp, at: f32| app.pixels().rgb_at(at as u32, y)[0] == 0xd9;
        if value == 50.0 {
            assert!(filled(&m.app, 40.0), "filled before the thumb");
            assert!(!filled(&m.app, 190.0), "not after it");
        }
    }
}

#[test]
fn a_vertical_slider_fills_from_the_bottom() {
    for replaced in [false, true] {
        let mut m = mount_with(TestApp::builder().size(120.0, 220.0), move |cx: Scope| {
            let value = cx.signal(0.0);
            let control = if replaced {
                own(value, true)
            } else {
                slider(value).vertical().range(0.0, 100.0).step(5.0)
            };
            (value, column().child(row().child(control.height(150.0))))
        });
        // From y = 20 to 170: the thumb's middle travels 162 up to 28.
        let x = 30.0;
        m.app.click_at(x, 28.0);
        assert_eq!(m.state.get_untracked(), 100.0);
        m.app.click_at(x, 162.0);
        assert_eq!(m.state.get_untracked(), 0.0);
        m.app.click_at(x, 95.0);
        assert_eq!(m.state.get_untracked(), 50.0);
        m.app.key("ArrowUp");
        m.app.key("ArrowRight");
        assert_eq!(m.state.get_untracked(), 60.0);
        let id = m.app.find(role(Role::Slider)).expect("thumb");
        let at = m.app.ui().bounds(id).expect("laid out").center();
        assert!((at.y - (162.0 - 0.6 * 134.0)).abs() < 1.5, "{at:?}");
        sheet(&mut m.app, &format!("slider_vertical_{replaced}"));
    }
}

fn gallery(cx: Scope) -> ((), Element) {
    let theme = use_theme();
    let (a, b, c) = (cx.signal(35.0), cx.signal(60.0), cx.signal(75.0));
    let view = column()
        .gap(30.0)
        .padding_top(16.0)
        .color_rx(move || theme.with(|t| t.colors.text))
        .child(own(a, false).width(200.0))
        .child(
            slider(b)
                .range(0.0, 100.0)
                .marks([0.0, 50.0, 100.0])
                .bubble()
                .width(200.0),
        )
        .child(
            row().gap(40.0).child(own(c, true).height(100.0)).child(
                slider(c)
                    .vertical()
                    .range(0.0, 100.0)
                    .marks([25.0, 50.0])
                    .height(100.0),
            ),
        );
    ((), view)
}

#[test]
fn a_slider_of_the_apps_own_parts() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(260.0, 280.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            gallery,
        );
        m.theme.set(theme);
        m.app.render();
        m.app.key("Tab");
        m.app.key("ArrowRight");
        m.app.move_to(100.0, 96.0);
        sheet(&mut m.app, &format!("slider_own_{name}"));
        m.app.snapshot(&format!("slider_own_{name}"));
    }
}

#[test]
fn range_slider_parts_place_both_thumbs_fill_and_labels() {
    let mut m = mount_with(TestApp::builder().size(260.0, 100.0), |cx| {
        let from = cx.signal(0.25);
        let to = cx.signal(0.75);
        let widget = mara_widgets::range_slider(from, to)
            .width(200.0)
            .thumb_size(20.0)
            .labeled_marks([(0.1, "Low"), (0.5, "Mid"), (0.9, "High")])
            .track_view(|_| column().height(4.0).bg(Color::BLACK))
            .fill_view(|_| column().height(4.0).bg(Color::hex(ORANGE)))
            .thumb_view(|_| column().size(10.0).bg(Color::WHITE))
            .mark_view(|mark| {
                column().size(2.0).bg_rx(move || {
                    if mark.filled() {
                        Color::WHITE
                    } else {
                        Color::BLACK
                    }
                })
            })
            .bubble_view(|_| column());
        ([from, to], column().child(widget))
    });
    let knobs = m.app.find_all(role(Role::Slider));
    let center = |app: &TestApp, index: usize| {
        app.ui()
            .bounds(knobs[index])
            .expect("thumb bounds")
            .center()
            .x
    };
    assert_eq!((center(&m.app, 0), center(&m.app, 1)), (75.0, 165.0));
    let at = |app: &TestApp, x| common::pixel(app, x, 30.0);
    assert_eq!(at(&m.app, 45.0), [0, 0, 0]);
    assert_eq!(at(&m.app, 100.0), [0xd9, 0x48, 0x0f]);
    assert_eq!(at(&m.app, 120.0), [255, 255, 255]);
    assert_eq!(at(&m.app, 200.0), [0, 0, 0]);
    for label in ["Low", "Mid", "High"] {
        assert!(
            m.app
                .ui()
                .access_tree()
                .iter()
                .any(|node| node.name.as_str() == label)
        );
    }
    m.state[1].set(0.4);
    m.app.render();
    assert_eq!(at(&m.app, 120.0), [0, 0, 0]);
}
