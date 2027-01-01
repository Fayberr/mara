//! Finished effects that a browser has as SVG filters.

use crate::{Case, case};
use mara_ui::prelude::*;
use mara_ui::{Effect, Element, effects};

const GROW: &str = r##"
<svg width="0" height="0" style="position:absolute">
  <filter id="grown" x="-50%" y="-50%" width="200%" height="200%" color-interpolation-filters="sRGB">
    <feMorphology in="SourceAlpha" operator="dilate" radius="4"/><feOffset result="shape"/>
    <feFlood flood-color="#e9b44c"/><feComposite in2="shape" operator="in" result="under"/>
    <feMerge><feMergeNode in="under"/><feMergeNode in="SourceGraphic"/></feMerge></filter>
  <filter id="thin" x="-50%" y="-50%" width="200%" height="200%" color-interpolation-filters="sRGB">
    <feMorphology in="SourceAlpha" operator="erode" radius="4" result="shape"/>
    <feComposite in="SourceGraphic" in2="shape" operator="in"/></filter>
  <filter id="rim" x="-50%" y="-50%" width="200%" height="200%" color-interpolation-filters="sRGB">
    <feMorphology in="SourceAlpha" operator="erode" radius="4" result="shape"/>
    <feComposite in="SourceGraphic" in2="shape" operator="in" result="left"/>
    <feFlood flood-color="#e9b44c"/><feComposite in2="SourceAlpha" operator="in" result="under"/>
    <feMerge><feMergeNode in="under"/><feMergeNode in="left"/></feMerge></filter>
</svg>
<style>
.g { position:absolute; width:56px; height:40px; background:#2f6091; border-radius:12px }
.g div { position:absolute; left:40px; top:12px; width:32px; height:16px; background:#b74546 }
</style>
<div style="position:relative;width:240px;height:160px;background:#edf0e9">
  <div class="g" style="left:16px;top:20px;filter:url(#grown)"><div></div></div>
  <div class="g" style="left:136px;top:20px;border-radius:0;filter:url(#grown)"></div>
  <div class="g" style="left:16px;top:96px;filter:url(#thin)"><div></div></div>
  <div class="g" style="left:136px;top:96px;filter:url(#rim)"><div></div></div>
</div>
"##;

const GROW_TEXT: &str = r##"
<svg width="0" height="0" style="position:absolute">
  <filter id="grown" x="-50%" y="-50%" width="200%" height="200%" color-interpolation-filters="sRGB">
    <feMorphology in="SourceAlpha" operator="dilate" radius="4"/><feOffset result="shape"/>
    <feFlood flood-color="#b74546"/><feComposite in2="shape" operator="in" result="under"/>
    <feMerge><feMergeNode in="under"/><feMergeNode in="SourceGraphic"/></feMerge></filter>
</svg>
<div style="position:relative;width:240px;height:160px;background:#2f6091">
  <div style="position:absolute;left:24px;top:48px;font-size:48px;line-height:60px;font-weight:700;color:white;filter:url(#grown)">Mara &amp;</div>
</div>
"##;

/// A shape with round corners grows as the spread of a shadow does.
const GROW_ROUND: &str = r##"
<style>
.g { position:absolute; width:56px; height:40px; background:#2f6091; border-radius:12px; box-shadow:0 0 0 4px #e9b44c }
</style>
<div style="position:relative;width:240px;height:160px;background:#edf0e9">
  <div class="g" style="left:16px;top:20px"></div>
  <div class="g" style="left:136px;top:20px;width:40px;border-radius:20px"></div>
  <div class="g" style="left:16px;top:96px;box-shadow:0 0 0 1.6px #e9b44c"></div>
  <div class="g" style="left:136px;top:96px;transform:rotate(20deg)"></div>
</div>
"##;

/// A browser lights a turned element before it turns it, from a picture made smooth again.
const TURNED: &str = "Mara lights the pixels of the screen, also in a turned element";

/// The light is multiplied with the colors, and the highlight laid on top of them.
///
/// The flood in the first filter is invisible. Without it the browser takes the last row of the
/// shape to go on outside, where SVG has nothing, and straight edges catch no light.
const LIGHT: &str = r##"
<svg width="0" height="0" style="position:absolute">
  <filter id="hard" x="-30%" y="-30%" width="160%" height="160%" color-interpolation-filters="sRGB">
    <feFlood flood-opacity="0.001" result="room"/>
    <feMerge result="high"><feMergeNode in="room"/><feMergeNode in="SourceAlpha"/></feMerge>
    <feDiffuseLighting in="high" surfaceScale="3" diffuseConstant="1" lighting-color="white" result="light">
      <feDistantLight azimuth="225" elevation="45"/></feDiffuseLighting>
    <feComposite in="SourceGraphic" in2="light" operator="arithmetic" k1="1" result="lit"/>
    <feSpecularLighting in="high" surfaceScale="3" specularConstant="0.8" specularExponent="12" lighting-color="white" result="shine">
      <feDistantLight azimuth="225" elevation="45"/></feSpecularLighting>
    <feComposite in="shine" in2="lit" operator="atop"/></filter>
  <filter id="soft" x="-30%" y="-30%" width="160%" height="160%" color-interpolation-filters="sRGB">
    <feGaussianBlur in="SourceAlpha" stdDeviation="2" result="high"/>
    <feDiffuseLighting in="high" surfaceScale="8" diffuseConstant="1" lighting-color="#ffe0a0" result="light">
      <feDistantLight azimuth="300" elevation="50"/></feDiffuseLighting>
    <feComposite in="SourceGraphic" in2="light" operator="arithmetic" k1="1"/></filter>
  <filter id="shiny" x="-30%" y="-30%" width="160%" height="160%" color-interpolation-filters="sRGB">
    <feGaussianBlur in="SourceAlpha" stdDeviation="2" result="high"/>
    <feDiffuseLighting in="high" surfaceScale="8" diffuseConstant="1" lighting-color="#ffe0a0" result="light">
      <fePointLight x="14" y="6" z="30"/></feDiffuseLighting>
    <feComposite in="SourceGraphic" in2="light" operator="arithmetic" k1="1" result="lit"/>
    <feSpecularLighting in="high" surfaceScale="8" specularConstant="0.9" specularExponent="16" lighting-color="#ffe0a0" result="shine">
      <fePointLight x="14" y="6" z="30"/></feSpecularLighting>
    <feComposite in="shine" in2="lit" operator="atop"/></filter>
  <filter id="lamp" x="-30%" y="-30%" width="160%" height="160%" color-interpolation-filters="sRGB">
    <feGaussianBlur in="SourceAlpha" stdDeviation="2" result="high"/>
    <feDiffuseLighting in="high" surfaceScale="8" diffuseConstant="1" lighting-color="white" result="light">
      <fePointLight x="14" y="6" z="30"/></feDiffuseLighting>
    <feComposite in="SourceGraphic" in2="light" operator="arithmetic" k1="1"/></filter>
</svg>
<style>.g { position:absolute; width:80px; height:48px; background:#5f90c1; border-radius:14px }</style>
<div style="position:relative;width:240px;height:160px;background:#edf0e9">
  <div class="g" style="left:20px;top:20px;filter:url(#hard)"></div>
  <div class="g" style="left:140px;top:20px;filter:url(#soft)"></div>
  <div class="g" style="left:20px;top:92px;filter:url(#shiny)"></div>
  <div class="g" style="left:140px;top:92px;filter:url(#lamp)"></div>
</div>
"##;

pub const CASES: &[Case] = &[
    case("filters-grow", grow, GROW),
    case("filters-grow-125", grow, GROW).scale(1.25),
    case("filters-grow-text", grow_text, GROW_TEXT).text(),
    case("filters-grow-text-125", grow_text, GROW_TEXT)
        .text()
        .scale(1.25),
    case("filters-grow-round", grow_round, GROW_ROUND),
    case("filters-grow-round-125", grow_round, GROW_ROUND).scale(1.25),
    case("filters-light", light, LIGHT),
    case("filters-light-125", light_125, LIGHT).scale(1.25),
    case("filters-light-turned", light_turned, "")
        .own(TURNED)
        .text(),
    case("filters-light-turned-125", light_turned, "")
        .own(TURNED)
        .text()
        .scale(1.25),
];

fn ground(color: u32) -> Element {
    stack().width(240.0).height(160.0).bg(Color::hex(color))
}

fn at(left: f32, top: f32, element: Element) -> Element {
    element.absolute().left(left).top(top)
}

fn tile(effect: Effect) -> Element {
    row()
        .width(56.0)
        .height(40.0)
        .radius(12.0)
        .bg(Color::hex(0x2f6091))
        .effect(effect)
}

fn grow(_: Scope) -> Element {
    let amber = Color::hex(0xe9b44c);
    let square = |by, color| effects::grow(by, color).with("round", 0.0);
    let child = || {
        at(
            40.0,
            12.0,
            row().width(32.0).height(16.0).bg(Color::hex(0xb74546)),
        )
    };
    ground(0xedf0e9)
        .child(at(16.0, 20.0, tile(square(4.0, amber)).child(child())))
        .child(at(136.0, 20.0, tile(square(4.0, amber)).radius(0.0)))
        .child(at(
            16.0,
            96.0,
            tile(square(-4.0, Color::TRANSPARENT)).child(child()),
        ))
        .child(at(136.0, 96.0, tile(square(-4.0, amber)).child(child())))
}

fn grow_text(_: Scope) -> Element {
    let outline = effects::grow(4.0, Color::hex(0xb74546)).with("round", 0.0);
    ground(0x2f6091).child(at(
        24.0,
        48.0,
        text("Mara &")
            .font_size(48.0)
            .line_height(LineHeight::Px(60.0))
            .bold()
            .color(Color::WHITE)
            .effect(outline),
    ))
}

fn grow_round(_: Scope) -> Element {
    let outline = |by| effects::grow(by, Color::hex(0xe9b44c));
    ground(0xedf0e9)
        .child(at(16.0, 20.0, tile(outline(4.0))))
        .child(at(136.0, 20.0, tile(outline(4.0)).width(40.0).radius(20.0)))
        .child(at(16.0, 96.0, tile(outline(1.6))))
        .child(at(136.0, 96.0, tile(outline(4.0)).rotate(20.0)))
}

fn light(_: Scope) -> Element {
    lights(1.0)
}

fn light_125(_: Scope) -> Element {
    lights(1.25)
}

/// A browser counts `surfaceScale` in pixels of the screen and all other lengths in those of
/// the page, so at scale 1.25 its relief is flatter. Mara's looks the same at every scale, and
/// is given the flatter one here to compare the rest.
fn lights(scale: f32) -> Element {
    let warm = Color::hex(0xffe0a0);
    let plate = |effect: Effect| {
        row()
            .width(80.0)
            .height(48.0)
            .radius(14.0)
            .bg(Color::hex(0x5f90c1))
            .effect(effect)
    };
    let hard = effects::relief(3.0 / scale, 0.0)
        .with("diffuse", 1.0)
        .with("shine", 0.8)
        .with("sharpness", 12.0);
    let soft = effects::relief(8.0 / scale, 2.0)
        .with("diffuse", 1.0)
        .with("shine", 0.0)
        .with("angle", 300.0)
        .with("elevation", 50.0)
        .with("color", warm);
    let lamp = effects::lamp(8.0 / scale, 2.0, 30.0).with("light", Point::new(14.0, 6.0));
    let shiny = lamp
        .with("shine", 0.9)
        .with("sharpness", 16.0)
        .with("color", warm);
    ground(0xedf0e9)
        .child(at(20.0, 20.0, plate(hard)))
        .child(at(140.0, 20.0, plate(soft)))
        .child(at(20.0, 92.0, plate(shiny)))
        .child(at(140.0, 92.0, plate(lamp.with("shine", 0.0))))
}

fn light_turned(_: Scope) -> Element {
    let word = |effect: Effect| {
        text("Mara")
            .font_size(44.0)
            .line_height(LineHeight::Px(56.0))
            .bold()
            .color(Color::hex(0x5f90c1))
            .effect(effect)
    };
    let plate = |effect: Effect| {
        row()
            .width(72.0)
            .height(44.0)
            .radius(14.0)
            .bg(Color::hex(0xb74546))
            .effect(effect)
    };
    let lamp = effects::lamp(8.0, 2.0, 40.0).with("light", Point::new(30.0, 10.0));
    ground(0xedf0e9)
        .child(at(12.0, 12.0, word(effects::relief(6.0, 1.5))))
        .child(at(126.0, 12.0, word(effects::relief(-6.0, 1.5))))
        .child(at(
            24.0,
            92.0,
            plate(effects::relief(8.0, 2.0)).rotate(20.0),
        ))
        .child(at(140.0, 92.0, plate(lamp)))
}
