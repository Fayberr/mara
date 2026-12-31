//! Scrolling under borders, round corners and clips: the picture kept from the
//! frame before, with its pixels moved and the rest repainted, equals a fresh
//! full paint byte for byte.

mod common;

use common::*;
use mara_cpu::{CpuRenderer, Damage, Target, shift};
use mara_scene::host::WindowContent;
use mara_scene::{DamageTracker, Update};
use mara_types::{
    Modifiers, Point, PointerEvent, PointerEventKind, PointerId, PointerType, WheelDelta,
    WindowEvent,
};
use mara_ui::{
    Color, Element, Interactive, Overflow, Position, ScrollExt, Size, Styled, UiConfig, column,
    row, text,
};

const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

/// What surrounds the scrolled rows.
#[derive(Clone, Copy, Debug, Default)]
struct Look {
    dark: bool,
    border: f32,
    radius: f32,
    circle: bool,
    /// A translucent background of the area itself.
    see_through: bool,
    /// A part of each row held against sideways scrolling, above the rest.
    held: bool,
    /// An element lying over a corner of the area.
    covered: bool,
    /// Sections with a header that is held, ended by a foot that is held too.
    sticky: bool,
    /// The first cell of each row is held at the left edge.
    pinned: bool,
    /// A taller area than usual.
    tall: bool,
}

impl Look {
    fn height(self) -> f32 {
        match self {
            Look { circle: true, .. } => 260.0,
            Look { tall: true, .. } => 320.0,
            _ => 200.0,
        }
    }
}

fn colors(look: Look) -> [Color; 5] {
    let hex = |light, dark| Color::hex(if look.dark { dark } else { light });
    [
        hex(0xf4f4f5, 0x101014), // window
        hex(0xffffff, 0x1c1c22), // area
        hex(0xf0f0f3, 0x24242c), // every other row
        hex(0x8888a0, 0x66667a), // border
        hex(0x18181b, 0xf4f4f5), // text
    ]
}

fn view(cx: mara_reactive::Scope, look: Look) -> Element {
    let [window, area, stripe, edge, ink] = colors(look);
    let scroll = cx.scroll_handle();
    let across = cx.memo(move || scroll.info().offset.x);
    let mut list = column()
        .width(260.0)
        .height(look.height())
        .overflow(Overflow::Scroll)
        .scroll_handle(scroll)
        .color(ink)
        .test_id("area")
        .bg(if look.see_through {
            area.with_alpha(0.5)
        } else {
            area
        });
    if look.border > 0.0 {
        list = list.border(look.border, edge);
    }
    if look.radius > 0.0 {
        list = list.radius(look.radius);
    }
    if look.circle {
        list = list.radius(130.0);
    }
    for n in 0..60 {
        let mut line = row().height(24.0).shrink(0.0).width(420.0).gap(8.0);
        if n % 2 == 1 {
            line = line.bg(stripe);
        }
        if look.pinned {
            line = line.child(
                row()
                    .width(50.0)
                    .shrink(0.0)
                    .sticky_left(0.0)
                    .bg(area)
                    .child(text(format!("pin {n}"))),
            );
        }
        if look.held {
            line = line.child(
                row()
                    .width(90.0)
                    .shrink(0.0)
                    .z_index(1)
                    .bg(area)
                    .translate_rx(move || (across.get(), 0.0))
                    .child(text(format!("held {n}"))),
            );
        }
        let line = line
            .child(text(format!("row {n} of the list")))
            .child(text(format!("{}", n * 7919 % 1000)))
            .child(text("further to the right"));
        if !look.sticky {
            list = list.child(line);
            continue;
        }
        let title = |top: bool| {
            let title = row()
                .height(20.0)
                .shrink(0.0)
                .width(420.0)
                .bg(edge)
                .child(text(format!("section {}", n / 15)));
            if top {
                title.sticky_top(0.0).sticky_left(0.0)
            } else {
                title.sticky_bottom(0.0)
            }
        };
        if n % 15 == 0 {
            let mut section = column().shrink(0.0).child(title(true)).child(line);
            for m in n + 1..n + 15 {
                section = section.child(
                    row()
                        .height(24.0)
                        .shrink(0.0)
                        .width(420.0)
                        .child(text(format!("entry {m} of section {}", n / 15))),
                );
            }
            list = list.child(section.child(title(false)));
        }
    }
    let mut frame = column()
        .width(320.0)
        .height(look.height() + 100.0)
        .padding(20.0)
        .bg(window)
        .child(list);
    if look.covered {
        frame = frame.child(
            column()
                .position(Position::Absolute)
                .top(10.0)
                .left(200.0)
                .width(100.0)
                .height(60.0)
                .radius(8.0)
                .bg(edge.with_alpha(0.8))
                .child(text("on top")),
        );
    }
    frame
}

/// A window that keeps its last picture, as the presenter does.
struct Screen {
    harness: Harness,
    tracker: DamageTracker,
    renderer: CpuRenderer,
    pixels: Vec<u32>,
}

impl Screen {
    fn new(look: Look, scale: f32) -> Self {
        let harness = Harness::with(
            move |cx| view(cx, look),
            UiConfig {
                size: Size::new(320.0, look.height() + 100.0),
                scale,
                ..UiConfig::default()
            },
        );
        let mut screen = Self {
            harness,
            tracker: DamageTracker::new(),
            renderer: CpuRenderer::new(),
            pixels: Vec::new(),
        };
        screen.check("first");
        screen
    }

    fn check(&mut self, what: &str) -> Update {
        let now = self.harness.now();
        let frame = self.harness.ui.frame(now);
        let (w, h) = frame.scene.size;
        self.pixels.resize(w as usize * h as usize, 0);
        let update = self.tracker.update_scrolling(frame.scene);
        let mut target = Target::new(&mut self.pixels, w, h);
        if let Some(moved) = update.moved {
            assert!(shift(&mut target, &moved), "{what}: bad move {moved:?}");
        }
        self.renderer
            .render(frame.scene, &update.damage, frame.glyphs, &mut target);
        let mut full = vec![0; self.pixels.len()];
        CpuRenderer::new().render(
            frame.scene,
            &Damage::Full,
            frame.glyphs,
            &mut Target::new(&mut full, w, h),
        );
        if let Some(at) = self.pixels.iter().zip(&full).position(|(a, b)| a != b) {
            panic!(
                "{what}: ({}, {}) is {:08x}, a full paint gives {:08x}\n{update:?}",
                at % w as usize,
                at / w as usize,
                self.pixels[at],
                full[at]
            );
        }
        update
    }

    /// Positive scrolls towards the end.
    fn scroll(&mut self, x: f32, y: f32, what: &str) -> Update {
        self.harness
            .ui
            .handle(WindowEvent::Pointer(PointerEvent::new(
                PointerId::MOUSE,
                PointerEventKind::Wheel(WheelDelta::Pixels(-x, -y)),
                PointerType::Mouse,
                Point::new(150.0, 120.0),
                Modifiers::NONE,
            )));
        self.check(what)
    }

    /// Scrolls down, up and sideways; how many of the steps copied pixels.
    fn run(&mut self, name: &str) -> (u32, u32) {
        let steps: [(f32, f32); 14] = [
            (0.0, 96.0),
            (0.0, 24.0),
            (0.0, 24.0),
            (0.0, 7.0),
            (0.0, 1.0),
            (0.0, -24.0),
            (0.0, -7.0),
            (0.0, 61.0),
            (48.0, 0.0),
            (16.0, 0.0),
            (-24.0, 0.0),
            (-3.0, 0.0),
            (0.0, 24.0),
            (0.0, -48.0),
        ];
        let mut copied = 0;
        for (n, (x, y)) in steps.into_iter().enumerate() {
            let update = self.scroll(x, y, &format!("{name}, step {n}"));
            assert!(!update.is_none(), "{name}, step {n}: nothing scrolled");
            copied += u32::from(update.moved.is_some());
        }
        (copied, steps.len() as u32)
    }
}

/// Runs every scale and theme; at least `least` of the steps must be copies.
fn check(name: &str, look: Look, least: u32) {
    for dark in [false, true] {
        for scale in SCALES {
            let label = format!("{name}, scale {scale}, dark {dark}");
            let (copied, steps) = Screen::new(Look { dark, ..look }, scale).run(&label);
            println!("{label}: {copied} of {steps} steps copied");
            assert!(copied >= least, "{label}: only {copied} of {steps} copied");
        }
    }
}

#[test]
fn under_a_border() {
    let look = Look {
        border: 1.0,
        ..Look::default()
    };
    check("border", look, 13);
    check(
        "thick border",
        Look {
            border: 5.0,
            ..look
        },
        13,
    );
}

#[test]
fn under_round_corners() {
    for radius in [8.0, 24.0] {
        let look = Look {
            radius,
            ..Look::default()
        };
        check(&format!("radius {radius}"), look, 12);
        check(
            &format!("radius {radius} with border"),
            Look {
                border: 1.0,
                ..look
            },
            12,
        );
    }
}

#[test]
fn under_a_circle() {
    let look = Look {
        circle: true,
        ..Look::default()
    };
    check("circle", look, 0);
    check(
        "circle with border",
        Look {
            border: 2.0,
            ..look
        },
        0,
    );
}

#[test]
fn with_held_parts_above_the_rows() {
    let look = Look {
        held: true,
        border: 1.0,
        radius: 8.0,
        ..Look::default()
    };
    // Vertical steps move the held parts too; sideways they stay.
    check("held", look, 8);
}

#[test]
fn with_an_element_on_top() {
    let look = Look {
        covered: true,
        border: 1.0,
        radius: 8.0,
        ..Look::default()
    };
    check("covered", look, 10);
}

#[test]
fn over_a_half_transparent_background() {
    let look = Look {
        see_through: true,
        border: 1.0,
        radius: 8.0,
        ..Look::default()
    };
    check("see-through", look, 0);
}

#[test]
fn an_overlapping_translucent_border_is_still_right() {
    let look = Look {
        see_through: true,
        covered: true,
        held: true,
        radius: 24.0,
        border: 3.0,
        ..Look::default()
    };
    check("everything", look, 0);
}

#[test]
fn around_sticky_elements() {
    // Two bars of text are held in these, and the damage tracker allows every
    // glyph four font sizes around it: in an area of 200 repainting is as cheap.
    let look = Look {
        border: 1.0,
        sticky: true,
        tall: true,
        ..Look::default()
    };
    check("sticky sections", look, 14);
    check(
        "sticky sections, round corners",
        Look {
            radius: 16.0,
            see_through: true,
            ..look
        },
        14,
    );
    check(
        "a pinned column",
        Look {
            border: 1.0,
            pinned: true,
            tall: true,
            ..Look::default()
        },
        14,
    );
}
