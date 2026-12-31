//! Outlines, border styles, border fills and frames.

use crate::{Case, Limits, case};
use mara_ui::prelude::*;

pub(super) const EDGE: &str = "Mara and Skia compute the coverage of curved edges slightly differently; the outlines match at 8x";
/// For pictures that are mostly thin curves.
pub(super) const CURVES: Limits = Limits {
    off_pixels: 0.0028,
    mean: 0.3,
};

const OUTLINES: &str = r#"
    <style>.b { position: absolute; box-sizing: border-box; width: 44px; height: 36px; background: #fde68a }</style>
    <div style="position: relative; width: 240px; height: 140px; background: #f8fafc">
      <div class="b" style="left: 16px; top: 18px; outline: 2px solid #2563eb; outline-offset: 3px"></div>
      <div class="b" style="left: 96px; top: 18px; border-radius: 10px; border: 2px solid #92400e; outline: 3px solid #2563eb; outline-offset: 6px"></div>
      <div class="b" style="left: 176px; top: 18px; border-radius: 999px; outline: 2px solid #dc2626"></div>
      <div class="b" style="left: 16px; top: 86px; border-radius: 12px; outline: 2px solid #111827; outline-offset: -6px"></div>
      <div class="b" style="left: 96px; top: 86px; border-radius: 4px 20px; outline: 6px double #16a34a; outline-offset: 4px"></div>
      <div class="b" style="left: 176px; top: 86px; outline: 3px dashed #7c3aed; outline-offset: 5px"></div>
    </div>
"#;

pub const CASES: &[Case] = &[
    case("borders-outline", outlines, OUTLINES)
        .size(240, 140)
        .loosen(CURVES, EDGE),
    case("borders-outline-125", outlines, OUTLINES)
        .size(240, 140)
        .scale(1.25)
        .loosen(CURVES, EDGE),
];

pub(super) fn at(left: f32, top: f32, width: f32, height: f32) -> Element {
    row()
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
}

fn outlines(_: Scope) -> Element {
    let tile = |left, top| at(left, top, 44.0, 36.0).bg(Color::hex(0xfde68a));
    let blue = Color::hex(0x2563eb);
    stack()
        .width(240.0)
        .height(140.0)
        .bg(Color::hex(0xf8fafc))
        .child(tile(16.0, 18.0).outline(Outline::new(2.0, blue).offset(3.0)))
        .child(
            tile(96.0, 18.0)
                .radius(10.0)
                .border(2.0, Color::hex(0x92400e))
                .outline(Outline::new(3.0, blue).offset(6.0)),
        )
        .child(
            tile(176.0, 18.0)
                .rounded_full()
                .outline((2.0, Color::hex(0xdc2626))),
        )
        .child(
            tile(16.0, 86.0)
                .radius(12.0)
                .outline(Outline::new(2.0, Color::hex(0x111827)).offset(-6.0)),
        )
        .child(
            tile(96.0, 86.0)
                .radius(Corners::new(4.0, 20.0, 4.0, 20.0))
                .outline(
                    Outline::new(6.0, Color::hex(0x16a34a))
                        .offset(4.0)
                        .style(BorderStyle::Double),
                ),
        )
        .child(
            tile(176.0, 86.0).outline(
                Outline::new(3.0, Color::hex(0x7c3aed))
                    .offset(5.0)
                    .style(BorderStyle::Dashed),
            ),
        )
}
