//! Several backgrounds on a box, their sizes, places and repetitions.

use super::edges::{EDGE, at};
use crate::{Case, Limits, case, image::Picture, reference};
use mara_ui::prelude::*;

const LAYERS: &str = r#"
    <style>.b { position: absolute; box-sizing: border-box; width: 68px; height: 60px }</style>
    <div style="position: relative; width: 240px; height: 140px; background: #ffffff">
      <div class="b" style="left: 8px; top: 8px; border-radius: 14px; border: 2px solid #334155;
        background: radial-gradient(circle, #0284c7 2.5px, #0284c700 3.5px) 0 0 / 12px 12px border-box, #e0f2fe"></div>
      <div class="b" style="left: 88px; top: 8px; border-radius: 14px;
        background: url(assets/boxes-photo.png) calc(100% - 4px) calc(100% - 4px) / auto 48px no-repeat,
          linear-gradient(135deg, #fef08a, #fb7185)"></div>
      <div class="b" style="left: 164px; top: 8px;
        background: linear-gradient(90deg, #1e293b 1px, #1e293b00 1px) 0 0 / 10px 100%,
          linear-gradient(180deg, #1e293b 1px, #1e293b00 1px) 0 0 / 100% 10px, #f1f5f9"></div>
      <div class="b" style="left: 8px; top: 76px; border: 6px solid #1d4ed880; padding: 7px;
        background: linear-gradient(#f59e0b, #f59e0b) content-box, linear-gradient(#bbf7d0, #bbf7d0) padding-box, #fecaca"></div>
      <div class="b" style="left: 88px; top: 76px; border: 5px solid #1d4ed880; border-radius: 20px;
        background: url(assets/boxes-photo.png) 50% 50% / contain no-repeat padding-box, #0f172a"></div>
      <div class="b" style="left: 164px; top: 76px; border-radius: 30px;
        background: linear-gradient(#be123c, #be123c) 0 50% / 100% 14px no-repeat, #fde68a"></div>
    </div>
"#;

const REPEATS: &str = r#"
    <style>.b { position: absolute; width: 70px; height: 60px; background-color: #e2e8f0 }</style>
    <div style="position: relative; width: 240px; height: 140px; background: #ffffff">
      <div class="b" style="left: 8px; top: 8px; background-image: url(assets/vector-tile.png); background-size: 16px 16px"></div>
      <div class="b" style="left: 88px; top: 8px; background-image: url(assets/vector-tile.png); background-size: 16px 16px; background-repeat: space"></div>
      <div class="b" style="left: 164px; top: 8px; background-image: url(assets/vector-tile.png); background-size: 16px 16px; background-repeat: round"></div>
      <div class="b" style="left: 8px; top: 76px; border-radius: 16px; background-image: linear-gradient(135deg, #7c3aed, #f472b6); background-size: 16px 16px; background-repeat: space"></div>
      <div class="b" style="left: 88px; top: 76px; background-image: linear-gradient(135deg, #7c3aed, #f472b6); background-size: 40% 12px; background-position: 50% 50%; background-repeat: repeat-x"></div>
      <div class="b" style="left: 164px; top: 76px; background-image: linear-gradient(135deg, #7c3aed, #f472b6); background-size: 20px 20px; background-position: 50% 50%; background-repeat: repeat"></div>
    </div>
"#;

const LINES: &str = "lines of 1.25 px every 12.5 px: Mara gives all of them the same weight, the browser draws them one and two pixels wide in turn; the rest matches";
const SOFT_LINES: Limits = Limits {
    off_pixels: 0.022,
    mean: 1.15,
};
const TILES: &str = "tiles with room between them lie on whole pixels, the browser blurs each over two; the rest matches";
const WHOLE_TILES: Limits = Limits {
    off_pixels: 0.03,
    mean: 1.3,
};

pub const CASES: &[Case] = &[
    case("backgrounds-layers", layers, LAYERS)
        .size(240, 140)
        .loosen(
            Limits {
                off_pixels: 0.0028,
                mean: 0.36,
            },
            EDGE,
        ),
    case("backgrounds-layers-125", layers, LAYERS)
        .size(240, 140)
        .scale(1.25)
        .loosen(SOFT_LINES, LINES),
    case("backgrounds-repeats", repeats, REPEATS).size(240, 140),
    case("backgrounds-repeats-125", repeats, REPEATS)
        .size(240, 140)
        .scale(1.25)
        .loosen(WHOLE_TILES, TILES),
];

fn picture(name: &str, id: u64) -> Image {
    let path = reference::root().join("assets").join(name);
    let picture = Picture::load(&path).unwrap_or_else(|error| panic!("{error}"));
    Image::new(ImageId(id), picture.size, 0, picture.pixels)
}

fn layers(_: Scope) -> Element {
    let tile = |left, top| at(left, top, 68.0, 60.0);
    let sky = Color::hex(0x0284c7);
    let dots = radial_gradient([(px(2.5), sky), (px(3.5), sky.with_alpha(0.0))]).circle();
    let ink = Color::hex(0x1e293b);
    let line = |angle| {
        let stops = [(px(1.0), ink), (px(1.0), ink.with_alpha(0.0))];
        BgLayer::new(linear_gradient(angle, stops))
            .place(0.0, 0.0)
            .repeat(Repeat::Tile)
    };
    let rim = Color::hex(0x1d4ed8).with_alpha(128.0 / 255.0);
    stack()
        .width(240.0)
        .height(140.0)
        .bg(Color::WHITE)
        .child(
            tile(8.0, 8.0)
                .radius(14.0)
                .border(2.0, Color::hex(0x334155))
                .bg([
                    BgLayer::new(dots)
                        .size(12.0, 12.0)
                        .place(0.0, 0.0)
                        .repeat(Repeat::Tile),
                    BgLayer::new(Color::hex(0xe0f2fe)),
                ]),
        )
        .child(
            tile(88.0, 8.0).radius(14.0).bg([
                BgLayer::new(picture("boxes-photo.png", 1))
                    .size(auto(), 48.0)
                    .place(pct(100.0) - 4.0, pct(100.0) - 4.0),
                BgLayer::new(linear_gradient(
                    135.0,
                    [Color::hex(0xfef08a), Color::hex(0xfb7185)],
                )),
            ]),
        )
        .child(tile(164.0, 8.0).bg([
            line(90.0).size(10.0, pct(100.0)),
            line(180.0).size(pct(100.0), 10.0),
            BgLayer::new(Color::hex(0xf1f5f9)),
        ]))
        .child(tile(8.0, 76.0).border(6.0, rim).padding(7.0).bg([
            BgLayer::new(Color::hex(0xf59e0b)).area(BoxArea::Content),
            BgLayer::new(Color::hex(0xbbf7d0)).area(BoxArea::Padding),
            BgLayer::new(Color::hex(0xfecaca)),
        ]))
        .child(
            tile(88.0, 76.0).border(5.0, rim).radius(20.0).bg([
                BgLayer::new(picture("boxes-photo.png", 1))
                    .contain()
                    .area(BoxArea::Padding),
                BgLayer::new(Color::hex(0x0f172a)),
            ]),
        )
        .child(tile(164.0, 76.0).radius(30.0).bg([
            BgLayer::new(Color::hex(0xbe123c)).size(pct(100.0), 14.0),
            BgLayer::new(Color::hex(0xfde68a)),
        ]))
}

fn repeats(_: Scope) -> Element {
    let gray = BgLayer::new(Color::hex(0xe2e8f0));
    let pictures = |repeat| {
        BgLayer::new(picture("vector-tile.png", 2))
            .natural()
            .place(0.0, 0.0)
            .repeat(repeat)
    };
    let blend = BgLayer::new(linear_gradient(
        135.0,
        [Color::hex(0x7c3aed), Color::hex(0xf472b6)],
    ));
    let tile = |left, top, layer| at(left, top, 70.0, 60.0).bg([layer, gray.clone()]);
    stack()
        .width(240.0)
        .height(140.0)
        .bg(Color::WHITE)
        .child(tile(8.0, 8.0, pictures(Repeat::Tile)))
        .child(tile(88.0, 8.0, pictures(Repeat::Space)))
        .child(tile(164.0, 8.0, pictures(Repeat::Round)))
        .child(
            tile(
                8.0,
                76.0,
                blend.clone().size(16.0, 16.0).repeat(Repeat::Space),
            )
            .radius(16.0),
        )
        .child(tile(
            88.0,
            76.0,
            blend
                .clone()
                .size(pct(40.0), 12.0)
                .repeat_xy(Repeat::Tile, Repeat::Once),
        ))
        .child(tile(
            164.0,
            76.0,
            blend.clone().size(20.0, 20.0).repeat(Repeat::Tile),
        ))
}
