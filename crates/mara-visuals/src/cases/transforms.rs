use crate::{Case, Limits, case};
use mara_ui::prelude::*;

const GRAY: &str =
    "Mara antialiases mirrored glyphs in gray while Chromium keeps colored subpixel edges";
const HALF: &str =
    "scaled edges fall between pixels: Mara blends them, Chromium snaps them to whole pixels";
const SCALED: &str = "both draw scaled text sharply at its final size; hinting and the rounding of the baseline differ by up to one pixel";

const SKEW: &str = r#"
<style>
  .shear { position:absolute; left:32px; top:28px; width:72px; height:56px;
           background:#256357; overflow:hidden; transform-origin:0 0;
           transform:skew(22deg, -12deg) }
  .shear i { position:absolute; left:8px; top:24px; width:80px; height:16px; background:#ffd976 }
  .matrix { position:absolute; left:132px; top:32px; width:48px; height:40px;
            background:#963060; transform-origin:0 0;
            transform:translate(8px, 4px) rotate(15deg) scale(1.2) matrix(1,.2,-.25,1,6,2) }
</style>
<div class="shear"><i></i></div><div class="matrix"></div>
"#;

const FLIP: &str = r#"
<style>
  .card { position:absolute; width:72px; height:56px; top:32px;
          perspective:360px; perspective-origin:20% 30% }
  .card div { position:absolute; inset:0; backface-visibility:hidden }
  .front { background:#617f83 }
  .back { background:#855e76 }
  .card b { position:absolute; width:20px; height:12px; top:12px; left:12px; background:#e9ceb5 }
</style>
<div class="card" style="left:32px">
  <div class="front" style="transform:rotateY(35deg)"><b></b></div>
  <div class="back" style="transform:rotateY(215deg)"><b></b></div>
</div>
<div class="card" style="left:128px">
  <div class="front" style="transform:rotateY(145deg)"><b></b></div>
  <div class="back" style="transform:rotateY(325deg)"><b></b></div>
</div>
"#;

pub const CASES: &[Case] = &[
    case("transforms-card-flip", flipped_cards, FLIP).size(240, 120),
    case("transforms-card-flip-125", flipped_cards, FLIP)
        .size(240, 120)
        .scale(1.25),
    case("transforms-skew-matrix", skew_matrix, SKEW).size(240, 120),
    case("transforms-skew-matrix-125", skew_matrix, SKEW)
        .size(240, 120)
        .scale(1.25),
    case(
        "rotated-box-quarter-turn",
        view,
        r#"
    <div style="margin: 32px; width: 92px; height: 56px; transform: rotate(90deg);
                background: #347e64">
      <div style="position: absolute; left: 12px; top: 8px; width: 20px; height: 10px;
                  background: #f0bf68"></div>
    </div>
"#,
    )
    .size(156, 120),
    case(
        "transforms-shift-scale-rotate",
        shift_scale_rotate,
        r#"
        <style>.g { position: absolute; width: 44px; height: 30px; outline: 0; background: #cbd5e1 }
          .b { position: absolute; width: 44px; height: 30px; background: #4338ca }
          .b i { position: absolute; left: 4px; top: 4px; width: 12px; height: 8px; background: #fde047 }</style>
        <div style="position: relative; width: 240px; height: 160px">
          <div class="g" style="left: 20px; top: 20px"></div><div class="b" style="left: 20px; top: 20px; transform: translate(14px, 9px)"><i></i></div>
          <div class="g" style="left: 100px; top: 24px"></div><div class="b" style="left: 100px; top: 24px; transform: scale(1.5)"><i></i></div>
          <div class="g" style="left: 180px; top: 24px"></div><div class="b" style="left: 180px; top: 24px; transform: scale(0.5, 1.8)"><i></i></div>
          <div class="b" style="left: 24px; top: 104px; transform: rotate(30deg)"><i></i></div>
          <div class="b" style="left: 100px; top: 104px; border-radius: 10px; transform: rotate(-45deg)"><i></i></div>
          <div class="b" style="left: 176px; top: 104px; transform: translate(6px, -4px) rotate(12deg) scale(1.3)"><i></i></div>
        </div>
    "#,
    ),
    case(
        "transforms-origin",
        origin,
        r#"
        <style>.g { position: absolute; width: 56px; height: 36px; background: #cbd5e1 }
          .b { position: absolute; width: 56px; height: 36px; background: #0f766ec0 }</style>
        <div style="position: relative; width: 192px; height: 144px">
          <div class="g" style="left: 30px; top: 24px"></div><div class="b" style="left: 30px; top: 24px; transform-origin: 0 0; transform: rotate(25deg)"></div>
          <div class="g" style="left: 120px; top: 24px"></div><div class="b" style="left: 120px; top: 24px; transform-origin: 100% 100%; transform: rotate(25deg)"></div>
          <div class="g" style="left: 30px; top: 94px"></div><div class="b" style="left: 30px; top: 94px; transform-origin: 0 100%; transform: scale(1.6, 0.6)"></div>
          <div class="g" style="left: 120px; top: 94px"></div><div class="b" style="left: 120px; top: 94px; transform-origin: 25% 50%; transform: scale(0.5)"></div>
        </div>
    "#,
    )
    .size(192, 144)
    .scale(1.25)
    .loosen(
        Limits {
            off_pixels: 0.0078,
            mean: 0.32,
        },
        HALF,
    ),
    case(
        "transforms-tilt-3d",
        tilt,
        r#"
        <style>.b { position: absolute; top: 34px; width: 64px; height: 90px; background: #be123c }
          .b i { position: absolute; left: 8px; top: 10px; width: 48px; height: 30px; background: #fde047 }</style>
        <div style="position: relative; width: 240px; height: 160px">
          <div class="b" style="left: 10px; transform: perspective(200px) rotateY(40deg)"><i></i></div>
          <div class="b" style="left: 88px; transform: perspective(200px) rotateX(45deg)"><i></i></div>
          <div class="b" style="left: 166px; border-radius: 16px; transform: perspective(160px) rotateY(-35deg) rotateX(20deg)"><i></i></div>
        </div>
    "#,
    ),
    case(
        "transforms-scaled-text",
        scaled_text,
        r#"
        <style>.t { position: absolute; width: 80px; font-size: 14px; line-height: 20px; transform-origin: 0 0 }</style>
        <div style="position: relative; width: 240px; height: 140px">
          <div class="t" style="left: 8px; top: 8px">Normal text</div>
          <div class="t" style="left: 8px; top: 34px; transform: scale(2.5)">Bigger text</div>
          <div class="t" style="left: 8px; top: 92px; transform: scale(1.3)">A little bigger</div>
          <div class="t" style="left: 130px; top: 92px; transform: scale(0.7)">A little smaller</div>
        </div>
    "#,
    )
    .size(240, 140)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0445,
            mean: 2.25,
        },
        SCALED,
    ),
    case(
        "transforms-mirrored",
        mirrored,
        r#"
        <style>.t { position: absolute; width: 100px; height: 40px; font-size: 22px; line-height: 40px; background: #e2e8f0; text-align: left }</style>
        <div style="position: relative; width: 240px; height: 120px">
          <div class="t" style="left: 12px; top: 12px">Mirror Rg</div>
          <div class="t" style="left: 128px; top: 12px; transform: scale(-1, 1)">Mirror Rg</div>
          <div class="t" style="left: 12px; top: 66px; transform: scale(1, -1)">Mirror Rg</div>
          <div class="t" style="left: 128px; top: 66px; transform: scale(-1, -1)">Mirror Rg</div>
        </div>
    "#,
    )
    .size(240, 120)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.0673,
            mean: 2.31,
        },
        GRAY,
    ),
];

pub const FLAWS: &[Case] = &[];

fn view(_: Scope) -> Element {
    column().padding(32.0).child(
        stack()
            .width(92.0)
            .height(56.0)
            .rotate(90.0)
            .bg(Color::hex(0x347e64))
            .child(
                row()
                    .absolute()
                    .left(12.0)
                    .top(8.0)
                    .width(20.0)
                    .height(10.0)
                    .bg(Color::hex(0xf0bf68)),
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

fn marked(left: f32, top: f32) -> Element {
    stack()
        .absolute()
        .left(left)
        .top(top)
        .width(44.0)
        .height(30.0)
        .bg(Color::hex(0x4338ca))
        .child(at(4.0, 4.0, 12.0, 8.0).bg(Color::hex(0xfde047)))
}

fn shift_scale_rotate(_: Scope) -> Element {
    let ghost = |left, top| at(left, top, 44.0, 30.0).bg(Color::hex(0xcbd5e1));
    stack()
        .width(240.0)
        .height(160.0)
        .child(ghost(20.0, 20.0))
        .child(marked(20.0, 20.0).translate(14.0, 9.0))
        .child(ghost(100.0, 24.0))
        .child(marked(100.0, 24.0).scale(1.5))
        .child(ghost(180.0, 24.0))
        .child(marked(180.0, 24.0).scale_xy(0.5, 1.8))
        .child(marked(24.0, 104.0).rotate(30.0))
        .child(marked(100.0, 104.0).radius(10.0).rotate(-45.0))
        .child(
            marked(176.0, 104.0)
                .translate(6.0, -4.0)
                .rotate(12.0)
                .scale(1.3),
        )
}

fn origin(_: Scope) -> Element {
    let ghost = |left, top| at(left, top, 56.0, 36.0).bg(Color::hex(0xcbd5e1));
    let teal = |left, top| at(left, top, 56.0, 36.0).bg(Color::rgba8(0x0f, 0x76, 0x6e, 0xc0));
    stack()
        .width(192.0)
        .height(144.0)
        .child(ghost(30.0, 24.0))
        .child(teal(30.0, 24.0).transform_origin(0.0, 0.0).rotate(25.0))
        .child(ghost(120.0, 24.0))
        .child(teal(120.0, 24.0).transform_origin(1.0, 1.0).rotate(25.0))
        .child(ghost(30.0, 94.0))
        .child(
            teal(30.0, 94.0)
                .transform_origin(0.0, 1.0)
                .scale_xy(1.6, 0.6),
        )
        .child(ghost(120.0, 94.0))
        .child(teal(120.0, 94.0).transform_origin(0.25, 0.5).scale(0.5))
}

fn tilt(_: Scope) -> Element {
    let card = |left| {
        stack()
            .absolute()
            .left(left)
            .top(34.0)
            .width(64.0)
            .height(90.0)
            .bg(Color::hex(0xbe123c))
            .child(at(8.0, 10.0, 48.0, 30.0).bg(Color::hex(0xfde047)))
    };
    stack()
        .width(240.0)
        .height(160.0)
        .child(card(10.0).perspective(200.0).rotate_y(40.0))
        .child(card(88.0).perspective(200.0).rotate_x(45.0))
        .child(
            card(166.0)
                .radius(16.0)
                .perspective(160.0)
                .rotate_x(20.0)
                .rotate_y(-35.0),
        )
}

fn scaled_text(_: Scope) -> Element {
    let label = |content: &'static str, left, top| {
        text(content)
            .absolute()
            .left(left)
            .top(top)
            .width(80.0)
            .font_size(14.0)
            .line_height(LineHeight::Px(20.0))
            .transform_origin(0.0, 0.0)
    };
    stack()
        .width(240.0)
        .height(140.0)
        .child(label("Normal text", 8.0, 8.0))
        .child(label("Bigger text", 8.0, 34.0).scale(2.5))
        .child(label("A little bigger", 8.0, 92.0).scale(1.3))
        .child(label("A little smaller", 130.0, 92.0).scale(0.7))
}

fn mirrored(_: Scope) -> Element {
    let label = |left, top| {
        text("Mirror Rg")
            .absolute()
            .left(left)
            .top(top)
            .width(100.0)
            .height(40.0)
            .font_size(22.0)
            .line_height(LineHeight::Px(40.0))
            .bg(Color::hex(0xe2e8f0))
    };
    stack()
        .width(240.0)
        .height(120.0)
        .child(label(12.0, 12.0))
        .child(label(128.0, 12.0).scale_xy(-1.0, 1.0))
        .child(label(12.0, 66.0).scale_xy(1.0, -1.0))
        .child(label(128.0, 66.0).scale_xy(-1.0, -1.0))
}

fn skew_matrix(_: Scope) -> Element {
    stack()
        .child(
            at(32.0, 28.0, 72.0, 56.0)
                .bg(Color::hex(0x256357))
                .transform_origin(0.0, 0.0)
                .skew(22.0, -12.0)
                .overflow(Overflow::Hidden)
                .child(at(8.0, 24.0, 80.0, 16.0).bg(Color::hex(0xffd976))),
        )
        .child(
            at(132.0, 32.0, 48.0, 40.0)
                .bg(Color::hex(0x963060))
                .transform_origin(0.0, 0.0)
                .affine(Affine::new(1.0, 0.2, -0.25, 1.0, 6.0, 2.0))
                .rotate(10.0)
                .add_rotate(5.0)
                .add_translate(8.0, 4.0)
                .add_scale(1.2),
        )
}

fn flipped_cards(_: Scope) -> Element {
    let face = |left, angle, color| {
        at(left, 32.0, 72.0, 56.0)
            .bg(Color::hex(color))
            .perspective(360.0)
            .perspective_origin(0.2, 0.3)
            .rotate_y(angle)
            .backface_hidden(true)
            .child(at(12.0, 12.0, 20.0, 12.0).bg(Color::hex(0xe9ceb5)))
    };
    stack()
        .child(face(32.0, 35.0, 0x617f83))
        .child(face(32.0, 215.0, 0x855e76))
        .child(face(128.0, 145.0, 0x617f83))
        .child(face(128.0, 325.0, 0x855e76))
}
