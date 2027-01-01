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

pub const CASES: &[Case] = &[
    case("filters-grow", grow, GROW),
    case("filters-grow-125", grow, GROW).scale(1.25),
    case("filters-grow-text", grow_text, GROW_TEXT).text(),
    case("filters-grow-text-125", grow_text, GROW_TEXT)
        .text()
        .scale(1.25),
    case("filters-grow-round", grow_round, GROW_ROUND),
    case("filters-grow-round-125", grow_round, GROW_ROUND).scale(1.25),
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
