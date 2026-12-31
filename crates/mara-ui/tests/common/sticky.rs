//! What the sticky tests share: three colored sections and how to ask where
//! things are.

#![allow(dead_code, reason = "each test binary uses a different part")]

use mara_reactive::Scope;
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

pub const RED: u32 = 0xd12f2f;
pub const GREEN: u32 = 0x2f9e44;
pub const BLUE: u32 = 0x1c5fd1;
pub const HEADERS: [u32; 3] = [RED, GREEN, BLUE];
pub const EDGE: u32 = 0x555566;

pub fn rgb(hex: u32) -> [u8; 3] {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

pub fn bounds(app: &TestApp, id: &str) -> Rect {
    let node = app
        .find(test_id(id))
        .unwrap_or_else(|| panic!("no {id}\n{}", app.tree()));
    app.ui().bounds(node).expect("bounds")
}

pub fn scroll_to(app: &mut TestApp, id: &str, x: f32, y: f32) {
    let node = app.find(test_id(id)).expect("scroll area");
    app.ui_mut().set_scroll_offset(node, Point::new(x, y));
    app.settle();
}

pub fn close(a: f32, b: f32, scale: f32) -> bool {
    // Whole device pixels, so a box may sit up to one of them off.
    (a - b).abs() <= 1.01 / scale
}

/// Three sections of a 30 high header and ten 20 high rows, in a 200 by 200
/// area with a border of 2.
pub fn sections(clicks: Rc<RefCell<Vec<String>>>) -> impl Fn(Scope) -> Element {
    move |_| {
        let mut area = column()
            .width(200.0)
            .height(200.0)
            .overflow(Overflow::Scroll)
            .scrollbar(false)
            .border(2.0, Color::hex(EDGE))
            .test_id("area");
        for (s, color) in HEADERS.into_iter().enumerate() {
            let log = clicks.clone();
            let mut section = column().shrink(0.0).test_id(format!("s{s}")).child(
                row()
                    .height(30.0)
                    .shrink(0.0)
                    .sticky_top(0.0)
                    .bg(Color::hex(color))
                    .hover(|h| h.bg(Color::BLACK))
                    .test_id(format!("h{s}"))
                    .role(Role::Button)
                    .on_click(move || log.borrow_mut().push(format!("h{s}"))),
            );
            for n in 0..10 {
                let log = clicks.clone();
                section = section.child(
                    row()
                        .height(20.0)
                        .shrink(0.0)
                        .test_id(format!("r{s}-{n}"))
                        .on_click(move || log.borrow_mut().push(format!("r{s}-{n}")))
                        .child(text(format!("row {n}"))),
                );
            }
            area = area.child(section);
        }
        column().child(area)
    }
}

pub fn three(scale: f32) -> (TestApp, Rc<RefCell<Vec<String>>>) {
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let app = TestApp::builder()
        .size(240.0, 240.0)
        .scale(scale)
        .build(sections(clicks.clone()));
    (app, clicks)
}

/// The color just inside the top border.
pub fn top_pixel(app: &mut TestApp, scale: f32) -> [u8; 3] {
    let inside = (2.0_f32 * scale).floor().max(1.0) as u32;
    app.render().rgb_at((100.0 * scale) as u32, inside)
}
