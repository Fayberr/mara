use crate::{Case, Limits, case, image::Picture, reference};
use mara_ui::prelude::*;

pub(super) const RIM_BLEED: &str = "Chromium bleeds parent background color into rounded and clipped child edges (up to 55-89/255); Mara groups rim pixels so edges mix straight to the canvas";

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
            off_pixels: 0.0065,
            mean: 0.30,
        },
        RIM_BLEED,
    ),
    case(
        "clipping-round-shadow",
        round_shadow,
        r#"
        <style>.c { box-sizing: border-box; width: 64px; height: 56px; overflow: hidden; display: flex; flex-direction: column; background: #fff }
          .c div { flex: 1 }</style>
        <div style="display: flex; gap: 16px; padding: 12px">
          <div class="c" style="border: 2px solid #94a3b8; border-radius: 16px; box-shadow: 0 2px 6px rgba(0,0,0,0.6)"><div style="background: #fff"></div><div style="background: #fde047"></div></div>
          <div class="c" style="border: 4px solid #1e3a8a; border-radius: 20px; box-shadow: 0 3px 0 rgba(0,0,0,0.5)"><div style="background: #fff"></div><div style="background: #a7f3d0"></div></div>
        </div>
    "#,
    )
    .size(168, 84)
    .scale(1.25)
    // Against 32x32 samples of the second card Mara is 3 levels off at most, Chromium 86.
    .loosen(
        Limits {
            off_pixels: 0.0030,
            mean: 0.44,
        },
        RIM_BLEED,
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
    case(
        "clipping-shapes",
        shapes_light,
        r#"
        <style>.b { position: absolute }</style>
        <div style="position: relative; width: 240px; height: 160px; background: #fff">
          <div class="b" style="left: 10px; top: 10px; width: 70px; height: 70px; background: #1e293b; border: 4px solid #f8fafc; clip-path: circle(30px at 50% 50%)">
            <div class="b" style="left: 0; top: 0; width: 31px; height: 62px; background: #dc2626"></div>
            <div class="b" style="left: 0; top: 40px; width: 62px; height: 22px; background: #f59e0b"></div>
          </div>
          <div class="b" style="left: 90px; top: 10px; width: 80px; height: 60px; background: linear-gradient(90deg, #7c3aed, #06b6d4); clip-path: ellipse(36px 24px at 50% 50%)">
            <div class="b" style="left: 0; top: 24px; width: 80px; height: 12px; background: #fff"></div>
          </div>
          <div class="b" style="left: 180px; top: 10px; width: 50px; height: 70px; background: #0f766e; clip-path: inset(6px 4px 10px 8px round 12px)">
            <div class="b" style="left: 0; top: 28px; width: 50px; height: 18px; background: #fde047"></div>
          </div>
          <div class="b" style="left: 10px; top: 90px; width: 100px; height: 60px; background: #be123c; clip-path: polygon(50% 0%, 100% 38%, 82% 100%, 18% 100%, 0% 38%)">
            <div class="b" style="left: 0; top: 24px; width: 100px; height: 14px; background: #fde047"></div>
          </div>
          <div class="b" style="left: 125px; top: 90px; width: 105px; height: 60px; background: #1d4ed8; clip-path: circle(45% at 50% 50%)">
            <div class="b" style="left: 8px; top: 16px; color: #fff; font-size: 22px; line-height: 28px; white-space: nowrap">Clipped!</div>
          </div>
        </div>
    "#,
    )
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0050,
            mean: 0.30,
        },
        RIM_BLEED,
    ),
    case(
        "clipping-shapes-dark",
        shapes_dark,
        r#"
        <style>.b { position: absolute }</style>
        <div style="position: relative; width: 240px; height: 160px; background: #0f172a">
          <div class="b" style="left: 12px; top: 12px; width: 64px; height: 64px; background: linear-gradient(135deg, #38bdf8, #a855f7); clip-path: circle(50% at 50% 50%)"></div>
          <div class="b" style="left: 88px; top: 12px; width: 72px; height: 64px; background: #1e293b; clip-path: inset(6px round 14px)">
            <div class="b" style="left: 0; top: 0; width: 72px; height: 28px; background: #22c55e"></div>
          </div>
          <div class="b" style="left: 170px; top: 12px; width: 58px; height: 64px; background: #f97316; clip-path: polygon(0% 0%, 82% 0%, 100% 50%, 82% 100%, 0% 100%, 18% 50%)"></div>
          <div class="b" style="left: 12px; top: 88px; width: 80px; height: 60px; background: #e2e8f0"></div>
          <div class="b" style="left: 12px; top: 88px; width: 80px; height: 60px; background: #3b82f6; clip-path: path(evenodd, 'M0 0 H80 V60 H0 Z M20 15 H60 V45 H20 Z')"></div>
          <div class="b" style="left: 108px; top: 88px; width: 120px; height: 60px; background: #334155; clip-path: inset(4px 0px round 12px)">
            <div class="b" style="left: 12px; top: 18px; color: #f8fafc; font-size: 18px; line-height: 24px; white-space: nowrap">Dark 1.25x</div>
          </div>
        </div>
    "#,
    )
    .scale(1.25)
    .text(),
    case(
        "clipping-hole",
        holes,
        r#"
        <style>.b { position: absolute }</style>
        <div style="position: relative; width: 240px; height: 120px; background: #fff">
          <div class="b" style="left: 16px; top: 16px; width: 96px; height: 88px; background: #e2e8f0">
            <div class="b" style="left: 0; top: 34px; width: 96px; height: 20px; background: #f59e0b"></div>
          </div>
          <div class="b" style="left: 16px; top: 16px; width: 96px; height: 88px; background: #0f172a; clip-path: path(evenodd, 'M0 0 H96 V88 H0 Z M22 20 H74 V68 H22 Z')"></div>
          <div class="b" style="left: 128px; top: 16px; width: 96px; height: 88px; background: #e2e8f0">
            <div class="b" style="left: 38px; top: 0; width: 20px; height: 88px; background: #10b981"></div>
          </div>
          <div class="b" style="left: 128px; top: 16px; width: 96px; height: 88px; background: #2563eb; clip-path: path('M0 0 H96 V88 H0 Z M22 20 V68 H74 V20 Z')"></div>
        </div>
    "#,
    )
    .size(240, 120),
    case(
        "clipping-outside",
        outside_box,
        r#"
        <style>.b { position: absolute }</style>
        <div style="position: relative; width: 240px; height: 120px; background: #fff">
          <div class="b" style="left: 32px; top: 28px; width: 64px; height: 64px; background: #1e293b; clip-path: inset(-12px)">
            <div class="b" style="left: -18px; top: 12px; width: 100px; height: 40px; background: #dc2626"></div>
          </div>
          <div class="b" style="left: 138px; top: 28px; width: 64px; height: 64px; background: #2563eb; clip-path: inset(-10px round 18px)">
            <div class="b" style="left: -16px; top: -16px; width: 96px; height: 44px; background: #fde047"></div>
          </div>
        </div>
    "#,
    )
    .size(240, 120),
    case(
        "clipping-compose",
        compose,
        r#"
        <style>.b { position: absolute }</style>
        <div style="position: relative; width: 240px; height: 140px; background: #fff">
          <div class="b" style="left: 12px; top: 12px; width: 64px; height: 64px; clip-path: circle(50% at 50% 50%)">
            <div class="b" style="left: 0; top: 0; width: 64px; height: 64px; background: #2563eb; clip-path: polygon(50% 0%, 100% 50%, 50% 100%, 0% 50%)"></div>
          </div>
          <div class="b" style="left: 88px; top: 34px; width: 64px; height: 20px; background: #f59e0b"></div>
          <div class="b" style="left: 88px; top: 12px; width: 64px; height: 64px; background: #0f766e; opacity: 0.6; clip-path: circle(50% at 50% 50%)"></div>
          <div class="b" style="left: 164px; top: 12px; width: 64px; height: 64px; background: #be123c; transform: rotate(18deg); clip-path: inset(6px round 10px)">
            <div class="b" style="left: 0; top: 24px; width: 64px; height: 16px; background: #fde047"></div>
          </div>
          <div class="b" style="left: 12px; top: 82px; width: 216px; height: 48px; background: linear-gradient(90deg, #7c3aed, #ec4899); clip-path: circle(48% at 50% 50%); mask-image: linear-gradient(180deg, #000, #0000)"></div>
        </div>
    "#,
    )
    .size(240, 140)
    .loosen(
        Limits {
            off_pixels: 0.0017,
            mean: 0.15,
        },
        RIM_BLEED,
    ),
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

fn shapes_light(_: Scope) -> Element {
    stack()
        .width(240.0)
        .height(160.0)
        .bg(Color::WHITE)
        .child(
            stack()
                .absolute()
                .left(10.0)
                .top(10.0)
                .size(70.0)
                .bg(Color::hex(0x1e293b))
                .border(4.0, Color::hex(0xf8fafc))
                .clip(ClipShape::circle(30.0))
                .child(at(0.0, 0.0, 31.0, 62.0).bg(Color::hex(0xdc2626)))
                .child(at(0.0, 40.0, 62.0, 22.0).bg(Color::hex(0xf59e0b))),
        )
        .child(
            stack()
                .absolute()
                .left(90.0)
                .top(10.0)
                .width(80.0)
                .height(60.0)
                .bg(linear_gradient(
                    90.0,
                    [Color::hex(0x7c3aed), Color::hex(0x06b6d4)],
                ))
                .clip(ClipShape::ellipse(36.0, 24.0))
                .child(at(0.0, 24.0, 80.0, 12.0).bg(Color::WHITE)),
        )
        .child(
            stack()
                .absolute()
                .left(180.0)
                .top(10.0)
                .width(50.0)
                .height(70.0)
                .bg(Color::hex(0x0f766e))
                .clip(ClipShape::inset((6.0, 4.0, 10.0, 8.0)).radius(12.0))
                .child(at(0.0, 28.0, 50.0, 18.0).bg(Color::hex(0xfde047))),
        )
        .child(
            stack()
                .absolute()
                .left(10.0)
                .top(90.0)
                .width(100.0)
                .height(60.0)
                .bg(Color::hex(0xbe123c))
                .clip(ClipShape::polygon([
                    (pct(50.0), pct(0.0)),
                    (pct(100.0), pct(38.0)),
                    (pct(82.0), pct(100.0)),
                    (pct(18.0), pct(100.0)),
                    (pct(0.0), pct(38.0)),
                ]))
                .child(at(0.0, 24.0, 100.0, 14.0).bg(Color::hex(0xfde047))),
        )
        .child(
            stack()
                .absolute()
                .left(125.0)
                .top(90.0)
                .width(105.0)
                .height(60.0)
                .bg(Color::hex(0x1d4ed8))
                .clip(ClipShape::circle(pct(45.0)))
                .child(
                    text("Clipped!")
                        .absolute()
                        .left(8.0)
                        .top(16.0)
                        .color(Color::WHITE)
                        .font_size(22.0)
                        .line_height(LineHeight::Px(28.0))
                        .text_wrap(false),
                ),
        )
}

fn shapes_dark(_: Scope) -> Element {
    stack()
        .width(240.0)
        .height(160.0)
        .bg(Color::hex(0x0f172a))
        .child(
            at(12.0, 12.0, 64.0, 64.0)
                .bg(linear_gradient(
                    135.0,
                    [Color::hex(0x38bdf8), Color::hex(0xa855f7)],
                ))
                .clip(ClipShape::circle(pct(50.0))),
        )
        .child(
            stack()
                .absolute()
                .left(88.0)
                .top(12.0)
                .width(72.0)
                .height(64.0)
                .bg(Color::hex(0x1e293b))
                .clip(ClipShape::inset(6.0).radius(14.0))
                .child(at(0.0, 0.0, 72.0, 28.0).bg(Color::hex(0x22c55e))),
        )
        .child(
            at(170.0, 12.0, 58.0, 64.0)
                .bg(Color::hex(0xf97316))
                .clip(ClipShape::polygon([
                    (pct(0.0), pct(0.0)),
                    (pct(82.0), pct(0.0)),
                    (pct(100.0), pct(50.0)),
                    (pct(82.0), pct(100.0)),
                    (pct(0.0), pct(100.0)),
                    (pct(18.0), pct(50.0)),
                ])),
        )
        .child(at(12.0, 88.0, 80.0, 60.0).bg(Color::hex(0xe2e8f0)))
        .child(
            at(12.0, 88.0, 80.0, 60.0).bg(Color::hex(0x3b82f6)).clip(
                ClipShape::path(|s| {
                    let mut p = Path::rect(Rect::new(0.0, 0.0, s.width, s.height));
                    p.move_to(Point::new(20.0, 15.0))
                        .line_to(Point::new(60.0, 15.0))
                        .line_to(Point::new(60.0, 45.0))
                        .line_to(Point::new(20.0, 45.0))
                        .close();
                    p
                })
                .fill_rule(FillRule::EvenOdd),
            ),
        )
        .child(
            stack()
                .absolute()
                .left(108.0)
                .top(88.0)
                .width(120.0)
                .height(60.0)
                .bg(Color::hex(0x334155))
                .clip(ClipShape::inset((4.0, 0.0)).radius(12.0))
                .child(
                    text("Dark 1.25x")
                        .absolute()
                        .left(12.0)
                        .top(18.0)
                        .color(Color::hex(0xf8fafc))
                        .font_size(18.0)
                        .line_height(LineHeight::Px(24.0))
                        .text_wrap(false),
                ),
        )
}

fn holes(_: Scope) -> Element {
    stack()
        .width(240.0)
        .height(120.0)
        .bg(Color::WHITE)
        .child(
            stack()
                .absolute()
                .left(16.0)
                .top(16.0)
                .width(96.0)
                .height(88.0)
                .bg(Color::hex(0xe2e8f0))
                .child(at(0.0, 34.0, 96.0, 20.0).bg(Color::hex(0xf59e0b))),
        )
        .child(
            at(16.0, 16.0, 96.0, 88.0).bg(Color::hex(0x0f172a)).clip(
                ClipShape::path(|s| {
                    let mut p = Path::rect(Rect::new(0.0, 0.0, s.width, s.height));
                    p.move_to(Point::new(22.0, 20.0))
                        .line_to(Point::new(74.0, 20.0))
                        .line_to(Point::new(74.0, 68.0))
                        .line_to(Point::new(22.0, 68.0))
                        .close();
                    p
                })
                .fill_rule(FillRule::EvenOdd),
            ),
        )
        .child(
            stack()
                .absolute()
                .left(128.0)
                .top(16.0)
                .width(96.0)
                .height(88.0)
                .bg(Color::hex(0xe2e8f0))
                .child(at(38.0, 0.0, 20.0, 88.0).bg(Color::hex(0x10b981))),
        )
        .child(
            at(128.0, 16.0, 96.0, 88.0)
                .bg(Color::hex(0x2563eb))
                .clip(ClipShape::path(|s| {
                    let mut p = Path::rect(Rect::new(0.0, 0.0, s.width, s.height));
                    p.move_to(Point::new(22.0, 20.0))
                        .line_to(Point::new(22.0, 68.0))
                        .line_to(Point::new(74.0, 68.0))
                        .line_to(Point::new(74.0, 20.0))
                        .close();
                    p
                })),
        )
}

fn outside_box(_: Scope) -> Element {
    stack()
        .width(240.0)
        .height(120.0)
        .bg(Color::WHITE)
        .child(
            stack()
                .absolute()
                .left(32.0)
                .top(28.0)
                .size(64.0)
                .bg(Color::hex(0x1e293b))
                .clip(ClipShape::inset(-12.0))
                .child(at(-18.0, 12.0, 100.0, 40.0).bg(Color::hex(0xdc2626))),
        )
        .child(
            stack()
                .absolute()
                .left(138.0)
                .top(28.0)
                .size(64.0)
                .bg(Color::hex(0x2563eb))
                .clip(ClipShape::inset(-10.0).radius(18.0))
                .child(at(-16.0, -16.0, 96.0, 44.0).bg(Color::hex(0xfde047))),
        )
}

fn compose(_: Scope) -> Element {
    stack()
        .width(240.0)
        .height(140.0)
        .bg(Color::WHITE)
        .child(
            stack()
                .absolute()
                .left(12.0)
                .top(12.0)
                .size(64.0)
                .clip(ClipShape::circle(pct(50.0)))
                .child(
                    at(0.0, 0.0, 64.0, 64.0)
                        .bg(Color::hex(0x2563eb))
                        .clip(ClipShape::polygon([
                            (pct(50.0), pct(0.0)),
                            (pct(100.0), pct(50.0)),
                            (pct(50.0), pct(100.0)),
                            (pct(0.0), pct(50.0)),
                        ])),
                ),
        )
        .child(at(88.0, 34.0, 64.0, 20.0).bg(Color::hex(0xf59e0b)))
        .child(
            at(88.0, 12.0, 64.0, 64.0)
                .bg(Color::hex(0x0f766e))
                .opacity(0.6)
                .clip(ClipShape::circle(pct(50.0))),
        )
        .child(
            stack()
                .absolute()
                .left(164.0)
                .top(12.0)
                .size(64.0)
                .bg(Color::hex(0xbe123c))
                .rotate(18.0)
                .clip(ClipShape::inset(6.0).radius(10.0))
                .child(at(0.0, 24.0, 64.0, 16.0).bg(Color::hex(0xfde047))),
        )
        .child(
            at(12.0, 82.0, 216.0, 48.0)
                .bg(linear_gradient(
                    90.0,
                    [Color::hex(0x7c3aed), Color::hex(0xec4899)],
                ))
                .clip(ClipShape::circle(pct(48.0)))
                .mask(linear_gradient(180.0, [Color::BLACK, Color::TRANSPARENT])),
        )
}

/// Cards with a shadow, whose edge must not show between it and the border.
fn round_shadow(_: Scope) -> Element {
    let card = |width, line, radius, shadow, color| {
        column()
            .width(64.0)
            .height(56.0)
            .overflow(Overflow::Hidden)
            .bg(Color::WHITE)
            .border(width, Color::hex(line))
            .radius(radius)
            .shadow(shadow)
            .child(row().grow(1.0).bg(Color::WHITE))
            .child(row().grow(1.0).bg(Color::hex(color)))
    };
    let soft = Shadow::new(0.0, 2.0, 6.0, Color::BLACK.with_alpha(0.6));
    let hard = Shadow::new(0.0, 3.0, 0.0, Color::BLACK.with_alpha(0.5));
    row()
        .gap(16.0)
        .padding(12.0)
        .child(card(2.0, 0x94a3b8, 16.0, soft, 0xfde047))
        .child(card(4.0, 0x1e3a8a, 20.0, hard, 0xa7f3d0))
}
