//! Drawings of a `canvas` as pictures, and how they compare.

#![allow(dead_code, reason = "each test binary uses a different part")]

use mara_reactive::Scope;
use mara_testing::{Pixels, TestApp};
use mara_ui::prelude::*;
use std::rc::Rc;

pub const SCALES: [f32; 3] = [1.0, 1.25, 2.0];
pub const INK: Color = Color::hex(0x1e293b);
pub const RED: Color = Color::hex(0xdc2626);

pub type Draw = Rc<dyn Fn(&mut Painter)>;

pub fn sheet(draw: &Draw, w: f32, h: f32) -> Element {
    let draw = draw.clone();
    canvas(move |p, _| draw(p)).width(w).height(h)
}

pub fn picture(scale: f32, view: impl FnOnce(Scope) -> Element + 'static) -> Pixels {
    let mut app = TestApp::builder()
        .size(240.0, 160.0)
        .scale(scale)
        .build(view);
    app.render().clone()
}

/// The largest difference of a channel and how many pixels are more than `level` off.
pub fn difference(a: &Pixels, b: &Pixels, level: u8) -> (u8, usize) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let (mut largest, mut count) = (0, 0);
    for y in 0..a.height {
        for x in 0..a.width {
            let (p, q) = (a.rgb_at(x, y), b.rgb_at(x, y));
            let off = (0..3).map(|i| p[i].abs_diff(q[i])).max().unwrap_or(0);
            largest = largest.max(off);
            count += usize::from(off > level);
        }
    }
    (largest, count)
}

pub fn assert_same(what: &str, a: &Pixels, b: &Pixels) {
    let (largest, _) = difference(a, b, 0);
    assert_eq!(largest, 0, "{what}");
    assert!(colors(a) > 8, "{what}: something is drawn");
}

pub fn colors(a: &Pixels) -> usize {
    let mut seen = std::collections::HashSet::new();
    for y in 0..a.height {
        for x in 0..a.width {
            seen.insert(a.rgb_at(x, y));
        }
    }
    seen.len()
}
