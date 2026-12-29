use crate::{Case, Limits, case};
use mara_ui::prelude::*;

const BLUR: &str = "Chromium approximates the Gaussian blur of shadows differently; the falloff differs by a few levels, curved edges by antialiasing";

pub const CASES: &[Case] = &[
    case(
        "box-shadow",
        view,
        r#"
    <div style="margin: 32px; width: 116px; height: 60px; border-radius: 10px;
                background: #e2eeff; box-shadow: 4px 8px 18px #17294b66"></div>
"#,
    )
    .size(192, 128),
    case(
        "shadows-several",
        several,
        r#"
        <div style="position: relative; width: 240px; height: 160px">
          <div style="position: absolute; left: 60px; top: 40px; width: 100px; height: 70px; background: #f8fafc;
                      box-shadow: -8px -8px 0 #ef4444, 8px 8px 0 #3b82f6, 0 0 0 14px #fde047, 24px 30px 20px -6px #000000aa"></div>
        </div>
    "#,
    ),
    case(
        "shadows-inset",
        inset,
        r#"
        <style>.b { position: absolute; width: 96px; height: 62px; background: #e2e8f0 }</style>
        <div style="position: relative; width: 240px; height: 160px">
          <div class="b" style="left: 14px; top: 12px; box-shadow: inset 0 3px 10px #00000099"></div>
          <div class="b" style="left: 130px; top: 12px; border-radius: 24px; box-shadow: inset 8px 6px 0 #7c3aed"></div>
          <div class="b" style="left: 14px; top: 86px; border-radius: 31px; box-shadow: inset 0 0 14px 4px #be123c"></div>
          <div class="b" style="left: 130px; top: 86px; border-radius: 14px; border: 5px solid #334155; box-shadow: inset -6px -6px 8px #00000088, inset 6px 6px 8px #ffffff"></div>
        </div>
    "#,
    )
    .loosen(
        Limits {
            off_pixels: 0.001,
            mean: 0.52,
        },
        BLUR,
    ),
    case(
        "shadows-round-corners",
        round_corners,
        r#"
        <style>.b { position: absolute; background: #fff; box-shadow: 0 6px 12px 0 #0f172a80 }</style>
        <div style="position: relative; width: 192px; height: 128px; background: #cbd5e1">
          <div class="b" style="left: 14px; top: 14px; width: 74px; height: 90px; border-radius: 37px 6px 24px 0"></div>
          <div class="b" style="left: 106px; top: 16px; width: 66px; height: 34px; border-radius: 999px"></div>
          <div class="b" style="left: 112px; top: 66px; width: 46px; height: 46px; border-radius: 23px; box-shadow: 0 0 0 6px #1d4ed8, 0 8px 10px 6px #0f172a80"></div>
        </div>
    "#,
    )
    .size(192, 128)
    .scale(1.25)
    .loosen(
        Limits {
            off_pixels: 0.0042,
            mean: 0.47,
        },
        BLUR,
    ),
    case(
        "shadows-drop",
        drop_shape,
        r##"
        <div style="position: relative; width: 240px; height: 140px">
          <svg style="position: absolute; left: 16px; top: 16px; filter: drop-shadow(8px 10px 4px #00000080)" width="90" height="90" viewBox="0 0 90 90">
            <path d="M45 4L56 34H86L62 53L71 84L45 65L19 84L28 53L4 34H34Z" fill="#f59e0b"/></svg>
          <img src="assets/clipping-mask.png" style="position: absolute; left: 130px; top: 20px; width: 64px; height: 64px; filter: drop-shadow(14px 14px 2px #dc2626)">
        </div>
    "##,
    )
    .size(240, 140),
    case(
        "shadows-glow",
        glow,
        r#"
        <style>.b { position: absolute; width: 60px; height: 44px; border-radius: 12px }</style>
        <div style="position: relative; width: 240px; height: 110px; background: #0b1020">
          <div class="b" style="left: 20px; top: 30px; background: #22d3ee; box-shadow: 0 0 16px 2px #22d3ee"></div>
          <div class="b" style="left: 100px; top: 30px; background: #f0abfc; box-shadow: 0 0 8px #d946ef, 0 0 30px #d946ef"></div>
          <div class="b" style="left: 176px; top: 30px; width: 44px; border-radius: 22px; border: 3px solid #a3e635; box-shadow: 0 0 12px 3px #a3e635, inset 0 0 12px #a3e635"></div>
        </div>
    "#,
    )
    .size(240, 110)
    .loosen(
        Limits {
            off_pixels: 0.001,
            mean: 1.09,
        },
        BLUR,
    ),
];

pub const FLAWS: &[Case] = &[];

fn view(_: Scope) -> Element {
    column().padding(32.0).child(
        row()
            .width(116.0)
            .height(60.0)
            .radius(10.0)
            .bg(Color::hex(0xe2eeff))
            .shadow(Shadow::new(4.0, 8.0, 18.0, Color::rgba8(23, 41, 75, 102))),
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

fn several(_: Scope) -> Element {
    stack().width(240.0).height(160.0).child(
        at(60.0, 40.0, 100.0, 70.0)
            .bg(Color::hex(0xf8fafc))
            .shadow([
                Shadow::new(-8.0, -8.0, 0.0, Color::hex(0xef4444)),
                Shadow::new(8.0, 8.0, 0.0, Color::hex(0x3b82f6)),
                Shadow::new(0.0, 0.0, 0.0, Color::hex(0xfde047)).spread(14.0),
                Shadow::new(24.0, 30.0, 20.0, Color::rgba8(0, 0, 0, 0xaa)).spread(-6.0),
            ]),
    )
}

fn inset(_: Scope) -> Element {
    let boxed = |left, top| at(left, top, 96.0, 62.0).bg(Color::hex(0xe2e8f0));
    stack()
        .width(240.0)
        .height(160.0)
        .child(
            boxed(14.0, 12.0)
                .shadow(Shadow::new(0.0, 3.0, 10.0, Color::rgba8(0, 0, 0, 0x99)).inset()),
        )
        .child(
            boxed(130.0, 12.0)
                .radius(24.0)
                .shadow(Shadow::new(8.0, 6.0, 0.0, Color::hex(0x7c3aed)).inset()),
        )
        .child(
            boxed(14.0, 86.0).radius(31.0).shadow(
                Shadow::new(0.0, 0.0, 14.0, Color::hex(0xbe123c))
                    .spread(4.0)
                    .inset(),
            ),
        )
        .child(
            boxed(130.0, 86.0)
                .radius(14.0)
                .border(5.0, Color::hex(0x334155))
                .shadow([
                    Shadow::new(-6.0, -6.0, 8.0, Color::rgba8(0, 0, 0, 0x88)).inset(),
                    Shadow::new(6.0, 6.0, 8.0, Color::WHITE).inset(),
                ]),
        )
}

fn round_corners(_: Scope) -> Element {
    let ink = Color::rgba8(0x0f, 0x17, 0x2a, 0x80);
    let boxed = |left, top, width, height| {
        at(left, top, width, height)
            .bg(Color::WHITE)
            .shadow(Shadow::new(0.0, 6.0, 12.0, ink))
    };
    stack()
        .width(192.0)
        .height(128.0)
        .bg(Color::hex(0xcbd5e1))
        .child(boxed(14.0, 14.0, 74.0, 90.0).radius(Corners::new(37.0, 6.0, 24.0, 0.0)))
        .child(boxed(106.0, 16.0, 66.0, 34.0).rounded_full())
        .child(boxed(112.0, 66.0, 46.0, 46.0).radius(23.0).shadow([
            Shadow::new(0.0, 0.0, 0.0, Color::hex(0x1d4ed8)).spread(6.0),
            Shadow::new(0.0, 8.0, 10.0, ink).spread(6.0),
        ]))
}

fn drop_filter(x: f32, y: f32, blur: f32, color: Color) -> Filter {
    Filter::DropShadow {
        offset: Point::new(x, y),
        blur,
        color,
    }
}

fn drop_shape(_: Scope) -> Element {
    let mask =
        crate::image::Picture::load(&crate::reference::root().join("assets/clipping-mask.png"))
            .unwrap_or_else(|error| panic!("mask: {error}"));
    let blob = Image::new(ImageId(3), mask.size, 0, mask.pixels);
    stack()
        .width(240.0)
        .height(140.0)
        .child(
            svg_path("M45 4L56 34H86L62 53L71 84L45 65L19 84L28 53L4 34H34Z")
                .view_box(0.0, 0.0, 90.0, 90.0)
                .absolute()
                .left(16.0)
                .top(16.0)
                .size(90.0)
                .fill(Color::hex(0xf59e0b))
                .filter(drop_filter(8.0, 10.0, 4.0, Color::rgba8(0, 0, 0, 0x80))),
        )
        .child(
            image(blob)
                .absolute()
                .left(130.0)
                .top(20.0)
                .size(64.0)
                .filter(drop_filter(14.0, 14.0, 2.0, Color::hex(0xdc2626))),
        )
}

fn glow(_: Scope) -> Element {
    let light = |x, y, blur, color: u32| Shadow::new(x, y, blur, Color::hex(color));
    let boxed = |left, width| at(left, 30.0, width, 44.0).radius(12.0);
    stack()
        .width(240.0)
        .height(110.0)
        .bg(Color::hex(0x0b1020))
        .child(
            boxed(20.0, 60.0)
                .bg(Color::hex(0x22d3ee))
                .shadow(light(0.0, 0.0, 16.0, 0x22d3ee).spread(2.0)),
        )
        .child(boxed(100.0, 60.0).bg(Color::hex(0xf0abfc)).shadow([
            light(0.0, 0.0, 8.0, 0xd946ef),
            light(0.0, 0.0, 30.0, 0xd946ef),
        ]))
        .child(
            boxed(176.0, 44.0)
                .radius(22.0)
                .border(3.0, Color::hex(0xa3e635))
                .shadow([
                    light(0.0, 0.0, 12.0, 0xa3e635).spread(3.0),
                    light(0.0, 0.0, 12.0, 0xa3e635).inset(),
                ]),
        )
}
