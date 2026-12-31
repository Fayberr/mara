use crate::{Case, case, image::Picture, reference};
use mara_ui::prelude::*;

const TILES: &str = r##"
<style>.m { position: absolute; width: 72px; height: 56px;
  background: repeating-linear-gradient(0deg, #1d4ed8 0 8px, #f97316 8px 16px) }</style>
<div style="position: relative; width: 240px; height: 136px">
  <div class="m" style="left: 8px; top: 8px; mask: linear-gradient(90deg, #000 50%, #0000 50%) 0 0 / 16px 16px repeat"></div>
  <div class="m" style="left: 88px; top: 8px; mask: linear-gradient(#000, #000) 0 0 / 32px 24px no-repeat,
    linear-gradient(90deg, #000, #0000) 100% 100% / 64px 24px no-repeat"></div>
  <div class="m" style="left: 168px; top: 8px; mask: linear-gradient(#000, #000) 0 0 / 28px 20px space"></div>
  <div class="m" style="left: 8px; top: 72px; border: 8px solid #be123c; padding: 4px;
    background: #15803d; mask: linear-gradient(90deg, #000, #000c) content-box, linear-gradient(#000, #000) 0 0 / 100% 4px no-repeat">
    <div style="position: absolute; left: 0; top: 20px; width: 64px; height: 8px; background: #fde047"></div></div>
  <div class="m" style="left: 88px; top: 72px; mask: url(assets/clipping-mask.png) 0 0 / 32px 32px repeat"></div>
  <div class="m" style="left: 168px; top: 72px; transform: rotate(90deg); mask: linear-gradient(#000, #000) 0 0 / 100% 8px round"></div>
</div>
"##;

const BRIGHTNESS: &str = r##"
<style>.m { position: absolute; width: 72px; height: 56px; background: #1d4ed8 }</style>
<div style="position: relative; width: 240px; height: 136px">
  <div class="m" style="left: 8px; top: 8px; mask: linear-gradient(90deg, #000, #fff); mask-mode: luminance"></div>
  <div class="m" style="left: 88px; top: 8px; mask: linear-gradient(90deg, #f00 20%, #0f0 20% 40%, #00f 40% 60%, #ffff0080 60%); mask-mode: luminance"></div>
  <div class="m" style="left: 168px; top: 8px; mask: linear-gradient(#808080, #808080) 0 0 / 48px 32px no-repeat luminance,
    linear-gradient(#000, #000) 100% 100% / 48px 32px no-repeat alpha"></div>
  <div class="m" style="left: 8px; top: 72px; mask: url(assets/boxes-photo.png) 0 0 / 48px 48px repeat luminance"></div>
  <div class="m" style="left: 88px; top: 72px; filter: invert(1); opacity: .6; mask: linear-gradient(#fff, #000) luminance"></div>
  <div class="m" style="left: 168px; top: 72px; background: none; mask: linear-gradient(90deg, #fff, #333) luminance">
    <div style="width: 48px; height: 56px; background: #f97316"></div></div>
</div>
"##;

const COMBINED: &str = r##"
<style>.m { position: absolute; width: 72px; height: 56px; top: 8px; background: #1d4ed8 }</style>
<div style="position: relative; width: 240px; height: 72px">
  <div class="m" style="left: 8px; mask: linear-gradient(#000, #000) 0 0 / 48px 40px no-repeat intersect,
    linear-gradient(90deg, #000, #0000)"></div>
  <div class="m" style="left: 88px; mask: linear-gradient(#000, #000) subtract,
    linear-gradient(#000, #000) 50% 50% / 48px 32px no-repeat"></div>
  <div class="m" style="left: 168px; mask: linear-gradient(#000, #000) 0 0 / 48px 40px no-repeat exclude,
    linear-gradient(90deg, #fff, #333) 100% 100% / 48px 40px no-repeat luminance"></div>
</div>
"##;

fn combined(_: Scope) -> Element {
    let blue = Color::hex(0x1d4ed8);
    let part = |x: f32| solid().size(48.0, 40.0).place(pct(x), pct(x));
    let grays = [Color::WHITE, Color::hex(0x333333)];
    stack()
        .child(at(8.0, 8.0).bg(blue).mask([
            part(0.0).blend(BlendMode::In),
            BgLayer::new(linear_gradient(90.0, [Color::BLACK, Color::TRANSPARENT])),
        ]))
        .child(at(88.0, 8.0).bg(blue).mask([
            solid().blend(BlendMode::Out),
            solid().size(48.0, 32.0).place(pct(50.0), pct(50.0)),
        ]))
        .child(
            at(168.0, 8.0).bg(blue).mask([
                part(0.0).blend(BlendMode::Xor),
                BgLayer::new(linear_gradient(90.0, grays))
                    .size(48.0, 40.0)
                    .place(pct(100.0), pct(100.0))
                    .by_brightness(),
            ]),
        )
}

pub const CASES: &[Case] = &[
    case("masks-combined", combined, COMBINED).size(240, 72),
    case("masks-combined-125", combined, COMBINED)
        .size(240, 72)
        .scale(1.25),
    case("masks-tiles", tiles, TILES).size(240, 136),
    case("masks-tiles-125", tiles, TILES)
        .size(240, 136)
        .scale(1.25),
    case("masks-brightness", brightness, BRIGHTNESS).size(240, 136),
    case("masks-brightness-125", brightness, BRIGHTNESS)
        .size(240, 136)
        .scale(1.25),
];

fn picture(name: &str, id: u64) -> Image {
    let picture = Picture::load(&reference::root().join("assets").join(name))
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    Image::new(ImageId(id), picture.size, 0, picture.pixels)
}

fn at(x: f32, y: f32) -> Element {
    stack().absolute().left(x).top(y).width(72.0).height(56.0)
}

fn striped(x: f32, y: f32) -> Element {
    let (blue, orange) = (Color::hex(0x1d4ed8), Color::hex(0xf97316));
    let stripes = linear_gradient(
        0.0,
        [
            (px(0.0), blue),
            (px(8.0), blue),
            (px(8.0), orange),
            (px(16.0), orange),
        ],
    );
    at(x, y).bg(stripes.repeat())
}

fn solid() -> BgLayer {
    BgLayer::new(Color::BLACK)
}

fn tiles(_: Scope) -> Element {
    let half = [
        (0.0, Color::BLACK),
        (0.5, Color::BLACK),
        (0.5, Color::TRANSPARENT),
        (1.0, Color::TRANSPARENT),
    ];
    let fade = [Color::BLACK, Color::TRANSPARENT];
    let lighter = [Color::BLACK, Color::rgba8(0, 0, 0, 0xcc)];
    stack()
        .child(
            striped(8.0, 8.0).mask(
                BgLayer::new(linear_gradient(90.0, half))
                    .size(16.0, 16.0)
                    .place(0.0, 0.0)
                    .repeat(Repeat::Tile),
            ),
        )
        .child(
            striped(88.0, 8.0).mask([
                solid().size(32.0, 24.0).place(0.0, 0.0),
                BgLayer::new(linear_gradient(90.0, fade))
                    .size(64.0, 24.0)
                    .place(pct(100.0), pct(100.0)),
            ]),
        )
        .child(
            striped(168.0, 8.0).mask(
                solid()
                    .size(28.0, 20.0)
                    .place(0.0, 0.0)
                    .repeat(Repeat::Space),
            ),
        )
        .child(
            at(8.0, 72.0)
                .border(8.0, Color::hex(0xbe123c))
                .bg(Color::hex(0x15803d))
                .mask([
                    BgLayer::new(linear_gradient(90.0, lighter)).area(BoxArea::Content),
                    solid().size(pct(100.0), 4.0).place(0.0, 0.0),
                ])
                .padding(4.0)
                .child(
                    row()
                        .absolute()
                        .left(0.0)
                        .top(20.0)
                        .width(64.0)
                        .height(8.0)
                        .bg(Color::hex(0xfde047)),
                ),
        )
        .child(
            striped(88.0, 72.0).mask(
                BgLayer::new(picture("clipping-mask.png", 40))
                    .size(32.0, 32.0)
                    .place(0.0, 0.0)
                    .repeat(Repeat::Tile),
            ),
        )
        .child(
            striped(168.0, 72.0).rotate(90.0).mask(
                solid()
                    .size(pct(100.0), 8.0)
                    .place(0.0, 0.0)
                    .repeat(Repeat::Round),
            ),
        )
}

fn brightness(_: Scope) -> Element {
    let blue = Color::hex(0x1d4ed8);
    let ramp = |angle, colors: [Color; 2]| BgLayer::new(linear_gradient(angle, colors));
    let colors = [
        Color::hex(0xff0000),
        Color::hex(0x00ff00),
        Color::hex(0x0000ff),
        Color::rgba8(0xff, 0xff, 0, 0x80),
    ];
    let bars = (0..4).flat_map(|i| {
        let from = i as f32 * 0.2;
        [(from, colors[i]), (from + 0.2, colors[i])]
    });
    stack()
        .child(
            at(8.0, 8.0)
                .bg(blue)
                .mask(ramp(90.0, [Color::BLACK, Color::WHITE]).by_brightness()),
        )
        .child(
            at(88.0, 8.0).bg(blue).mask(
                BgLayer::new(linear_gradient(90.0, bars.collect::<Vec<_>>())).by_brightness(),
            ),
        )
        .child(
            at(168.0, 8.0).bg(blue).mask([
                BgLayer::new(Color::hex(0x808080))
                    .size(48.0, 32.0)
                    .place(0.0, 0.0)
                    .by_brightness(),
                solid().size(48.0, 32.0).place(pct(100.0), pct(100.0)),
            ]),
        )
        .child(
            at(8.0, 72.0).bg(blue).mask(
                BgLayer::new(picture("boxes-photo.png", 41))
                    .size(48.0, 48.0)
                    .place(0.0, 0.0)
                    .repeat(Repeat::Tile)
                    .by_brightness(),
            ),
        )
        .child(
            at(88.0, 72.0)
                .bg(blue)
                .filter(Filter::Invert(1.0))
                .opacity(0.6)
                .mask(ramp(180.0, [Color::WHITE, Color::BLACK]).by_brightness()),
        )
        .child(
            at(168.0, 72.0)
                .mask(ramp(90.0, [Color::WHITE, Color::hex(0x333333)]).by_brightness())
                .child(row().width(48.0).height(56.0).bg(Color::hex(0xf97316))),
        )
}
