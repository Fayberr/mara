//! Boxes with oval corners and what follows them.

use super::edges::at;
use crate::{Case, Limits, case};
use mara_ui::prelude::*;

const OVALS: &str = r#"
    <style>.b { position: absolute; box-sizing: border-box; width: 68px; height: 44px; background: #fde68a }</style>
    <div style="position: relative; width: 240px; height: 176px; background: #f8fafc">
      <div class="b" style="left: 8px; top: 8px; border-radius: 34px / 14px"></div>
      <div class="b" style="left: 88px; top: 8px; border-radius: 50%; border: 4px solid #1d4ed8"></div>
      <div class="b" style="left: 164px; top: 8px; border-radius: 12px 40px 20px 0 / 30px 10px 24px 0; border: solid; border-width: 3px 10px 6px 5px; border-color: #dc2626 #2563eb #16a34a #ca8a04"></div>
      <div class="b" style="left: 8px; top: 64px; border-radius: 50%; box-shadow: 0 4px 10px #0f172a80, 0 0 0 3px #22c55e"></div>
      <div class="b" style="left: 88px; top: 64px; border-radius: 50%; background: #e0f2fe; box-shadow: inset 0 4px 8px #0c4a6e, 3px 5px 0 #94a3b8"></div>
      <div class="b" style="left: 164px; top: 64px; border-radius: 50%; overflow: hidden; border: 3px solid #0f172a80">
        <div style="width: 40px; height: 44px; background: #e11d48"></div>
      </div>
      <div class="b" style="left: 8px; top: 120px; border-radius: 50%; border: 9px double #7c3aed"></div>
      <div class="b" style="left: 88px; top: 120px; border-radius: 50%; background: linear-gradient(90deg, #22d3ee, #a855f7); outline: 2px solid #0f172a; outline-offset: 2px"></div>
      <div style="position: absolute; left: 164px; top: 120px; width: 68px; height: 44px; background: repeating-linear-gradient(90deg, #0f172a 0 6px, #facc15 6px 12px)"></div>
      <div class="b" style="left: 170px; top: 124px; width: 56px; height: 36px; border-radius: 50%; background: #ffffff66; backdrop-filter: blur(3px)"></div>
    </div>
"#;

const BENT: &str = r#"
    <style>.b { position: absolute; box-sizing: border-box; width: 68px; height: 44px; background: #fde68a; border-radius: 16px }</style>
    <div style="position: relative; width: 240px; height: 232px; background: #f8fafc">
      <div class="b" style="left: 8px; top: 8px; corner-shape: bevel; border: 4px solid #1d4ed8"></div>
      <div class="b" style="left: 88px; top: 8px; corner-shape: scoop; border: 4px solid #1d4ed8"></div>
      <div class="b" style="left: 164px; top: 8px; corner-shape: notch; border: 4px solid #1d4ed8"></div>
      <div class="b" style="left: 8px; top: 64px; corner-shape: superellipse(0.5); box-shadow: 0 4px 10px #0f172a80, 0 0 0 3px #22c55e"></div>
      <div class="b" style="left: 88px; top: 64px; corner-shape: scoop; box-shadow: inset 0 4px 8px #0c4a6e, 3px 5px 0 #94a3b8"></div>
      <div class="b" style="left: 164px; top: 64px; corner-shape: bevel; outline: 2px solid #0f172a; outline-offset: 2px"></div>
      <div class="b" style="left: 8px; top: 120px; corner-shape: scoop; overflow: hidden; border: 3px solid #0f172a80">
        <div style="width: 40px; height: 44px; background: #e11d48"></div>
      </div>
      <div class="b" style="left: 88px; top: 120px; corner-shape: round bevel scoop notch; border: solid; border-width: 3px 10px 6px 5px; border-color: #dc2626 #2563eb #16a34a #ca8a04"></div>
      <div class="b" style="left: 164px; top: 120px; border-radius: 34px / 14px; corner-shape: superellipse(-0.6); background: linear-gradient(90deg, #22d3ee, #a855f7)"></div>
      <div class="b" style="left: 8px; top: 176px; corner-shape: bevel; border: 9px double #7c3aed"></div>
      <div class="b" style="left: 88px; top: 176px; corner-shape: squircle; border: 4px solid #1d4ed8"></div>
      <div style="position: absolute; left: 164px; top: 176px; width: 68px; height: 44px; background: linear-gradient(90deg, #0f172a 50%, #facc15 50%)"></div>
      <div class="b" style="left: 170px; top: 180px; width: 56px; height: 36px; corner-shape: bevel; background: #ffffff66; backdrop-filter: blur(3px)"></div>
    </div>
"#;

const CURVE: &str = "nearly all of the difference is the coverage of curves, which this picture is full of; behind the blurred ellipse the browser mirrors the picture at the edge where Mara reads on, and at 1.25 Mara smooths the edges of the stripes";
const LIMITS: Limits = Limits {
    off_pixels: 0.0115,
    mean: 0.95,
};

const BENT_EDGE: &str = "the shapes coincide; a pixel that a straight cut halves is covered by 0.5 in Mara, which is exact, and by 0.75 in the browser, and the picture is full of such edges";
const BENT_LIMITS: Limits = Limits {
    off_pixels: 0.0105,
    mean: 0.55,
};

pub const CASES: &[Case] = &[
    case("boxes-oval", ovals, OVALS)
        .size(240, 176)
        .loosen(LIMITS, CURVE),
    case("boxes-oval-125", ovals, OVALS)
        .size(240, 176)
        .scale(1.25)
        .loosen(LIMITS, CURVE),
    case("boxes-corner-shapes", bent, BENT)
        .size(240, 232)
        .loosen(BENT_LIMITS, BENT_EDGE),
    case("boxes-corner-shapes-125", bent, BENT)
        .size(240, 232)
        .scale(1.25)
        .loosen(BENT_LIMITS, BENT_EDGE),
    case("boxes-oval-glass", glass, "")
        .size(200, 100)
        .own("a browser has no glass that bends light at its edge"),
];

fn ovals(_: Scope) -> Element {
    let tile = |left, top| at(left, top, 68.0, 44.0).bg(Color::hex(0xfde68a));
    let ink = Color::hex(0x0f172a);
    let half = 128.0 / 255.0;
    let stripes = linear_gradient(
        90.0,
        [
            (px(0.0), ink),
            (px(6.0), ink),
            (px(6.0), Color::hex(0xfacc15)),
            (px(12.0), Color::hex(0xfacc15)),
        ],
    )
    .repeat();
    stack()
        .width(240.0)
        .height(176.0)
        .bg(Color::hex(0xf8fafc))
        .child(tile(8.0, 8.0).radius_xy((34.0, 14.0)))
        .child(tile(88.0, 8.0).ellipse().border(4.0, Color::hex(0x1d4ed8)))
        .child(
            tile(164.0, 8.0)
                .radius_xy((
                    Corners::new(12.0, 40.0, 20.0, 0.0),
                    Corners::new(30.0, 10.0, 24.0, 0.0),
                ))
                .border_width((3.0, 10.0, 6.0, 5.0))
                .border_color([0xdc2626, 0x2563eb, 0x16a34a, 0xca8a04].map(Color::hex)),
        )
        .child(tile(8.0, 64.0).ellipse().shadow([
            Shadow::new(0.0, 4.0, 10.0, ink.with_alpha(half)),
            Shadow::new(0.0, 0.0, 0.0, Color::hex(0x22c55e)).spread(3.0),
        ]))
        .child(tile(88.0, 64.0).ellipse().bg(Color::hex(0xe0f2fe)).shadow([
            Shadow::new(0.0, 4.0, 8.0, Color::hex(0x0c4a6e)).inset(),
            Shadow::new(3.0, 5.0, 0.0, Color::hex(0x94a3b8)),
        ]))
        .child(
            tile(164.0, 64.0)
                .ellipse()
                .overflow(Overflow::Hidden)
                .border(3.0, ink.with_alpha(half))
                .child(
                    row()
                        .width(40.0)
                        .height(44.0)
                        .shrink(0.0)
                        .bg(Color::hex(0xe11d48)),
                ),
        )
        .child(
            tile(8.0, 120.0)
                .ellipse()
                .border(9.0, Color::hex(0x7c3aed))
                .border_style(BorderStyle::Double),
        )
        .child(
            tile(88.0, 120.0)
                .ellipse()
                .bg(linear_gradient(
                    90.0,
                    [Color::hex(0x22d3ee), Color::hex(0xa855f7)],
                ))
                .outline_with(Outline::new(2.0, ink).offset(2.0)),
        )
        .child(tile(164.0, 120.0).bg(stripes))
        .child(
            at(170.0, 124.0, 56.0, 36.0)
                .ellipse()
                .bg(Color::WHITE.with_alpha(102.0 / 255.0))
                .backdrop_blur(3.0),
        )
}

fn bent(_: Scope) -> Element {
    let tile = |left, top, shape: CornerShape| {
        at(left, top, 68.0, 44.0)
            .bg(Color::hex(0xfde68a))
            .radius(16.0)
            .corner_shape(shape)
    };
    let (blue, ink) = (Color::hex(0x1d4ed8), Color::hex(0x0f172a));
    let half = 128.0 / 255.0;
    use CornerShape::*;
    stack()
        .width(240.0)
        .height(232.0)
        .bg(Color::hex(0xf8fafc))
        .child(tile(8.0, 8.0, Cut).border(4.0, blue))
        .child(tile(88.0, 8.0, Scoop).border(4.0, blue))
        .child(tile(164.0, 8.0, Notch).border(4.0, blue))
        .child(tile(8.0, 64.0, Superellipse(0.5)).shadow([
            Shadow::new(0.0, 4.0, 10.0, ink.with_alpha(half)),
            Shadow::new(0.0, 0.0, 0.0, Color::hex(0x22c55e)).spread(3.0),
        ]))
        .child(tile(88.0, 64.0, Scoop).shadow([
            Shadow::new(0.0, 4.0, 8.0, Color::hex(0x0c4a6e)).inset(),
            Shadow::new(3.0, 5.0, 0.0, Color::hex(0x94a3b8)),
        ]))
        .child(tile(164.0, 64.0, Cut).outline_with(Outline::new(2.0, ink).offset(2.0)))
        .child(
            tile(8.0, 120.0, Scoop)
                .overflow(Overflow::Hidden)
                .border(3.0, ink.with_alpha(half))
                .child(
                    row()
                        .width(40.0)
                        .height(44.0)
                        .shrink(0.0)
                        .bg(Color::hex(0xe11d48)),
                ),
        )
        .child(
            tile(88.0, 120.0, Round)
                .corner_shape([Round, Cut, Scoop, Notch])
                .border_width((3.0, 10.0, 6.0, 5.0))
                .border_color([0xdc2626, 0x2563eb, 0x16a34a, 0xca8a04].map(Color::hex)),
        )
        .child(
            tile(164.0, 120.0, Superellipse(-0.6))
                .radius_xy((34.0, 14.0))
                .bg(linear_gradient(
                    90.0,
                    [Color::hex(0x22d3ee), Color::hex(0xa855f7)],
                )),
        )
        .child(
            tile(8.0, 176.0, Cut)
                .border(9.0, Color::hex(0x7c3aed))
                .border_style(BorderStyle::Double),
        )
        .child(tile(88.0, 176.0, Squircle).border(4.0, blue))
        .child(at(164.0, 176.0, 68.0, 44.0).bg(linear_gradient(
            90.0,
            [(0.5, ink), (0.5, Color::hex(0xfacc15))],
        )))
        .child(
            tile(170.0, 180.0, Cut)
                .width(56.0)
                .height(36.0)
                .bg(Color::WHITE.with_alpha(102.0 / 255.0))
                .backdrop_blur(3.0),
        )
}

fn glass(_: Scope) -> Element {
    let colors = [0x0f172a, 0x2563eb, 0xf97316, 0xf8fafc];
    let lens = Glass {
        refraction: 14.0,
        thickness: 16.0,
        dispersion: 0.0,
        rim_light: 0.6,
        noise: 0.0,
    };
    stack()
        .width(200.0)
        .height(100.0)
        .bg(BgLayer::new(linear_gradient(
            45.0,
            [
                (0.0, Color::hex(colors[0])),
                (0.5, Color::hex(colors[0])),
                (0.5, Color::hex(colors[3])),
                (1.0, Color::hex(colors[3])),
            ],
        ))
        .size(20.0, 20.0)
        .place(0.0, 0.0)
        .repeat(Repeat::Tile))
        .child(at(10.0, 14.0, 120.0, 72.0).ellipse().glass(lens))
        .child(
            at(142.0, 10.0, 48.0, 80.0)
                .radius_xy((24.0, 12.0))
                .glass(lens),
        )
}
