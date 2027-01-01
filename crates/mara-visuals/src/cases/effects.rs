use crate::{Case, case};
use mara_scene::effect::{EffectPixel, blend};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{Effect, Element};

const BACKGROUND: &str = r##"
<style>
.b { position:absolute; width:72px; height:48px; background:linear-gradient(90deg in srgb,#b74546,#2f6091) }
</style>
<div style="position:relative;width:240px;height:160px;background:#edf0e9">
  <div class="b" style="left:16px;top:16px;border-radius:16px"></div>
  <div class="b" style="left:104px;top:16px;border-radius:36px / 24px"></div>
  <div class="b" style="left:24px;top:92px;transform:rotate(14deg)"></div>
  <div class="b" style="left:128px;top:92px;transform:scale(1.25,.75)"></div>
</div>
"##;

const OVER: &str = r##"
<style>
.o { position:absolute; width:72px; height:48px; background:#d3ddd4; filter:invert(1) }
.o div { position:absolute; left:20px; top:12px; width:64px; height:24px; background:#b74546; border-radius:8px }
</style>
<div style="position:relative;width:240px;height:160px;background:#edf0e9">
  <div class="o" style="left:22px;top:16px;border-radius:16px"><div></div></div>
  <div style="position:absolute;left:120px;top:16px;width:60px;height:40px;overflow:hidden">
    <div class="o" style="left:-4px;top:-10px"><div></div></div>
  </div>
  <div class="o" style="left:24px;top:92px;transform:rotate(14deg)"><div></div></div>
  <div class="o" style="left:128px;top:92px;transform:scale(1.25,.75);opacity:.6"><div></div></div>
</div>
"##;

const BEHIND: &str = r##"
<style>
.p { position:absolute; width:72px; height:48px; backdrop-filter:invert(1) }
</style>
<div style="position:relative;width:240px;height:160px;background:linear-gradient(90deg in srgb,#b74546,#edf0e9)">
  <div style="position:absolute;left:0;top:30px;width:240px;height:20px;background:#2f6091"></div>
  <div style="position:absolute;left:0;top:106px;width:240px;height:20px;background:#55834d"></div>
  <div class="p" style="left:16px;top:16px;border-radius:16px"></div>
  <div class="p" style="left:104px;top:16px;border-radius:36px / 24px"></div>
  <div class="p" style="left:128px;top:92px;width:64px;transform:scale(1.25,.5);border-radius:8px"></div>
</div>
"##;

const NO_BROWSER: &str = "a browser has no program that moves the pixels of an element";

pub const CASES: &[Case] = &[
    case("effects-background", background, BACKGROUND),
    case("effects-background-125", background, BACKGROUND).scale(1.25),
    case("effects-over", over, OVER),
    case("effects-over-125", over, OVER).scale(1.25),
    case("effects-behind", behind, BEHIND),
    case("effects-behind-125", behind, BEHIND).scale(1.25),
    case("effects-waves", waves, "")
        .own(NO_BROWSER)
        .text()
        .prepare(scroll),
    case("effects-waves-125", waves, "")
        .own(NO_BROWSER)
        .text()
        .scale(1.25)
        .prepare(scroll),
];

fn ground() -> Element {
    stack().width(240.0).height(160.0).bg(Color::hex(0xedf0e9))
}

fn at(left: f32, top: f32, element: Element) -> Element {
    element.absolute().left(left).top(top)
}

/// From one color on the left to another on the right.
pub fn sweep() -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            return blend(params.from_color, params.to_color, at.uv.x);
        }",
    )
    .param("from_color", Color::hex(0xb74546))
    .param("to_color", Color::hex(0x2f6091))
    .cpu(|at| blend(at.color("from_color"), at.color("to_color"), at.uv.x))
}

/// Every color to its opposite.
pub fn invert() -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            let color = picture(at.pos);
            return vec4<f32>(vec3<f32>(1.0) - color.xyz, color.w);
        }",
    )
    .cpu(|at| {
        let c = at.picture(at.pos);
        Color::new(1.0 - c.r, 1.0 - c.g, 1.0 - c.b, c.a)
    })
}

/// Pushes rows to the side like water does.
pub fn wave(strength: f32) -> Effect {
    fn paint(at: &EffectPixel<'_>) -> Color {
        let shift = (at.pos.y * 0.3).sin() * at.number("strength");
        at.picture(Point::new(at.pos.x + shift, at.pos.y))
    }
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            let shift = sin(at.pos.y * 0.3) * params.strength;
            return picture(at.pos + vec2<f32>(shift, 0.0));
        }",
    )
    .param("strength", strength)
    .reach(6.0)
    .cpu(paint)
}

fn background(_: Scope) -> Element {
    let tile = || row().width(72.0).height(48.0).bg_effect(sweep());
    ground()
        .child(at(16.0, 16.0, tile().radius(16.0)))
        .child(at(104.0, 16.0, tile().ellipse()))
        .child(at(24.0, 92.0, tile().rotate(14.0)))
        .child(at(128.0, 92.0, tile().scale_xy(1.25, 0.75)))
}

fn over(_: Scope) -> Element {
    let tile = || {
        stack()
            .width(72.0)
            .height(48.0)
            .bg(Color::hex(0xd3ddd4))
            .effect(invert())
            .child(at(
                20.0,
                12.0,
                row()
                    .width(64.0)
                    .height(24.0)
                    .bg(Color::hex(0xb74546))
                    .radius(8.0),
            ))
    };
    ground()
        .child(at(22.0, 16.0, tile().radius(16.0)))
        .child(at(
            120.0,
            16.0,
            stack()
                .width(60.0)
                .height(40.0)
                .overflow(Overflow::Hidden)
                .child(at(-4.0, -10.0, tile())),
        ))
        .child(at(24.0, 92.0, tile().rotate(14.0)))
        .child(at(128.0, 92.0, tile().scale_xy(1.25, 0.75).opacity(0.6)))
}

fn behind(_: Scope) -> Element {
    let pane = || row().width(72.0).height(48.0).backdrop_effect(invert());
    let band = |top, color| {
        at(
            0.0,
            top,
            row().width(240.0).height(20.0).bg(Color::hex(color)),
        )
    };
    ground()
        .bg(linear_gradient(
            90.0,
            [Color::hex(0xb74546), Color::hex(0xedf0e9)],
        ))
        .child(band(30.0, 0x2f6091))
        .child(band(106.0, 0x55834d))
        .child(at(16.0, 16.0, pane().radius(16.0)))
        .child(at(104.0, 16.0, pane().ellipse()))
        // A browser does not smooth the edges of a turned one, see `waves` for that.
        .child(at(
            128.0,
            92.0,
            pane().width(64.0).scale_xy(1.25, 0.5).radius(8.0),
        ))
}

/// Over text with a child, scrolled and cut, turned, scaled up, read from the right, and on
/// what is behind a pane.
fn waves(_: Scope) -> Element {
    let card = |label: &str| {
        row()
            .width(84.0)
            .height(40.0)
            .gap(6.0)
            .padding(6.0)
            .radius(10.0)
            .bg(Color::hex(0x2f6091))
            .color(Color::WHITE)
            .align(Align::Center)
            .effect(wave(5.0))
            .child(row().size(16.0).radius(4.0).bg(Color::hex(0xe9b44c)))
            .child(text(label.to_owned()))
    };
    let pane = || {
        row()
            .width(56.0)
            .height(34.0)
            .radius(8.0)
            .border(1.0, Color::BLACK)
            .backdrop_effect(wave(5.0))
    };
    ground()
        .child(at(12.0, 10.0, card("Plain")))
        .child(at(
            124.0,
            10.0,
            column()
                .width(100.0)
                .height(44.0)
                .bg(Color::WHITE)
                .overflow_y(Overflow::Scroll)
                .scrollbar(false)
                .test_id("list")
                .child(row().width(40.0).height(14.0).shrink(0.0))
                .child(card("Scrolled").shrink(0.0))
                .child(row().width(40.0).height(40.0).shrink(0.0)),
        ))
        .child(at(12.0, 64.0, card("Turned").rotate(-16.0)))
        .child(at(
            124.0,
            68.0,
            card("\u{5e9}\u{5dc}\u{5d5}\u{5dd}").direction(Direction::RightToLeft),
        ))
        .child(at(150.0, 116.0, card("Large").scale(1.3)))
        .child(at(
            30.0,
            116.0,
            row().width(6.0).height(44.0).bg(Color::BLACK),
        ))
        .child(at(
            100.0,
            116.0,
            row().width(6.0).height(44.0).bg(Color::BLACK),
        ))
        .child(at(8.0, 120.0, pane()))
        .child(at(76.0, 124.0, pane().height(28.0).rotate(-16.0)))
}

fn scroll(app: &mut TestApp) {
    app.scroll(test_id("list"), -9.0);
    app.settle();
}
