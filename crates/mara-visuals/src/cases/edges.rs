//! Outlines, border styles, border fills and frames.

use crate::{Case, Limits, case};
use mara_ui::prelude::*;

pub(super) const EDGE: &str = "Mara and Skia compute the coverage of curved edges slightly differently; the outlines match at 8x";
/// For pictures that are mostly thin curves.
pub(super) const CURVES: Limits = Limits {
    off_pixels: 0.0028,
    mean: 0.3,
};
/// For several curves of strong contrast inside each other.
const NESTED: Limits = Limits {
    off_pixels: 0.0038,
    mean: 0.3,
};

const OUTLINES: &str = r#"
    <style>.b { position: absolute; box-sizing: border-box; width: 44px; height: 36px; background: #fde68a }</style>
    <div style="position: relative; width: 240px; height: 140px; background: #f8fafc">
      <div class="b" style="left: 16px; top: 18px; outline: 2px solid #2563eb; outline-offset: 3px"></div>
      <div class="b" style="left: 96px; top: 18px; border-radius: 10px; border: 2px solid #92400e; outline: 3px solid #2563eb; outline-offset: 6px"></div>
      <div class="b" style="left: 176px; top: 18px; border-radius: 999px; outline: 2px solid #dc2626"></div>
      <div class="b" style="left: 16px; top: 86px; border-radius: 12px; outline: 2px solid #111827; outline-offset: -6px"></div>
      <div class="b" style="left: 96px; top: 86px; border-radius: 4px 20px; outline: 6px double #16a34a; outline-offset: 4px"></div>
      <div class="b" style="left: 176px; top: 86px; outline: 3px dashed #7c3aed; outline-offset: 5px"></div>
    </div>
"#;

const FILLS: &str = r#"
    <style>.b { position: absolute; box-sizing: border-box; width: 64px; height: 56px }</style>
    <div style="position: relative; width: 240px; height: 76px; background: #0f172a">
      <div class="b" style="left: 12px; top: 10px; border: 4px solid #0000; border-radius: 16px;
        background: linear-gradient(#1e293b, #1e293b) padding-box, linear-gradient(135deg, #22d3ee, #a855f7) border-box"></div>
      <div class="b" style="left: 88px; top: 10px; border: solid #0000; border-width: 2px 8px 10px 4px; border-radius: 24px;
        background: linear-gradient(#1e293b, #1e293b) padding-box, linear-gradient(90deg, #facc15, #ef4444) border-box"></div>
      <div class="b" style="left: 164px; top: 10px; border: 6px solid #0000;
        background: linear-gradient(#1e293b, #1e293b) padding-box, conic-gradient(#22c55e, #3b82f6, #22c55e) border-box"></div>
    </div>
"#;

const CARVED: &str = r#"
    <style>.b { position: absolute; box-sizing: border-box; width: 64px; height: 48px; background: #f1f5f9 }</style>
    <div style="position: relative; width: 240px; height: 172px; background: #ffffff">
      <div class="b" style="left: 12px; top: 8px; border: 6px double #1d4ed8"></div>
      <div class="b" style="left: 88px; top: 8px; border: 9px double #1d4ed8; border-radius: 20px"></div>
      <div class="b" style="left: 164px; top: 8px; border: double #1d4ed8; border-width: 3px 12px 6px 9px; border-radius: 20px"></div>
      <div class="b" style="left: 12px; top: 64px; border: 8px groove #0891b2"></div>
      <div class="b" style="left: 88px; top: 64px; border: 8px ridge #0891b2; border-radius: 16px"></div>
      <div class="b" style="left: 164px; top: 64px; border: groove #0891b2; border-width: 4px 12px 8px 6px; border-radius: 20px"></div>
      <div class="b" style="left: 12px; top: 120px; border: 5px inset #94a3b8"></div>
      <div class="b" style="left: 88px; top: 120px; border: 5px outset #94a3b8; border-radius: 14px"></div>
      <div class="b" style="left: 164px; top: 120px; border: 5px outset #000000"></div>
    </div>
"#;

const SQUEEZED: &str = "where a part is made smaller the browser blends other pixels of the picture; at 1.25 the hard pixels of one frame are 2.5 wide and those that fall on a half go the other way, and tiles lie on whole pixels";
const HALVES: Limits = Limits {
    off_pixels: 0.0125,
    mean: 0.7,
};

const FRAMES: &str = r#"
    <style>.b { position: absolute; box-sizing: border-box; border: 10px solid #0000; border-image: url(assets/borders-frame.png) 10 fill }</style>
    <div style="position: relative; width: 240px; height: 140px; background: #ffffff">
      <div class="b" style="left: 8px; top: 8px; width: 68px; height: 52px"></div>
      <div class="b" style="left: 88px; top: 8px; width: 68px; height: 52px; border-image-repeat: repeat"></div>
      <div class="b" style="left: 168px; top: 12px; width: 60px; height: 44px; background: #dcfce7; border-image: url(assets/borders-frame.png) 10 / 10px / 4px"></div>
      <div class="b" style="left: 8px; top: 72px; width: 64px; height: 56px; border-width: 20px; image-rendering: pixelated"></div>
      <div class="b" style="left: 88px; top: 72px; width: 68px; height: 56px; border-width: 4px 12px 20px 8px"></div>
      <div class="b" style="left: 168px; top: 72px; width: 64px; height: 60px; border-image: url(assets/borders-frame.png) 10 round"></div>
    </div>
"#;

/// The browser cannot move the dashes of a border, so it draws them as lines around a
/// rectangle.
const DASHES: &str = r##"
    <svg width="240" height="76" viewBox="0 0 240 76" fill="none" style="display: block">
      <rect x="14" y="12" width="96" height="52" stroke="#2563eb" stroke-width="4" pathLength="300"
        stroke-dasharray="8 4" stroke-dashoffset="-5"/>
      <rect x="132" y="12" width="96" height="52" rx="12" stroke="#2563eb" stroke-width="4" pathLength="276"
        stroke-dasharray="8 4" stroke-dashoffset="-5"/>
    </svg>
"##;

pub const CASES: &[Case] = &[
    case("borders-frame", frames, FRAMES)
        .size(240, 140)
        .loosen(CURVES, SQUEEZED),
    case("borders-frame-125", frames, FRAMES)
        .size(240, 140)
        .scale(1.25)
        .loosen(HALVES, SQUEEZED),
    case("borders-fill", fills, FILLS)
        .size(240, 76)
        .loosen(CURVES, EDGE),
    case("borders-fill-125", fills, FILLS)
        .size(240, 76)
        .scale(1.25)
        .loosen(CURVES, EDGE),
    case("borders-carved", carved, CARVED)
        .size(240, 172)
        .loosen(NESTED, EDGE),
    case("borders-carved-125", carved, CARVED)
        .size(240, 172)
        .scale(1.25)
        .loosen(NESTED, EDGE),
    case("borders-moved-dashes", moved_dashes, DASHES)
        .size(240, 76)
        .loosen(CURVES, EDGE),
    case("borders-outline", outlines, OUTLINES)
        .size(240, 140)
        .loosen(CURVES, EDGE),
    case("borders-outline-125", outlines, OUTLINES)
        .size(240, 140)
        .scale(1.25)
        .loosen(CURVES, EDGE),
];

pub(super) fn at(left: f32, top: f32, width: f32, height: f32) -> Element {
    row()
        .absolute()
        .left(left)
        .top(top)
        .width(width)
        .height(height)
}

fn outlines(_: Scope) -> Element {
    let tile = |left, top| at(left, top, 44.0, 36.0).bg(Color::hex(0xfde68a));
    let blue = Color::hex(0x2563eb);
    stack()
        .width(240.0)
        .height(140.0)
        .bg(Color::hex(0xf8fafc))
        .child(tile(16.0, 18.0).outline_with(Outline::new(2.0, blue).offset(3.0)))
        .child(
            tile(96.0, 18.0)
                .radius(10.0)
                .border(2.0, Color::hex(0x92400e))
                .outline_with(Outline::new(3.0, blue).offset(6.0)),
        )
        .child(
            tile(176.0, 18.0)
                .rounded_full()
                .outline_with((2.0, Color::hex(0xdc2626))),
        )
        .child(
            tile(16.0, 86.0)
                .radius(12.0)
                .outline_with(Outline::new(2.0, Color::hex(0x111827)).offset(-6.0)),
        )
        .child(
            tile(96.0, 86.0)
                .radius(Corners::new(4.0, 20.0, 4.0, 20.0))
                .outline_with(
                    Outline::new(6.0, Color::hex(0x16a34a))
                        .offset(4.0)
                        .style(BorderStyle::Double),
                ),
        )
        .child(
            tile(176.0, 86.0).outline_with(
                Outline::new(3.0, Color::hex(0x7c3aed))
                    .offset(5.0)
                    .style(BorderStyle::Dashed),
            ),
        )
}

fn fills(_: Scope) -> Element {
    let tile = |left| at(left, 10.0, 64.0, 56.0).bg(Color::hex(0x1e293b));
    let two = |angle, from, to| linear_gradient(angle, [Color::hex(from), Color::hex(to)]);
    let green = Color::hex(0x22c55e);
    stack()
        .width(240.0)
        .height(76.0)
        .bg(Color::hex(0x0f172a))
        .child(
            tile(12.0)
                .radius(16.0)
                .border_width(4.0)
                .border_fill(two(135.0, 0x22d3ee, 0xa855f7)),
        )
        .child(
            tile(88.0)
                .radius(24.0)
                .border_width((2.0, 8.0, 10.0, 4.0))
                .border_fill(two(90.0, 0xfacc15, 0xef4444)),
        )
        .child(
            tile(164.0)
                .border_width(6.0)
                .border_fill(conic_gradient(0.0, [green, Color::hex(0x3b82f6), green])),
        )
}

fn carved(_: Scope) -> Element {
    use BorderStyle as S;
    let tile = |left, top, widths: Edges, color, style: BorderStyle, radius: f32| {
        at(left, top, 64.0, 48.0)
            .bg(Color::hex(0xf1f5f9))
            .border_width(widths)
            .border_color(Color::hex(color))
            .border_style(style)
            .radius(radius)
    };
    let (blue, teal) = (0x1d4ed8, 0x0891b2);
    stack()
        .width(240.0)
        .height(172.0)
        .bg(Color::WHITE)
        .child(tile(12.0, 8.0, 6.0.into(), blue, S::Double, 0.0))
        .child(tile(88.0, 8.0, 9.0.into(), blue, S::Double, 20.0))
        .child(tile(
            164.0,
            8.0,
            (3.0, 12.0, 6.0, 9.0).into(),
            blue,
            S::Double,
            20.0,
        ))
        .child(tile(12.0, 64.0, 8.0.into(), teal, S::Groove, 0.0))
        .child(tile(88.0, 64.0, 8.0.into(), teal, S::Ridge, 16.0))
        .child(tile(
            164.0,
            64.0,
            (4.0, 12.0, 8.0, 6.0).into(),
            teal,
            S::Groove,
            20.0,
        ))
        .child(tile(12.0, 120.0, 5.0.into(), 0x94a3b8, S::Inset, 0.0))
        .child(tile(88.0, 120.0, 5.0.into(), 0x94a3b8, S::Outset, 14.0))
        .child(tile(164.0, 120.0, 5.0.into(), 0, S::Outset, 0.0))
}

fn moved_dashes(_: Scope) -> Element {
    let tile = |left, radius: f32| {
        at(left, 10.0, 100.0, 56.0)
            .border(4.0, Color::hex(0x2563eb))
            .border_style(BorderStyle::Dashed)
            .border_dash_offset(5.0 / 12.0)
            .radius(radius)
    };
    stack()
        .width(240.0)
        .height(76.0)
        .child(tile(12.0, 0.0))
        .child(tile(130.0, 14.0))
}

fn frames(_: Scope) -> Element {
    let path = crate::reference::root().join("assets/borders-frame.png");
    let picture = crate::image::Picture::load(&path).unwrap_or_else(|error| panic!("{error}"));
    let picture = Image::new(ImageId(1), picture.size, 0, picture.pixels);
    let frame = || Frame::new(picture.clone(), 10.0);
    let tile = |left, top, width, height| at(left, top, width, height);
    stack()
        .width(240.0)
        .height(140.0)
        .bg(Color::WHITE)
        .child(tile(8.0, 8.0, 68.0, 52.0).frame(frame()))
        .child(tile(88.0, 8.0, 68.0, 52.0).frame(frame().repeat(Repeat::Tile)))
        .child(
            tile(168.0, 12.0, 60.0, 44.0)
                .bg(Color::hex(0xdcfce7))
                .frame(frame().hollow().outset(4.0)),
        )
        .child(
            tile(8.0, 72.0, 64.0, 56.0)
                .border_width(20.0)
                .frame(frame().sharp()),
        )
        .child(
            tile(88.0, 72.0, 68.0, 56.0)
                .border_width((4.0, 12.0, 20.0, 8.0))
                .frame(frame()),
        )
        .child(tile(168.0, 72.0, 64.0, 60.0).frame(frame().hollow().repeat(Repeat::Round)))
}
