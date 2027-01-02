use crate::{Case, Limits, case};
use mara_ui::prelude::*;

const DASH: &str = "CSS leaves dot shape, spacing and dashes around curves to the renderer (Chromium draws thick dots square, Mara round); straight dashed sides, widths, colors and curves match";
const EDGE: &str = "Mara and Skia compute the coverage of curved edges slightly differently; the outlines match at 8x";

const CAPTIONS: &str = r#"
<style>
  fieldset { margin:0; min-width:0; box-sizing:border-box; background:#ebeff2; padding:8px 12px; width:100px; font-size:12px; line-height:16px }
  legend div { text-align:start } legend { padding:0 5px; box-sizing:border-box } .p { height:14px; background:#9aa5b1 }
</style>
<div style="margin:8px;display:grid;grid-template-columns:100px 100px;gap:10px;align-items:start">
  <fieldset style="border:1px solid #475569;border-radius:8px"><legend style="width:40px">Start</legend><div class="p"></div></fieldset>
  <fieldset style="border:3px solid #b74546;border-radius:10px"><legend align="center" style="width:32px"><div>Mid</div></legend><div class="p"></div></fieldset>
  <fieldset style="border:4px double #2f6091"><legend align="right" style="width:32px"><div>End</div></legend><div class="p"></div></fieldset>
  <fieldset dir="rtl" style="border:2px dashed #55834d"><legend style="width:40px">Start</legend><div class="p"></div></fieldset>
  <fieldset style="border:solid #475569;border-width:14px 2px 2px"><legend style="padding:0;height:6px;width:30px;background:#b74546"></legend><div class="p"></div></fieldset>
</div>
"#;

pub const CASES: &[Case] = &[
    case("borders-caption", captions, CAPTIONS).size(226, 170).text(),
    case("borders-caption-125", captions, CAPTIONS).size(226, 170).scale(1.25).text(),
    case(
        "borders-meet-light",
        lines_light,
        r#"
        <style>
          .b { position: absolute; box-sizing: border-box; display: flex; flex-direction: column }
          .b > div { flex: 1 1 0 }
        </style>
        <div style="position: relative; width: 240px; height: 120px; background: #ffffff">
          <div class="b" style="left: 9px; top: 9px; width: 63px; height: 45px; border: 1px solid #0f172a">
            <div style="background: #bfdbfe"></div>
          </div>
          <div class="b" style="left: 82px; top: 9px; width: 63px; height: 45px; border: 2px solid #0f172a; padding: 0">
            <div class="b" style="position: static; border: 1px solid #dc2626">
              <div style="background: #bfdbfe"></div>
            </div>
          </div>
          <div class="b" style="left: 155px; top: 9px; width: 63px; height: 45px; border: 4px solid #0f172a; border-radius: 14px; overflow: hidden">
            <div style="background: #bfdbfe"></div>
          </div>
          <div class="b" style="left: 9px; top: 65px; width: 136px; height: 22px; flex-direction: row; border: 1px solid #0f172a">
            <div style="background: #bfdbfe"></div>
            <div style="background: #bfdbfe; border-left: 1px solid #0f172a"></div>
            <div style="background: #bfdbfe; border-left: 1px solid #0f172a"></div>
          </div>
          <div class="b" style="left: 9px; top: 93px; width: 136px; height: 19px">
            <div style="background: #bfdbfe"></div>
            <div style="flex: none; border-top: 1px solid #0f172a"></div>
            <div style="background: #bfdbfe"></div>
          </div>
          <div class="b" style="left: 155px; top: 65px; width: 63px; height: 47px; background: #bfdbfe; border-left: 3px solid #0f172a; border-bottom: 1px solid #dc2626"></div>
        </div>
    "#,
    )
    .size(240, 120)
    .scale(1.25),
    case(
        "borders-meet-dark",
        lines_dark,
        r#"
        <style>
          .b { position: absolute; box-sizing: border-box; display: flex; flex-direction: column }
          .b > div { flex: 1 1 0 }
        </style>
        <div style="position: relative; width: 240px; height: 120px; background: #0f172a">
          <div class="b" style="left: 9px; top: 9px; width: 63px; height: 45px; border: 1px solid #e2e8f0">
            <div style="background: #1d4ed8"></div>
          </div>
          <div class="b" style="left: 82px; top: 9px; width: 63px; height: 45px; border: 2px solid #e2e8f0; padding: 0">
            <div class="b" style="position: static; border: 1px solid #f59e0b">
              <div style="background: #1d4ed8"></div>
            </div>
          </div>
          <div class="b" style="left: 155px; top: 9px; width: 63px; height: 45px; border: 4px solid #e2e8f0; border-radius: 14px; overflow: hidden">
            <div style="background: #1d4ed8"></div>
          </div>
          <div class="b" style="left: 9px; top: 65px; width: 136px; height: 22px; flex-direction: row; border: 1px solid #e2e8f0">
            <div style="background: #1d4ed8"></div>
            <div style="background: #1d4ed8; border-left: 1px solid #e2e8f0"></div>
            <div style="background: #1d4ed8; border-left: 1px solid #e2e8f0"></div>
          </div>
          <div class="b" style="left: 9px; top: 93px; width: 136px; height: 19px">
            <div style="background: #1d4ed8"></div>
            <div style="flex: none; border-top: 1px solid #e2e8f0"></div>
            <div style="background: #1d4ed8"></div>
          </div>
          <div class="b" style="left: 155px; top: 65px; width: 63px; height: 47px; background: #1d4ed8; border-left: 3px solid #e2e8f0; border-bottom: 1px solid #f59e0b"></div>
        </div>
    "#,
    )
    .size(240, 120)
    .scale(1.25)
    // Against 32x32 samples of the round box Mara is 2 levels off at most, Chromium 50.
    .loosen(
        Limits {
            off_pixels: 0.0011,
            mean: 0.07,
        },
        super::clipping::RIM_BLEED,
    ),
    case(
    "rounded-border",
    view,
    r#"
    <div style="margin: 24px; width: 132px; height: 78px; border-radius: 22px;
                background: #d3e2ef; border: 4px solid #28547b"></div>
"#,
)
.size(180, 126),
    case(
        "borders-single-sides",
        single_sides,
        r#"
        <style>.b { position: absolute; width: 64px; height: 48px; background: #e0e7ff }</style>
        <div style="position: relative; width: 240px; height: 140px">
          <div class="b" style="left: 10px; top: 10px; border-top: 5px solid #3730a3"></div>
          <div class="b" style="left: 88px; top: 10px; border-right: 7px solid #3730a3"></div>
          <div class="b" style="left: 166px; top: 10px; border-bottom: 1px solid #3730a3"></div>
          <div class="b" style="left: 10px; top: 76px; border-left: 12px solid #3730a3"></div>
          <div class="b" style="left: 88px; top: 76px; border-radius: 16px; border-left: 6px solid #be123c"></div>
          <div class="b" style="left: 166px; top: 76px; border-radius: 16px; border-bottom: 4px solid #be123c"></div>
        </div>
    "#,
    )
    .size(240, 140),
    case(
        "borders-per-side",
        per_side,
        r#"
        <style>.b { position: absolute; background: #f1f5f9; border-style: solid;
          border-width: 3px 14px 9px 6px; border-color: #dc2626 #2563eb #16a34a #ca8a04 }</style>
        <div style="position: relative; width: 240px; height: 110px">
          <div class="b" style="left: 10px; top: 14px; width: 100px; height: 76px"></div>
          <div class="b" style="left: 128px; top: 14px; width: 100px; height: 76px; border-radius: 26px"></div>
        </div>
    "#,
    )
    .size(240, 110)
    .loosen(
        Limits {
            off_pixels: 0.0018,
            mean: 0.17,
        },
        EDGE,
    ),
    case(
        "borders-dashed-dotted",
        dashed,
        r#"
        <style>.b { position: absolute; width: 100px; height: 56px; background: #fef9c3 }</style>
        <div style="position: relative; width: 240px; height: 150px">
          <div class="b" style="left: 10px; top: 10px; border: 2px dashed #111827"></div>
          <div class="b" style="left: 130px; top: 10px; border: 4px dotted #111827"></div>
          <div class="b" style="left: 10px; top: 84px; border: 3px dashed #7e22ce; border-radius: 20px"></div>
          <div class="b" style="left: 130px; top: 84px; border: 3px dotted #7e22ce; border-radius: 28px"></div>
        </div>
    "#,
    )
    .size(240, 150)
    .loosen(
        Limits {
            off_pixels: 0.023,
            mean: 1.35,
        },
        DASH,
    ),
    case(
        "borders-hairline",
        hairline,
        r#"
        <style>.b { position: absolute; border: 0.8px solid #000 }</style>
        <div style="position: relative; width: 192px; height: 96px">
          <div class="b" style="left: 8px; top: 8px; width: 60px; height: 36px"></div>
          <div class="b" style="left: 80px; top: 8px; width: 60px; height: 36px; border-radius: 10px"></div>
          <div class="b" style="left: 152px; top: 8px; width: 32px; height: 32px; border-radius: 16px"></div>
          <div style="position: absolute; left: 8px; top: 56px; width: 176px; height: 0.8px; background: #000"></div>
          <div style="position: absolute; left: 8px; top: 68px; width: 0.8px; height: 20px; background: #000"></div>
          <div style="position: absolute; left: 20px; top: 68px; width: 0.8px; height: 20px; background: #000"></div>
        </div>
    "#,
    )
    .size(192, 96)
    .scale(1.25)
    .loosen(
        Limits {
            off_pixels: 0.0057,
            mean: 0.4,
        },
        EDGE,
    ),
    case(
        "borders-see-through",
        see_through,
        r#"
        <style>.b { position: absolute; width: 96px; height: 70px; background: #facc15; border: 10px solid #1d4ed880 }</style>
        <div style="position: relative; width: 240px; height: 100px; background: linear-gradient(90deg, #111827 50%, #ffffff 50%)">
          <div class="b" style="left: 14px; top: 15px"></div>
          <div class="b" style="left: 130px; top: 15px; border-radius: 26px"></div>
        </div>
    "#,
    )
    .size(240, 100),
    case(
        "borders-dashed-corner",
        dashed_corner,
        r#"<div style="margin: 16px; width: 120px; height: 70px; border: 12px dashed #111827"></div>"#,
    )
    .size(152, 102),
];

pub const FLAWS: &[Case] = &[];

fn dashed_corner(_: Scope) -> Element {
    column().padding(16.0).child(
        row()
            .width(120.0)
            .height(70.0)
            .border(12.0, Color::hex(0x111827))
            .border_style(BorderStyle::Dashed),
    )
}

fn at(left: f32, top: f32, width: f32, height: f32) -> Element {
    row()
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
}

fn single_sides(_: Scope) -> Element {
    let boxed = |left, top| at(left, top, 64.0, 48.0).bg(Color::hex(0xe0e7ff));
    let (blue, rose) = (Color::hex(0x3730a3), Color::hex(0xbe123c));
    stack()
        .width(240.0)
        .height(140.0)
        .child(boxed(10.0, 10.0).border_top(5.0, blue))
        .child(boxed(88.0, 10.0).border_right(7.0, blue))
        .child(boxed(166.0, 10.0).border_bottom(1.0, blue))
        .child(boxed(10.0, 76.0).border_left(12.0, blue))
        .child(boxed(88.0, 76.0).radius(16.0).border_left(6.0, rose))
        .child(boxed(166.0, 76.0).radius(16.0).border_bottom(4.0, rose))
}

fn per_side(_: Scope) -> Element {
    let boxed = |left| {
        at(left, 14.0, 100.0, 76.0)
            .bg(Color::hex(0xf1f5f9))
            .border_top(3.0, Color::hex(0xdc2626))
            .border_right(14.0, Color::hex(0x2563eb))
            .border_bottom(9.0, Color::hex(0x16a34a))
            .border_left(6.0, Color::hex(0xca8a04))
    };
    stack()
        .width(240.0)
        .height(110.0)
        .child(boxed(10.0))
        .child(boxed(128.0).radius(26.0))
}

fn dashed(_: Scope) -> Element {
    let boxed = |left, top, width, style, color| {
        at(left, top, 100.0, 56.0)
            .bg(Color::hex(0xfef9c3))
            .border(width, Color::hex(color))
            .border_style(style)
    };
    stack()
        .width(240.0)
        .height(150.0)
        .child(boxed(10.0, 10.0, 2.0, BorderStyle::Dashed, 0x111827))
        .child(boxed(130.0, 10.0, 4.0, BorderStyle::Dotted, 0x111827))
        .child(boxed(10.0, 84.0, 3.0, BorderStyle::Dashed, 0x7e22ce).radius(20.0))
        .child(boxed(130.0, 84.0, 3.0, BorderStyle::Dotted, 0x7e22ce).radius(28.0))
}

fn hairline(_: Scope) -> Element {
    // One real pixel at scale 1.25.
    let thin = 0.8;
    let frame = |left, width, height, radius: f32| {
        at(left, 8.0, width, height)
            .radius(radius)
            .border(thin, Color::BLACK)
    };
    let line = |left, top, width, height| at(left, top, width, height).bg(Color::BLACK);
    stack()
        .width(192.0)
        .height(96.0)
        .child(frame(8.0, 60.0, 36.0, 0.0))
        .child(frame(80.0, 60.0, 36.0, 10.0))
        .child(frame(152.0, 32.0, 32.0, 16.0))
        .child(line(8.0, 56.0, 176.0, thin))
        .child(line(8.0, 68.0, thin, 20.0))
        .child(line(20.0, 68.0, thin, 20.0))
}

fn see_through(_: Scope) -> Element {
    let boxed = |left| {
        at(left, 15.0, 96.0, 70.0)
            .bg(Color::hex(0xfacc15))
            .border(10.0, Color::rgba8(0x1d, 0x4e, 0xd8, 0x80))
    };
    stack()
        .width(240.0)
        .height(100.0)
        .bg(linear_gradient(
            90.0,
            [
                (0.0, Color::hex(0x111827)),
                (0.5, Color::hex(0x111827)),
                (0.5, Color::WHITE),
                (1.0, Color::WHITE),
            ],
        ))
        .child(boxed(14.0))
        .child(boxed(130.0).radius(26.0))
}

fn view(_: Scope) -> Element {
    column().padding(24.0).child(
        row()
            .width(132.0)
            .height(78.0)
            .radius(22.0)
            .bg(Color::hex(0xd3e2ef))
            .border(4.0, Color::hex(0x28547b)),
    )
}

fn lines_light(_: Scope) -> Element {
    let ink = Color::hex(0x0f172a);
    let second = Color::hex(0xdc2626);
    let fill = Color::hex(0xbfdbfe);
    let cell = move || row().grow(1.0).basis(0.0).bg(fill);
    stack()
        .width(240.0)
        .height(120.0)
        .bg(Color::hex(0xffffff))
        .child(
            at(9.0, 9.0, 63.0, 45.0)
                .border(1.0, ink)
                .child(row().grow(1.0).bg(fill)),
        )
        .child(
            at(82.0, 9.0, 63.0, 45.0).border(2.0, ink).child(
                column()
                    .grow(1.0)
                    .border(1.0, second)
                    .child(row().grow(1.0).bg(fill)),
            ),
        )
        .child(
            at(155.0, 9.0, 63.0, 45.0)
                .border(4.0, ink)
                .radius(14.0)
                .overflow(Overflow::Hidden)
                .child(row().grow(1.0).bg(fill)),
        )
        .child(
            row()
                .absolute()
                .left(9.0)
                .top(65.0)
                .width(136.0)
                .height(22.0)
                .border(1.0, ink)
                .child(cell())
                .child(cell().border_left(1.0, ink))
                .child(cell().border_left(1.0, ink)),
        )
        .child(
            column()
                .absolute()
                .left(9.0)
                .top(93.0)
                .width(136.0)
                .height(19.0)
                .child(row().grow(1.0).basis(0.0).bg(fill))
                .child(divider().bg(ink))
                .child(row().grow(1.0).basis(0.0).bg(fill)),
        )
        .child(
            at(155.0, 65.0, 63.0, 47.0)
                .bg(fill)
                .border_left(3.0, ink)
                .border_bottom(1.0, second),
        )
}

fn lines_dark(_: Scope) -> Element {
    let ink = Color::hex(0xe2e8f0);
    let second = Color::hex(0xf59e0b);
    let fill = Color::hex(0x1d4ed8);
    let cell = move || row().grow(1.0).basis(0.0).bg(fill);
    stack()
        .width(240.0)
        .height(120.0)
        .bg(Color::hex(0x0f172a))
        .child(
            at(9.0, 9.0, 63.0, 45.0)
                .border(1.0, ink)
                .child(row().grow(1.0).bg(fill)),
        )
        .child(
            at(82.0, 9.0, 63.0, 45.0).border(2.0, ink).child(
                column()
                    .grow(1.0)
                    .border(1.0, second)
                    .child(row().grow(1.0).bg(fill)),
            ),
        )
        .child(
            at(155.0, 9.0, 63.0, 45.0)
                .border(4.0, ink)
                .radius(14.0)
                .overflow(Overflow::Hidden)
                .child(row().grow(1.0).bg(fill)),
        )
        .child(
            row()
                .absolute()
                .left(9.0)
                .top(65.0)
                .width(136.0)
                .height(22.0)
                .border(1.0, ink)
                .child(cell())
                .child(cell().border_left(1.0, ink))
                .child(cell().border_left(1.0, ink)),
        )
        .child(
            column()
                .absolute()
                .left(9.0)
                .top(93.0)
                .width(136.0)
                .height(19.0)
                .child(row().grow(1.0).basis(0.0).bg(fill))
                .child(divider().bg(ink))
                .child(row().grow(1.0).basis(0.0).bg(fill)),
        )
        .child(
            at(155.0, 65.0, 63.0, 47.0)
                .bg(fill)
                .border_left(3.0, ink)
                .border_bottom(1.0, second),
        )
}

fn captions(_: Scope) -> Element {
    let ink = Color::hex(0x475569);
    let area = |align: Align, caption: &'static str| {
        let width = if caption == "Start" { 40.0 } else { 32.0 };
        column()
            .width(100.0)
            .padding((8.0, 12.0))
            .bg(Color::hex(0xebeff2))
            .font_size(12.0)
            .line_height(LineHeight::Px(16.0))
            .border_caption(align, text(caption).padding((0.0, 5.0)).width(width))
            .child(row().height(14.0).bg(Color::hex(0x9aa5b1)))
    };
    grid()
        .margin(8.0)
        .grid_columns([100.0, 100.0])
        .gap(10.0)
        .align(Align::Start)
        .child(area(Align::Start, "Start").border(1.0, ink).radius(8.0))
        .child(
            area(Align::Center, "Mid")
                .border(3.0, Color::hex(0xb74546))
                .radius(10.0),
        )
        .child(
            area(Align::End, "End")
                .border(4.0, Color::hex(0x2f6091))
                .border_style(BorderStyle::Double),
        )
        .child(
            area(Align::Start, "Start")
                .direction(Direction::RightToLeft)
                .border(2.0, Color::hex(0x55834d))
                .border_style(BorderStyle::Dashed),
        )
        .child(
            column()
                .width(100.0)
                .padding((8.0, 12.0))
                .bg(Color::hex(0xebeff2))
                .border(2.0, ink)
                .border_top(14.0, ink)
                .border_caption(
                    Align::Start,
                    row().width(30.0).height(6.0).bg(Color::hex(0xb74546)),
                )
                .child(row().height(14.0).bg(Color::hex(0x9aa5b1))),
        )
}
