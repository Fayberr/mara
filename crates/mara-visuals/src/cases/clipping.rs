use crate::{Case, Limits, case, image::Picture, reference};
use mara_ui::prelude::*;

const EDGE: &str = "Mara and Skia compute the coverage of curved edges slightly differently; the outlines match at 8x";

pub const CASES: &[Case] = &[
    case(
        "clipping-box",
        to_box,
        r#"
        <style>.c { position: absolute; overflow: hidden; background: #e2e8f0 } .c div { position: absolute }</style>
        <div style="position: relative; width: 240px; height: 160px">
          <div class="c" style="left: 16px; top: 18px; width: 90px; height: 60px">
            <div style="left: -20px; top: -10px; width: 60px; height: 40px; background: #dc2626"></div>
            <div style="left: 60px; top: 30px; width: 60px; height: 60px; border-radius: 30px; background: #2563eb"></div>
          </div>
          <div class="c" style="left: 124px; top: 18px; width: 100px; height: 60px; border: 6px solid #111827">
            <div style="left: -12px; top: 24px; width: 130px; height: 40px; background: #16a34a; transform: rotate(-14deg)"></div>
          </div>
          <div class="c" style="left: 16px; top: 94px; width: 208px; height: 50px">
            <div style="left: 6px; top: -12px; width: 400px; font-size: 44px; line-height: 66px; white-space: nowrap">Cut letters gjpq</div>
          </div>
        </div>
    "#,
    )
    .text(),
    case(
        "clipping-round",
        to_round,
        r#"
        <style>.c { position: absolute; overflow: hidden; background: #1e293b } .c div { position: absolute }</style>
        <div style="position: relative; width: 192px; height: 128px">
          <div class="c" style="left: 10px; top: 10px; width: 80px; height: 80px; border-radius: 40px">
            <div style="left: 0; top: 0; width: 40px; height: 80px; background: #f59e0b"></div>
            <div style="left: 0; top: 50px; width: 80px; height: 30px; background: #38bdf8"></div>
          </div>
          <div class="c" style="left: 100px; top: 10px; width: 82px; height: 108px; border-radius: 34px 4px 20px 0; border: 5px solid #be123c">
            <div style="left: -4px; top: -4px; width: 90px; height: 50px; background: #a7f3d0"></div>
            <div style="left: 30px; top: 70px; width: 90px; height: 50px; background: #fde047"></div>
          </div>
          <div class="c" style="left: 10px; top: 96px; width: 80px; height: 26px; border-radius: 13px">
            <div style="left: -6px; top: -6px; width: 46px; height: 46px; background: #fff"></div>
          </div>
        </div>
    "#,
    )
    .size(192, 128)
    .scale(1.25)
    .loosen(
        Limits {
            off_pixels: 0.0034,
            mean: 0.23,
        },
        EDGE,
    ),
    case(
        "clipping-fade-mask",
        fade_mask,
        r#"
        <style>.m { position: absolute; width: 104px; height: 64px;
          background: repeating-linear-gradient(0deg, #1d4ed8 0 8px, #f97316 8px 16px) }</style>
        <div style="position: relative; width: 240px; height: 160px">
          <div class="m" style="left: 10px; top: 10px; mask-image: linear-gradient(90deg, #000, #0000)"></div>
          <div class="m" style="left: 126px; top: 10px; mask-image: linear-gradient(180deg, #0000, #000 30%, #000 70%, #0000)"></div>
          <div class="m" style="left: 10px; top: 86px; border-radius: 22px; mask-image: radial-gradient(circle farthest-corner at center, #000 30%, #0000)"></div>
          <div style="position: absolute; left: 126px; top: 86px; width: 104px; font-size: 16px; line-height: 21px; mask-image: linear-gradient(180deg, #000 40%, #0000)">The end of this long text fades away line by line as it goes.</div>
        </div>
    "#,
    )
    .text(),
    case(
        "clipping-picture-mask",
        picture_mask,
        r#"
        <style>.m { position: absolute; mask-image: url(assets/clipping-mask.png); mask-size: cover; mask-position: center }</style>
        <div style="position: relative; width: 240px; height: 140px">
          <div class="m" style="left: 10px; top: 10px; width: 100px; height: 100px; background: linear-gradient(90deg, #7c3aed, #06b6d4)"></div>
          <div class="m" style="left: 124px; top: 20px; width: 104px; height: 70px; background: #15803d">
            <div style="position: absolute; left: 0; top: 30px; width: 104px; height: 14px; background: #fde047"></div>
          </div>
        </div>
    "#,
    )
    .size(240, 140),
];

pub const FLAWS: &[Case] = &[];

fn at(left: f32, top: f32, width: f32, height: f32) -> Element {
    row()
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
}

fn frame(left: f32, top: f32, width: f32, height: f32) -> Element {
    stack()
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
        .overflow(Overflow::Hidden)
}

fn to_box(_: Scope) -> Element {
    stack()
        .width(240.0)
        .height(160.0)
        .child(
            frame(16.0, 18.0, 90.0, 60.0)
                .bg(Color::hex(0xe2e8f0))
                .child(at(-20.0, -10.0, 60.0, 40.0).bg(Color::hex(0xdc2626)))
                .child(
                    at(60.0, 30.0, 60.0, 60.0)
                        .radius(30.0)
                        .bg(Color::hex(0x2563eb)),
                ),
        )
        .child(
            frame(124.0, 18.0, 100.0, 60.0)
                .bg(Color::hex(0xe2e8f0))
                .border(6.0, Color::hex(0x111827))
                .child(
                    at(-12.0, 24.0, 130.0, 40.0)
                        .bg(Color::hex(0x16a34a))
                        .rotate(-14.0),
                ),
        )
        .child(
            frame(16.0, 94.0, 208.0, 50.0)
                .bg(Color::hex(0xe2e8f0))
                .child(
                    text("Cut letters gjpq")
                        .absolute()
                        .left(6.0)
                        .top(-12.0)
                        .width(400.0)
                        .text_wrap(false)
                        .font_size(44.0)
                        .line_height(LineHeight::Px(66.0)),
                ),
        )
}

fn to_round(_: Scope) -> Element {
    let dark = Color::hex(0x1e293b);
    stack()
        .width(192.0)
        .height(128.0)
        .child(
            frame(10.0, 10.0, 80.0, 80.0)
                .radius(40.0)
                .bg(dark)
                .child(at(0.0, 0.0, 40.0, 80.0).bg(Color::hex(0xf59e0b)))
                .child(at(0.0, 50.0, 80.0, 30.0).bg(Color::hex(0x38bdf8))),
        )
        .child(
            frame(100.0, 10.0, 82.0, 108.0)
                .radius(Corners::new(34.0, 4.0, 20.0, 0.0))
                .border(5.0, Color::hex(0xbe123c))
                .bg(dark)
                .child(at(-4.0, -4.0, 90.0, 50.0).bg(Color::hex(0xa7f3d0)))
                .child(at(30.0, 70.0, 90.0, 50.0).bg(Color::hex(0xfde047))),
        )
        .child(
            frame(10.0, 96.0, 80.0, 26.0)
                .radius(13.0)
                .bg(dark)
                .child(at(-6.0, -6.0, 46.0, 46.0).bg(Color::WHITE)),
        )
}

/// Horizontal stripes built from boxes, as there is no repeating gradient.
fn stripes(left: f32, top: f32) -> Element {
    stack()
        .absolute()
        .left(left)
        .top(top)
        .width(104.0)
        .height(64.0)
        .overflow(Overflow::Hidden)
        .children((0..8).map(|i| {
            at(0.0, 64.0 - 8.0 * (i + 1) as f32, 104.0, 8.0).bg(Color::hex(if i % 2 == 0 {
                0x1d4ed8
            } else {
                0xf97316
            }))
        }))
}

fn fade_mask(_: Scope) -> Element {
    let ink = Color::BLACK;
    let none = Color::TRANSPARENT;
    stack()
        .width(240.0)
        .height(160.0)
        .child(stripes(10.0, 10.0).mask(linear_gradient(90.0, [ink, none])))
        .child(stripes(126.0, 10.0).mask(linear_gradient(
            180.0,
            [(0.0, none), (0.3, ink), (0.7, ink), (1.0, none)],
        )))
        .child(
            stripes(10.0, 86.0)
                .radius(22.0)
                .mask(radial_gradient([(0.3, ink), (1.0, none)])),
        )
        .child(
            text("The end of this long text fades away line by line as it goes.")
                .absolute()
                .left(126.0)
                .top(86.0)
                .width(104.0)
                .font_size(16.0)
                .line_height(LineHeight::Px(21.0))
                .mask(linear_gradient(180.0, [(0.4, ink), (1.0, none)])),
        )
}

fn picture_mask(_: Scope) -> Element {
    let mask = Picture::load(&reference::root().join("assets/clipping-mask.png"))
        .unwrap_or_else(|error| panic!("mask: {error}"));
    let mask = Image::new(ImageId(4), mask.size, 0, mask.pixels);
    stack()
        .width(240.0)
        .height(140.0)
        .child(
            at(10.0, 10.0, 100.0, 100.0)
                .bg(linear_gradient(
                    90.0,
                    [Color::hex(0x7c3aed), Color::hex(0x06b6d4)],
                ))
                .mask(mask.clone()),
        )
        .child(
            stack()
                .absolute()
                .left(124.0)
                .top(20.0)
                .width(104.0)
                .height(70.0)
                .bg(Color::hex(0x15803d))
                .mask(mask)
                .child(at(0.0, 30.0, 104.0, 14.0).bg(Color::hex(0xfde047))),
        )
}
