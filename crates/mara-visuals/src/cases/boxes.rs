use crate::{Case, Limits, case, image::Picture, reference};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;

const EDGE: &str = "Mara and Skia compute the coverage of curved edges slightly differently; the outlines match at 8x";

pub const CASES: &[Case] = &[
    case(
        "boxes-filled",
        filled,
        r#"
        <div style="position: relative; width: 240px; height: 160px; background: #1f2937">
          <div style="position: absolute; left: 0; top: 0; width: 61px; height: 37px; background: #f97316"></div>
          <div style="position: absolute; left: 73px; top: 11px; width: 1px; height: 90px; background: #ffffff"></div>
          <div style="position: absolute; left: 76px; top: 11px; width: 2px; height: 90px; background: #ffffff"></div>
          <div style="position: absolute; left: 90px; top: 23px; width: 137px; height: 55px; background: #22c55e"></div>
          <div style="position: absolute; left: 13px; top: 111px; width: 227px; height: 49px; background: #e879f9"></div>
        </div>
    "#,
    ),
    case(
        "boxes-corners",
        corners,
        r#"
        <div style="display: flex; flex-wrap: wrap; gap: 8px; padding: 8px; width: 240px; height: 160px; background: #1e3a8a; align-content: flex-start">
          <div style="width: 68px; height: 56px; background: #fde68a; border-radius: 2px"></div>
          <div style="width: 68px; height: 56px; background: #fde68a; border-radius: 9px"></div>
          <div style="width: 68px; height: 56px; background: #fde68a; border-radius: 28px"></div>
          <div style="width: 68px; height: 56px; background: #fde68a; border-radius: 0 6px 18px 40px"></div>
          <div style="width: 68px; height: 56px; background: #fde68a; border-radius: 30px 0"></div>
          <div style="width: 68px; height: 56px; background: #fde68a; border-radius: 90px 4px 4px 4px"></div>
        </div>
    "#,
    )
    .loosen(
        Limits {
            off_pixels: 0.0038,
            mean: 0.21,
        },
        EDGE,
    ),
    case(
        "boxes-pill-circle",
        pills,
        r#"
        <div style="position: relative; width: 192px; height: 128px; background: #0f766e">
          <div style="position: absolute; left: 10px; top: 10px; width: 110px; height: 30px; border-radius: 999px; background: #fff"></div>
          <div style="position: absolute; left: 134px; top: 8px; width: 46px; height: 46px; border-radius: 999px; background: #fbbf24"></div>
          <div style="position: absolute; left: 20px; top: 52px; width: 26px; height: 66px; border-radius: 999px; background: #fff"></div>
          <div style="position: absolute; left: 60px; top: 60px; width: 7px; height: 7px; border-radius: 999px; background: #fff"></div>
          <div style="position: absolute; left: 80px; top: 58px; width: 61px; height: 61px; border-radius: 999px; background: #f472b6"></div>
          <div style="position: absolute; left: 152px; top: 70px; width: 15px; height: 15px; border-radius: 999px; background: #fff"></div>
        </div>
    "#,
    )
    .size(192, 128)
    .scale(1.25)
    .loosen(
        Limits {
            off_pixels: 0.0069,
            mean: 0.28,
        },
        EDGE,
    ),
    case(
        "boxes-ellipse-path",
        ellipses,
        r#"
        <div style="position: relative; width: 240px; height: 120px">
          <div style="position: absolute; left: 12px; top: 14px; width: 130px; height: 70px; border-radius: 50%; background: #7c3aed"></div>
          <div style="position: absolute; left: 160px; top: 10px; width: 44px; height: 96px; border-radius: 50%; background: #0891b2"></div>
        </div>
    "#,
    )
    .size(240, 120)
    .loosen(
        Limits {
            off_pixels: 0.0039,
            mean: 0.24,
        },
        EDGE,
    ),
    case("boxes-squircle", squircle, "")
        .size(240, 100)
        .own("the reference browser draws another curve for superellipse corners"),
    case(
        "boxes-picture-background",
        picture_background,
        r#"
        <style>.p { position: absolute; background: url(assets/boxes-photo.png) center / cover }</style>
        <div style="position: relative; width: 240px; height: 160px">
          <div class="p" style="left: 8px; top: 8px; width: 128px; height: 96px"></div>
          <div class="p" style="left: 144px; top: 8px; width: 88px; height: 144px; border-radius: 24px"></div>
          <div class="p" style="left: 8px; top: 112px; width: 128px; height: 40px; border-radius: 20px"></div>
        </div>
    "#,
    ),
    case(
        "boxes-half-pixels",
        half_pixels,
        r#"
        <div style="position: relative; width: 192px; height: 112px">
          <div style="position: absolute; left: 10.5px; top: 10.5px; width: 60px; height: 30px; background: #111827"></div>
          <div style="position: absolute; left: 80.25px; top: 12.75px; width: 60.5px; height: 30.5px; background: #111827"></div>
          <div style="position: absolute; left: 11px; top: 53px; width: 101px; height: 1px; background: #111827"></div>
          <div style="position: absolute; left: 11px; top: 57px; width: 101px; height: 1px; background: #111827"></div>
          <div style="position: absolute; left: 11px; top: 62px; width: 101px; height: 1px; background: #111827"></div>
          <div style="position: absolute; left: 13px; top: 70px; width: 33px; height: 33px; background: #111827"></div>
          <div style="position: absolute; left: 46px; top: 70px; width: 33px; height: 33px; background: #f59e0b"></div>
          <div style="position: absolute; left: 79px; top: 70px; width: 33px; height: 33px; background: #111827"></div>
        </div>
    "#,
    )
    .size(192, 112)
    .scale(1.25),
    case(
        "boxes-fixed-background",
        fixed_background,
        r#"
        <div style="position: relative; width: 192px; height: 128px; overflow: hidden">
          <div style="position: absolute; inset: 0; background: linear-gradient(180deg, #1e3a8a, #f97316)"></div>
          <div style="position: absolute; left: 16px; top: -34px; width: 160px">
            <div style="height: 30px; margin-bottom: 10px; background: #ffffffd0"></div>
            <div style="height: 30px; margin-bottom: 10px; background: #ffffffd0"></div>
            <div style="height: 30px; margin-bottom: 10px; background: #ffffffd0"></div>
            <div style="height: 30px; margin-bottom: 10px; background: #ffffffd0"></div>
            <div style="height: 30px; margin-bottom: 10px; background: #ffffffd0"></div>
          </div>
        </div>
    "#,
    )
    .size(192, 128)
    .prepare(scroll_down),
    case(
        "boxes-crossfade",
        crossfade,
        r#"
        <style>.s { position: relative; width: 72px; height: 54px }
          .s img { position: absolute; left: 0; top: 0; width: 72px; height: 54px; object-fit: cover }</style>
        <div style="display: flex; gap: 6px; padding: 6px">
          <div class="s"><img src="assets/boxes-photo.png"><img src="assets/boxes-dusk.png" style="opacity: 0.25"></div>
          <div class="s"><img src="assets/boxes-photo.png"><img src="assets/boxes-dusk.png" style="opacity: 0.5"></div>
          <div class="s"><img src="assets/boxes-photo.png"><img src="assets/boxes-dusk.png" style="opacity: 0.75"></div>
        </div>
    "#,
    )
    .size(240, 66),
];

pub const FLAWS: &[Case] = &[];

/// A picture from the assets, as an app holds it after decoding.
fn picture(name: &str, id: u64) -> Image {
    let picture = Picture::load(&reference::root().join("assets").join(name))
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    Image::new(ImageId(id), picture.size, 0, picture.pixels)
}

fn at(left: f32, top: f32, width: f32, height: f32) -> Element {
    row()
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
}

fn sheet(width: f32, height: f32) -> Element {
    stack().width(width).height(height)
}

fn filled(_: Scope) -> Element {
    sheet(240.0, 160.0)
        .bg(Color::hex(0x1f2937))
        .child(at(0.0, 0.0, 61.0, 37.0).bg(Color::hex(0xf97316)))
        .child(at(73.0, 11.0, 1.0, 90.0).bg(Color::WHITE))
        .child(at(76.0, 11.0, 2.0, 90.0).bg(Color::WHITE))
        .child(at(90.0, 23.0, 137.0, 55.0).bg(Color::hex(0x22c55e)))
        .child(at(13.0, 111.0, 227.0, 49.0).bg(Color::hex(0xe879f9)))
}

fn corners(_: Scope) -> Element {
    row()
        .wrap(true)
        .align(Align::Start)
        .align_content(Justify::Start)
        .gap(8.0)
        .padding(8.0)
        .width(240.0)
        .height(160.0)
        .bg(Color::hex(0x1e3a8a))
        .children(
            [
                Corners::from(2.0),
                Corners::from(9.0),
                Corners::from(28.0),
                Corners::new(0.0, 6.0, 18.0, 40.0),
                Corners::new(30.0, 0.0, 30.0, 0.0),
                Corners::new(90.0, 4.0, 4.0, 4.0),
            ]
            .map(|radius| {
                row()
                    .width(68.0)
                    .height(56.0)
                    .bg(Color::hex(0xfde68a))
                    .radius(radius)
            }),
        )
}

fn pills(_: Scope) -> Element {
    let pill = |left, top, width, height, color: u32| {
        at(left, top, width, height)
            .rounded_full()
            .bg(Color::hex(color))
    };
    sheet(192.0, 128.0)
        .bg(Color::hex(0x0f766e))
        .child(pill(10.0, 10.0, 110.0, 30.0, 0xffffff))
        .child(pill(134.0, 8.0, 46.0, 46.0, 0xfbbf24))
        .child(pill(20.0, 52.0, 26.0, 66.0, 0xffffff))
        .child(pill(60.0, 60.0, 7.0, 7.0, 0xffffff))
        .child(pill(80.0, 58.0, 61.0, 61.0, 0xf472b6))
        .child(pill(152.0, 70.0, 15.0, 15.0, 0xffffff))
}

/// An ellipse is a path with two arcs; a box has one radius per corner.
fn ellipse(left: f32, top: f32, width: f32, height: f32, color: u32) -> Element {
    let (rx, ry) = (width / 2.0, height / 2.0);
    let data = format!("M0 {ry}A{rx} {ry} 0 1 0 {width} {ry}A{rx} {ry} 0 1 0 0 {ry}Z");
    svg_path(&data)
        .view_box(0.0, 0.0, width, height)
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
        .fill(Color::hex(color))
}

fn ellipses(_: Scope) -> Element {
    sheet(240.0, 120.0)
        .child(ellipse(12.0, 14.0, 130.0, 70.0, 0x7c3aed))
        .child(ellipse(160.0, 10.0, 44.0, 96.0, 0x0891b2))
}

fn squircle(_: Scope) -> Element {
    row()
        .padding(10.0)
        .gap(10.0)
        .bg(Color::WHITE)
        .children([0.0, 0.6, 1.0].map(|smoothing| {
            row()
                .size(66.0)
                .radius(24.0)
                .smoothing(smoothing)
                .bg(Color::hex(0x111827))
        }))
}

fn picture_background(_: Scope) -> Element {
    let photo = picture("boxes-photo.png", 1);
    let filled = |left, top, width, height, radius: f32| {
        at(left, top, width, height)
            .radius(radius)
            .bg(photo.clone())
    };
    sheet(240.0, 160.0)
        .child(filled(8.0, 8.0, 128.0, 96.0, 0.0))
        .child(filled(144.0, 8.0, 88.0, 144.0, 24.0))
        .child(filled(8.0, 112.0, 128.0, 40.0, 20.0))
}

fn half_pixels(_: Scope) -> Element {
    let dark = |left, top, width, height| at(left, top, width, height).bg(Color::hex(0x111827));
    sheet(192.0, 112.0)
        .child(dark(10.5, 10.5, 60.0, 30.0))
        .child(dark(80.25, 12.75, 60.5, 30.5))
        .child(dark(11.0, 53.0, 101.0, 1.0))
        .child(dark(11.0, 57.0, 101.0, 1.0))
        .child(dark(11.0, 62.0, 101.0, 1.0))
        .child(dark(13.0, 70.0, 33.0, 33.0))
        .child(at(46.0, 70.0, 33.0, 33.0).bg(Color::hex(0xf59e0b)))
        .child(dark(79.0, 70.0, 33.0, 33.0))
}

fn fixed_background(_: Scope) -> Element {
    // The gradient is a layer of its own behind the part that scrolls.
    sheet(192.0, 128.0)
        .child(at(0.0, 0.0, 192.0, 128.0).bg(linear_gradient(
            180.0,
            [Color::hex(0x1e3a8a), Color::hex(0xf97316)],
        )))
        .child(
            column()
                .absolute()
                .left(0.0)
                .top(0.0)
                .width(192.0)
                .height(128.0)
                .padding((6.0, 16.0))
                .gap(10.0)
                .overflow_y(Overflow::Scroll)
                .scrollbar(false)
                .test_id("list")
                .children((0..5).map(|_| {
                    row()
                        .height(30.0)
                        .shrink(0.0)
                        .bg(Color::rgba8(255, 255, 255, 0xd0))
                })),
        )
}

fn scroll_down(app: &mut TestApp) {
    app.scroll(test_id("list"), -40.0);
    app.settle();
}

fn crossfade(_: Scope) -> Element {
    let (photo, dusk) = (picture("boxes-photo.png", 1), picture("boxes-dusk.png", 2));
    row()
        .gap(6.0)
        .padding(6.0)
        .children([0.25, 0.5, 0.75].map(|mix| {
            stack()
                .width(72.0)
                .height(54.0)
                .child(image(photo.clone()).width(72.0).height(54.0))
                .child(
                    image(dusk.clone())
                        .absolute()
                        .left(0.0)
                        .top(0.0)
                        .width(72.0)
                        .height(54.0)
                        .opacity(mix),
                )
        }))
}
