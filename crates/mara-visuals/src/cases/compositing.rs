use crate::{Case, Limits, case};
use mara_ui::DrawGroup;
use mara_ui::prelude::*;

const BLUR: &str = "Chromium approximates the Gaussian blur differently; the falloff differs by a few levels and nothing is displaced";

const ISOLATION: &str = r#"
<style>
  .ground { width:240px; height:100px; background:#829dba; position:relative }
  .group { position:absolute; width:100px; height:64px; top:16px }
  .group i { position:absolute; left:12px; top:8px; width:52px; height:40px; background:#efa878 }
  .group b { position:absolute; left:36px; top:20px; width:52px; height:40px;
             background:#8ccfa8; mix-blend-mode:multiply }
</style>
<div class="ground">
  <div class="group" style="left:12px"><i></i><b></b></div>
  <div class="group" style="left:128px;isolation:isolate"><i></i><b></b></div>
</div>
"#;

const SEPIA: &str = r#"
<style>
  .plate { position:absolute; top:12px; height:56px; width:80px;
           background:linear-gradient(90deg, #5084bc 50%, #62a365 50%) }
  .overlay { position:absolute; left:116px; top:36px; width:80px; height:40px;
             backdrop-filter:sepia(.7) }
</style>
<div class="plate" style="left:24px;filter:sepia(1)"></div>
<div class="plate" style="left:116px"></div>
<div class="overlay"></div>
"#;

const MATRIX: &str = r#"
<style>
  .plate { position:absolute; top:12px; height:36px; width:48px;
           background:linear-gradient(90deg, #5084bc 24px, #f0a05099 24px) }
  .hole { background:linear-gradient(#5084bc, #5084bc) 12px 8px / 24px 20px no-repeat }
</style>
<svg width="0" height="0" style="position:absolute">
  <filter id="swap" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB">
    <feColorMatrix values="0 0 1 0 0  0 1 0 0 0  1 0 0 0 0  0 0 0 1 0"/></filter>
  <filter id="tint" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB">
    <feColorMatrix values=".4 .3 .1 0 .1  0 .8 .1 .1 0  .2 .2 .2 0 .3  0 0 0 .7 0"/></filter>
  <filter id="key" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB">
    <feColorMatrix values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  1.5 0 -.5 0 .1"/></filter>
  <filter id="flip" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB">
    <feColorMatrix values="0 0 0 0 .1  0 0 0 0 .4  0 0 0 0 .3  0 0 0 -1 1"/></filter>
</svg>
<div class="plate" style="left:12px;filter:url(#swap)"></div>
<div class="plate" style="left:68px;filter:url(#tint)"></div>
<div class="plate" style="left:124px;filter:url(#key)"></div>
<div class="plate hole" style="left:180px;filter:url(#flip)"></div>
<div class="plate" style="left:12px;top:56px;width:224px;background:linear-gradient(90deg, #5084bc 56px, #62a365 56px, #62a365 112px, #f0a050 112px, #f0a050 168px, #402030 168px)"></div>
<div class="plate" style="left:24px;top:64px;width:88px;height:24px;background:none;backdrop-filter:url(#swap)"></div>
<div class="plate" style="left:132px;top:64px;width:88px;height:24px;background:none;backdrop-filter:url(#tint)"></div>
"#;

/// A square with a circle on it in each mode, for a drawing and for elements.
const COVER: &str = r##"
<svg width="240" height="104" style="display:block;background:linear-gradient(90deg, #fef3c7, #bae6fd)">
  <g transform="translate(4 4)"><filter id="f0" filterUnits="userSpaceOnUse" x="0" y="0" width="56" height="48" color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" width="32" height="28" flood-color="#1d4ed8" result="r"/><feComposite operator="lighter" in="SourceGraphic" in2="r"/></filter>
    <g filter="url(#f0)"><circle cx="36" cy="28" r="16" fill="#db2777c0"/></g></g>
  <g transform="translate(64 4)"><filter id="f1" filterUnits="userSpaceOnUse" x="0" y="0" width="56" height="48" color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" width="32" height="28" flood-color="#1d4ed8" result="r"/><feComposite operator="in" in="SourceGraphic" in2="r"/></filter>
    <g filter="url(#f1)"><circle cx="36" cy="28" r="16" fill="#db2777c0"/></g></g>
  <g transform="translate(124 4)"><filter id="f2" filterUnits="userSpaceOnUse" x="0" y="0" width="56" height="48" color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" width="32" height="28" flood-color="#1d4ed8" result="r"/><feComposite operator="out" in="SourceGraphic" in2="r"/></filter>
    <g filter="url(#f2)"><circle cx="36" cy="28" r="16" fill="#db2777c0"/></g></g>
  <g transform="translate(184 4)"><filter id="f3" filterUnits="userSpaceOnUse" x="0" y="0" width="56" height="48" color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" width="32" height="28" flood-color="#1d4ed8" result="r"/><feComposite operator="atop" in="SourceGraphic" in2="r"/></filter>
    <g filter="url(#f3)"><circle cx="36" cy="28" r="16" fill="#db2777c0"/></g></g>
  <g transform="translate(4 52)"><filter id="f4" filterUnits="userSpaceOnUse" x="0" y="0" width="56" height="48" color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" width="32" height="28" flood-color="#1d4ed8" result="r"/><feComposite operator="xor" in="SourceGraphic" in2="r"/></filter>
    <g filter="url(#f4)"><circle cx="36" cy="28" r="16" fill="#db2777c0"/></g></g>
  <g transform="translate(64 52)"><filter id="f5" filterUnits="userSpaceOnUse" x="0" y="0" width="56" height="48" color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" width="32" height="28" flood-color="#1d4ed8" result="r"/><feComposite operator="out" in="r" in2="SourceGraphic"/></filter>
    <g filter="url(#f5)"><circle cx="36" cy="28" r="16" fill="#db2777c0"/></g></g>
  <g transform="translate(124 52)"><filter id="f6" filterUnits="userSpaceOnUse" x="0" y="0" width="56" height="48" color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" width="32" height="28" flood-color="#1d4ed8" result="r"/><feComposite operator="in" in="r" in2="SourceGraphic"/></filter>
    <g filter="url(#f6)"><circle cx="36" cy="28" r="16" fill="#db2777c0"/></g></g>
  <g transform="translate(184 52)"><filter id="f7" filterUnits="userSpaceOnUse" x="0" y="0" width="56" height="48" color-interpolation-filters="sRGB">
    <feFlood x="4" y="4" width="32" height="28" flood-color="#b45309" flood-opacity="0.50196" result="r"/><feComposite operator="lighter" in="SourceGraphic" in2="r"/></filter>
    <g filter="url(#f7)"><circle cx="36" cy="28" r="16" fill="#db2777c0"/></g></g>
</svg>
"##;

const COVER_MODES: [BlendMode; 8] = [
    BlendMode::PlusLighter,
    BlendMode::In,
    BlendMode::Out,
    BlendMode::Atop,
    BlendMode::Xor,
    BlendMode::Erase,
    BlendMode::Keep,
    BlendMode::PlusLighter,
];

fn cover_ground() -> Background {
    linear_gradient(90.0, [Color::hex(0xfef3c7), Color::hex(0xbae6fd)]).into()
}

fn cover_color(i: usize) -> Color {
    if i == 7 {
        Color::rgba8(0xb4, 0x53, 0x09, 0x80)
    } else {
        Color::hex(0x1d4ed8)
    }
}

const COVER_PINK: Color = Color::rgba8(0xdb, 0x27, 0x77, 0xc0);

fn cover_drawing(_: Scope) -> Element {
    let drawing = canvas(|p, _| {
        for (i, mode) in COVER_MODES.into_iter().enumerate() {
            let to = Point::new(4.0 + (i % 4) as f32 * 60.0, 4.0 + (i / 4) as f32 * 48.0);
            p.translate(to, |p| {
                p.group(DrawGroup::new().isolate(true), |p| {
                    p.fill_rect(Rect::new(4.0, 4.0, 32.0, 28.0), cover_color(i));
                    p.group(mode, |p| {
                        p.circle(Point::new(36.0, 28.0), 16.0, COVER_PINK);
                    });
                });
            });
        }
    });
    stack()
        .bg(cover_ground())
        .child(drawing.width(240.0).height(104.0))
}

fn cover_elements(_: Scope) -> Element {
    let at = |x: f32, y: f32| row().absolute().left(x).top(y);
    let mut ground = stack().width(240.0).height(104.0).bg(cover_ground());
    for (i, mode) in COVER_MODES.into_iter().enumerate() {
        ground = ground.child(
            at(4.0 + (i % 4) as f32 * 60.0, 4.0 + (i / 4) as f32 * 48.0)
                .width(56.0)
                .height(48.0)
                .isolate(true)
                .child(at(4.0, 4.0).width(32.0).height(28.0).bg(cover_color(i)))
                .child(
                    at(20.0, 12.0)
                        .size(32.0)
                        .radius(16.0)
                        .bg(COVER_PINK)
                        .blend(mode),
                ),
        );
    }
    ground
}

pub const CASES: &[Case] = &[
    case("compositing-cover-drawing", cover_drawing, COVER).size(240, 104),
    case("compositing-cover-drawing-125", cover_drawing, COVER)
        .size(240, 104)
        .scale(1.25),
    case("compositing-cover-elements", cover_elements, COVER).size(240, 104),
    case("compositing-cover-elements-125", cover_elements, COVER)
        .size(240, 104)
        .scale(1.25),
    case("compositing-matrix", matrix, MATRIX).size(244, 104),
    case("compositing-matrix-125", matrix, MATRIX)
        .size(244, 104)
        .scale(1.25),
    case("compositing-sepia", sepia, SEPIA).size(240, 100),
    case("compositing-sepia-125", sepia, SEPIA)
        .size(240, 100)
        .scale(1.25),
    case("compositing-isolation", isolation, ISOLATION).size(240, 100),
    case("compositing-isolation-125", isolation, ISOLATION)
        .size(240, 100)
        .scale(1.25),
    case(
        "group-opacity",
        view,
        r#"
    <div style="position: relative; margin: 20px; width: 132px; height: 88px;
                background: #6a85b1; opacity: 0.6">
      <div style="position: absolute; left: 12px; top: 12px; width: 64px; height: 48px; background: #cd3553"></div>
      <div style="position: absolute; left: 48px; top: 28px; width: 64px; height: 48px; background: #203966"></div>
    </div>
"#,
    )
    .size(172, 128),
    case(
        "compositing-blend-modes",
        blend_modes,
        r#"
        <style>.g { display: grid; grid-template-columns: repeat(4, 56px); gap: 4px; padding: 4px }
          .c { position: relative; width: 56px; height: 36px; isolation: isolate;
               background: linear-gradient(90deg, #000000, #e11d48 35%, #22d3ee 70%, #ffffff) }
          .c div { position: absolute; left: 0; top: 10px; width: 56px; height: 26px;
                   background: linear-gradient(180deg, #f59e0b, #4338ca) }</style>
        <div class="g">
          <div class="c"><div style="mix-blend-mode: normal"></div></div><div class="c"><div style="mix-blend-mode: multiply"></div></div>
          <div class="c"><div style="mix-blend-mode: screen"></div></div><div class="c"><div style="mix-blend-mode: overlay"></div></div>
          <div class="c"><div style="mix-blend-mode: darken"></div></div><div class="c"><div style="mix-blend-mode: lighten"></div></div>
          <div class="c"><div style="mix-blend-mode: color-dodge"></div></div><div class="c"><div style="mix-blend-mode: color-burn"></div></div>
          <div class="c"><div style="mix-blend-mode: hard-light"></div></div><div class="c"><div style="mix-blend-mode: soft-light"></div></div>
          <div class="c"><div style="mix-blend-mode: difference"></div></div><div class="c"><div style="mix-blend-mode: exclusion"></div></div>
          <div class="c"><div style="mix-blend-mode: hue"></div></div><div class="c"><div style="mix-blend-mode: saturation"></div></div>
          <div class="c"><div style="mix-blend-mode: color"></div></div><div class="c"><div style="mix-blend-mode: luminosity"></div></div>
        </div>
    "#,
    ),
    case(
        "compositing-blur",
        blurred,
        r#"
        <style>.s { position: absolute; width: 60px; height: 60px } .s div { position: absolute }</style>
        <div style="position: relative; width: 240px; height: 100px">
          <div class="s" style="left: 12px; top: 20px; filter: blur(1px)"><div style="left:0;top:0;width:60px;height:60px;background:#be123c"></div><div style="left:14px;top:14px;width:32px;height:32px;border-radius:16px;background:#fde047"></div></div>
          <div class="s" style="left: 90px; top: 20px; filter: blur(3px)"><div style="left:0;top:0;width:60px;height:60px;background:#be123c"></div><div style="left:14px;top:14px;width:32px;height:32px;border-radius:16px;background:#fde047"></div></div>
          <div class="s" style="left: 168px; top: 20px; filter: blur(9px)"><div style="left:0;top:0;width:60px;height:60px;background:#be123c"></div><div style="left:14px;top:14px;width:32px;height:32px;border-radius:16px;background:#fde047"></div></div>
        </div>
    "#,
    )
    .size(240, 100)
    .loosen(
        Limits {
            off_pixels: 0.001,
            mean: 0.9,
        },
        BLUR,
    ),
    case("compositing-adjust", adjust, ADJUST).size(240, 112),
    case("compositing-recolor", recolor, RECOLOR).size(240, 112),
    case(
        "compositing-filter-chain",
        chain,
        r#"
        <style>.s { position: absolute; width: 64px; height: 60px; border-radius: 12px;
          background: linear-gradient(90deg, #dc2626, #16a34a, #2563eb) }</style>
        <div style="position: relative; width: 240px; height: 96px">
          <div class="s" style="left: 10px; top: 18px; filter: grayscale(1) brightness(1.5)"></div>
          <div class="s" style="left: 88px; top: 18px; filter: invert(1) hue-rotate(90deg) blur(2px)"></div>
          <div class="s" style="left: 166px; top: 18px; filter: saturate(3) contrast(0.6) drop-shadow(5px 6px 2px #000000)"></div>
        </div>
    "#,
    )
    .size(240, 96),
    case(
        "compositing-backdrop-blur",
        backdrop_blur,
        r#"
        <style>.b { position: absolute; width: 34px; height: 160px; top: 0 }
          .g { position: absolute; backdrop-filter: blur(6px); background: #ffffff40 }</style>
        <div style="position: relative; width: 240px; height: 160px; background: #0f172a; overflow: hidden">
          <div class="b" style="left: 8px; background: #ef4444"></div><div class="b" style="left: 56px; background: #facc15"></div>
          <div class="b" style="left: 104px; background: #22c55e"></div><div class="b" style="left: 152px; background: #38bdf8"></div>
          <div class="b" style="left: 200px; background: #e879f9"></div>
          <div class="g" style="left: 30px; top: 20px; width: 180px; height: 56px; border-radius: 20px"></div>
          <div class="g" style="left: 70px; top: 92px; width: 100px; height: 56px"></div>
        </div>
    "#,
    )
    .loosen(
        Limits {
            off_pixels: 0.001,
            mean: 0.51,
        },
        BLUR,
    ),
    case(
        "compositing-backdrop-colors",
        backdrop_colors,
        r#"
        <style>.b { position: absolute; width: 40px; height: 120px; top: 0 } .g { position: absolute; top: 24px; width: 64px; height: 72px }</style>
        <div style="position: relative; width: 240px; height: 120px">
          <div class="b" style="left: 0; background: #ef4444"></div><div class="b" style="left: 40px; background: #facc15"></div>
          <div class="b" style="left: 80px; background: #22c55e"></div><div class="b" style="left: 120px; background: #38bdf8"></div>
          <div class="b" style="left: 160px; background: #6366f1"></div><div class="b" style="left: 200px; background: #e879f9"></div>
          <div class="g" style="left: 12px; border-radius: 16px; backdrop-filter: grayscale(1)"></div>
          <div class="g" style="left: 88px; backdrop-filter: invert(1)"></div>
          <div class="g" style="left: 164px; border-radius: 32px; backdrop-filter: brightness(0.5) saturate(2)"></div>
        </div>
    "#,
    )
    .size(240, 120),
    case("compositing-glass", glass, "").own("web pages have no refracting glass"),
    case("compositing-noise", noise, "")
        .size(240, 100)
        .own("film grain is Mara's own; a browser needs a picture for it"),
];

pub const FLAWS: &[Case] = &[];

const ADJUST: &str = r#"
    <style>.s { position: absolute; width: 32px; height: 40px; background: linear-gradient(180deg, #b45309, #38bdf8) }</style>
    <div style="position: relative; width: 240px; height: 112px; background: #e2e8f0">
      <div class="s" style="left: 8px; top: 8px; filter: brightness(0.4)"></div><div class="s" style="left: 46px; top: 8px; filter: brightness(1.6)"></div>
      <div class="s" style="left: 84px; top: 8px; filter: contrast(0.3)"></div><div class="s" style="left: 122px; top: 8px; filter: contrast(2)"></div>
      <div class="s" style="left: 160px; top: 8px; filter: saturate(0.2)"></div><div class="s" style="left: 198px; top: 8px; filter: saturate(3)"></div>
      <div class="s" style="left: 8px; top: 62px"></div>
    </div>
"#;

const RECOLOR: &str = r#"
    <style>.s { position: absolute; width: 32px; height: 40px; background: linear-gradient(180deg, #b45309, #38bdf8) }</style>
    <div style="position: relative; width: 240px; height: 112px; background: #e2e8f0">
      <div class="s" style="left: 8px; top: 8px; filter: grayscale(1)"></div><div class="s" style="left: 46px; top: 8px; filter: grayscale(0.5)"></div>
      <div class="s" style="left: 84px; top: 8px; filter: invert(1)"></div><div class="s" style="left: 122px; top: 8px; filter: invert(0.3)"></div>
      <div class="s" style="left: 160px; top: 8px; filter: hue-rotate(90deg)"></div><div class="s" style="left: 198px; top: 8px; filter: hue-rotate(200deg)"></div>
      <div class="s" style="left: 8px; top: 62px"></div>
    </div>
"#;

fn view(_: Scope) -> Element {
    column().padding(20.0).child(
        stack()
            .width(132.0)
            .height(88.0)
            .bg(Color::hex(0x6a85b1))
            .opacity(0.6)
            .child(
                row()
                    .absolute()
                    .left(12.0)
                    .top(12.0)
                    .width(64.0)
                    .height(48.0)
                    .bg(Color::hex(0xcd3553)),
            )
            .child(
                row()
                    .absolute()
                    .left(48.0)
                    .top(28.0)
                    .width(64.0)
                    .height(48.0)
                    .bg(Color::hex(0x203966)),
            ),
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

fn blend_modes(_: Scope) -> Element {
    use BlendMode as B;
    let modes = [
        B::Normal,
        B::Multiply,
        B::Screen,
        B::Overlay,
        B::Darken,
        B::Lighten,
        B::ColorDodge,
        B::ColorBurn,
        B::HardLight,
        B::SoftLight,
        B::Difference,
        B::Exclusion,
        B::Hue,
        B::Saturation,
        B::Color,
        B::Luminosity,
    ];
    grid()
        .grid_columns([56.0; 4])
        .gap(4.0)
        .padding(4.0)
        .width(240.0)
        .align_content(Justify::Start)
        .justify(Justify::Start)
        .children(modes.map(|mode| {
            stack()
                .width(56.0)
                .height(36.0)
                .bg(linear_gradient(
                    90.0,
                    [
                        (0.0, Color::BLACK),
                        (0.35, Color::hex(0xe11d48)),
                        (0.7, Color::hex(0x22d3ee)),
                        (1.0, Color::WHITE),
                    ],
                ))
                .child(
                    at(0.0, 10.0, 56.0, 26.0)
                        .bg(linear_gradient(
                            180.0,
                            [Color::hex(0xf59e0b), Color::hex(0x4338ca)],
                        ))
                        .blend(mode),
                )
        }))
}

fn blurred(_: Scope) -> Element {
    let shape = |left, sigma| {
        stack()
            .absolute()
            .left(left)
            .top(20.0)
            .width(60.0)
            .height(60.0)
            .filter(Filter::Blur(sigma))
            .child(at(0.0, 0.0, 60.0, 60.0).bg(Color::hex(0xbe123c)))
            .child(
                at(14.0, 14.0, 32.0, 32.0)
                    .radius(16.0)
                    .bg(Color::hex(0xfde047)),
            )
    };
    stack()
        .width(240.0)
        .height(100.0)
        .child(shape(12.0, 1.0))
        .child(shape(90.0, 3.0))
        .child(shape(168.0, 9.0))
}

fn swatches(filters: [Filter; 6]) -> Element {
    let swatch = |left, top| {
        at(left, top, 32.0, 40.0).bg(linear_gradient(
            180.0,
            [Color::hex(0xb45309), Color::hex(0x38bdf8)],
        ))
    };
    stack()
        .width(240.0)
        .height(112.0)
        .bg(Color::hex(0xe2e8f0))
        .children(
            filters
                .into_iter()
                .enumerate()
                .map(|(i, f)| swatch(8.0 + 38.0 * i as f32, 8.0).filter(f)),
        )
        .child(swatch(8.0, 62.0))
}

fn adjust(_: Scope) -> Element {
    swatches([
        Filter::Brightness(0.4),
        Filter::Brightness(1.6),
        Filter::Contrast(0.3),
        Filter::Contrast(2.0),
        Filter::Saturate(0.2),
        Filter::Saturate(3.0),
    ])
}

fn recolor(_: Scope) -> Element {
    swatches([
        Filter::Grayscale(1.0),
        Filter::Grayscale(0.5),
        Filter::Invert(1.0),
        Filter::Invert(0.3),
        Filter::HueRotate(90f32.to_radians()),
        Filter::HueRotate(200f32.to_radians()),
    ])
}

fn chain(_: Scope) -> Element {
    let swatch = |left| {
        at(left, 18.0, 64.0, 60.0).radius(12.0).bg(linear_gradient(
            90.0,
            [
                Color::hex(0xdc2626),
                Color::hex(0x16a34a),
                Color::hex(0x2563eb),
            ],
        ))
    };
    stack()
        .width(240.0)
        .height(96.0)
        .child(swatch(10.0).filter([Filter::Grayscale(1.0), Filter::Brightness(1.5)]))
        .child(swatch(88.0).filter([
            Filter::Invert(1.0),
            Filter::HueRotate(90f32.to_radians()),
            Filter::Blur(2.0),
        ]))
        .child(swatch(166.0).filter([
            Filter::Saturate(3.0),
            Filter::Contrast(0.6),
            Filter::DropShadow {
                offset: Point::new(5.0, 6.0),
                blur: 2.0,
                color: Color::BLACK,
            },
        ]))
}

const BARS: [u32; 5] = [0xef4444, 0xfacc15, 0x22c55e, 0x38bdf8, 0xe879f9];

/// Colored bars on a dark ground, so that what lies over them shows.
fn bars() -> Element {
    stack()
        .width(240.0)
        .height(160.0)
        .bg(Color::hex(0x0f172a))
        .overflow(Overflow::Hidden)
        .children(
            BARS.iter()
                .enumerate()
                .map(|(i, &c)| at(8.0 + 48.0 * i as f32, 0.0, 34.0, 160.0).bg(Color::hex(c))),
        )
}

fn backdrop_blur(_: Scope) -> Element {
    let pane = |left, top, width| {
        at(left, top, width, 56.0)
            .backdrop_blur(6.0)
            .bg(Color::rgba8(255, 255, 255, 0x40))
    };
    bars()
        .child(pane(30.0, 20.0, 180.0).radius(20.0))
        .child(pane(70.0, 92.0, 100.0))
}

fn backdrop_colors(_: Scope) -> Element {
    let pane = |left| at(left, 24.0, 64.0, 72.0);
    stack()
        .width(240.0)
        .height(120.0)
        .children(
            [0xef4444, 0xfacc15, 0x22c55e, 0x38bdf8, 0x6366f1, 0xe879f9]
                .into_iter()
                .enumerate()
                .map(|(i, c)| at(40.0 * i as f32, 0.0, 40.0, 120.0).bg(Color::hex(c))),
        )
        .child(
            pane(12.0)
                .radius(16.0)
                .backdrop_filter(Filter::Grayscale(1.0)),
        )
        .child(pane(88.0).backdrop_filter(Filter::Invert(1.0)))
        .child(
            pane(164.0)
                .radius(32.0)
                .backdrop_filter([Filter::Brightness(0.5), Filter::Saturate(2.0)]),
        )
}

fn glass(_: Scope) -> Element {
    bars().child(at(30.0, 30.0, 180.0, 100.0).radius(34.0).glass(Glass {
        refraction: 18.0,
        thickness: 26.0,
        dispersion: 3.0,
        rim_light: 0.6,
        noise: 0.0,
    }))
}

fn noise(_: Scope) -> Element {
    stack()
        .width(240.0)
        .height(100.0)
        .bg(Color::hex(0x64748b))
        .child(at(20.0, 16.0, 90.0, 68.0).glass(Glass {
            noise: 0.08,
            ..Glass::default()
        }))
        .child(at(130.0, 16.0, 90.0, 68.0).glass(Glass {
            noise: 0.25,
            ..Glass::default()
        }))
}

fn isolation(_: Scope) -> Element {
    let group = |left, isolate| {
        row()
            .absolute()
            .left(left)
            .top(16.0)
            .width(100.0)
            .height(64.0)
            .isolate(isolate)
            .child(
                row()
                    .absolute()
                    .left(12.0)
                    .top(8.0)
                    .width(52.0)
                    .height(40.0)
                    .bg(Color::hex(0xefa878)),
            )
            .child(
                row()
                    .absolute()
                    .left(36.0)
                    .top(20.0)
                    .width(52.0)
                    .height(40.0)
                    .bg(Color::hex(0x8ccfa8))
                    .blend(BlendMode::Multiply),
            )
    };
    stack()
        .bg(Color::hex(0x829dba))
        .child(group(12.0, false))
        .child(group(128.0, true))
}

fn sepia(_: Scope) -> Element {
    let patch = |left, rgb| {
        row()
            .absolute()
            .left(left)
            .width(40.0)
            .height(56.0)
            .bg(Color::hex(rgb))
    };
    let plate = |left| {
        row()
            .absolute()
            .left(left)
            .top(12.0)
            .width(80.0)
            .height(56.0)
            .child(patch(0.0, 0x5084bc))
            .child(patch(40.0, 0x62a365))
    };
    stack()
        .child(plate(24.0).filter(Filter::Sepia(1.0)))
        .child(plate(116.0))
        .child(
            row()
                .absolute()
                .left(116.0)
                .top(36.0)
                .width(80.0)
                .height(40.0)
                .backdrop_filter(Filter::Sepia(0.7)),
        )
}

fn matrix(_: Scope) -> Element {
    let swap = RgbaMatrix::new([
        [0.0, 0.0, 1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0, 0.0],
    ]);
    let tint = RgbaMatrix::new([
        [0.4, 0.3, 0.1, 0.0, 0.1],
        [0.0, 0.8, 0.1, 0.1, 0.0],
        [0.2, 0.2, 0.2, 0.0, 0.3],
        [0.0, 0.0, 0.0, 0.7, 0.0],
    ]);
    // How much red there is over blue becomes the alpha.
    let mut key = RgbaMatrix::IDENTITY.rows();
    key[3] = [1.5, 0.0, -0.5, 0.0, 0.1];
    // Paints where nothing is, and nothing where something is.
    let flip = RgbaMatrix::new([
        [0.0, 0.0, 0.0, 0.0, 0.1],
        [0.0, 0.0, 0.0, 0.0, 0.4],
        [0.0, 0.0, 0.0, 0.0, 0.3],
        [0.0, 0.0, 0.0, -1.0, 1.0],
    ]);
    let at = |x: f32, y: f32, w: f32, h: f32| row().absolute().left(x).top(y).width(w).height(h);
    let plate = |x: f32| {
        let part = |color| row().width(24.0).bg(color);
        at(x, 12.0, 48.0, 36.0)
            .child(part(Color::hex(0x5084bc)))
            .child(part(Color::rgba8(0xf0, 0xa0, 0x50, 0x99)))
    };
    let bar = [0x5084bc, 0x62a365, 0xf0a050, 0x402030]
        .map(|color| row().width(56.0).bg(Color::hex(color)));
    stack()
        .child(plate(12.0).filter(Filter::Matrix(swap)))
        .child(plate(68.0).filter(Filter::Matrix(tint)))
        .child(plate(124.0).filter(Filter::Matrix(RgbaMatrix::new(key))))
        .child(
            at(180.0, 12.0, 48.0, 36.0)
                .child(at(12.0, 8.0, 24.0, 20.0).bg(Color::hex(0x5084bc)))
                .filter(Filter::Matrix(flip)),
        )
        .child(at(12.0, 56.0, 224.0, 36.0).children(bar))
        .child(at(24.0, 64.0, 88.0, 24.0).backdrop_filter(Filter::Matrix(swap)))
        .child(at(132.0, 64.0, 88.0, 24.0).backdrop_filter(Filter::Matrix(tint)))
}
