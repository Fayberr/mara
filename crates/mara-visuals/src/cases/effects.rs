use crate::{Case, case};
use mara_scene::effect::{EffectPixel, blend};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{Effect, EffectImage, Element, effects};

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

const STREAK: &str = r##"
<svg width="0" height="0" style="position:absolute">
  <filter id="across" x="-50%" y="-50%" width="200%" height="200%" color-interpolation-filters="sRGB">
    <feGaussianBlur stdDeviation="5 0"/></filter>
  <filter id="down" x="-50%" y="-50%" width="200%" height="200%" color-interpolation-filters="sRGB">
    <feGaussianBlur stdDeviation="0 3"/></filter>
</svg>
<style>
.s { position:absolute; width:64px; height:64px; background:#2f6091 }
.s div { position:absolute; left:16px; top:16px; width:32px; height:32px; background:#e9b44c }
</style>
<div style="position:relative;width:240px;height:160px;background:#edf0e9">
  <div class="s" style="left:32px;top:48px;filter:url(#across)"><div></div></div>
  <div class="s" style="left:144px;top:48px;filter:url(#down)"><div></div></div>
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
    case("effects-images", images, "").own(NO_BROWSER),
    case("effects-images-125", images, "")
        .own(NO_BROWSER)
        .scale(1.25),
    case("effects-streak", streaks, STREAK),
    case("effects-streak-125", streaks, STREAK).scale(1.25),
    case("effects-finished", finished, "")
        .own(NO_BROWSER)
        .text(),
    case("effects-finished-125", finished, "")
        .own(NO_BROWSER)
        .text()
        .scale(1.25),
    case("effects-mesh", mesh, "").own("a browser only fakes it with blurred circles"),
    case("effects-mesh-125", mesh, "")
        .own("a browser only fakes it with blurred circles")
        .scale(1.25),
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

/// Two small pictures: a mark of four colors with one transparent pixel in three, and a ramp.
fn pictures() -> [Image; 2] {
    let colors = [0xffb7_4546, 0xff2f_6091, 0, 0xffe9_b44c_u32];
    let mark: Vec<u32> = (0..12).map(|i| colors[(i + i / 4) % 4]).collect();
    let ramp: Vec<u32> = (0..8).map(|i| 0xff00_0000 | (i * 0x24_2424)).collect();
    let image = |width, height, pixels: Vec<u32>| {
        Image::from_premul_bgra8(width, height, pixels.into()).expect("all pixels of its size")
    };
    [image(4, 3, mark), image(8, 1, ramp)]
}

/// Smooth, sharp, repeated, and one picture that says where another shows.
fn images(_: Scope) -> Element {
    fn show(at: &EffectPixel<'_>) -> Color {
        let zoom = at.number("zoom");
        at.image(0, Point::new(at.uv.x * zoom - 0.25, at.uv.y * zoom - 0.25))
    }
    fn through(at: &EffectPixel<'_>) -> Color {
        let color = at.image(0, Point::new(at.pos.x / 24.0, at.pos.y / 18.0));
        let light = at.image(1, at.uv).r;
        Color::new(color.r, color.g, color.b, color.a * light)
    }
    let show = |image: EffectImage| {
        Effect::new(
            "fn paint(at: Place) -> vec4<f32> {
                return image(0, at.uv * params.zoom - vec2<f32>(0.25));
            }",
        )
        .param("zoom", 1.5)
        .image(image)
        .cpu(show)
    };
    let [mark, ramp] = pictures();
    let mark = || EffectImage::new(mark.clone());
    let tile = || row().width(72.0).height(54.0);
    ground()
        .child(at(8.0, 16.0, tile().bg_effect(show(mark()))))
        .child(at(84.0, 16.0, tile().bg_effect(show(mark().sharp()))))
        .child(at(
            160.0,
            16.0,
            tile().bg_effect(show(mark().repeat()).with("zoom", 4.0)),
        ))
        .child(at(
            20.0,
            88.0,
            tile()
                .rotate(10.0)
                .bg_effect(show(mark().sharp().repeat()).with("zoom", 4.0)),
        ))
        .child(at(
            120.0,
            88.0,
            row().width(100.0).height(54.0).radius(12.0).bg_effect(
                Effect::new(
                    "fn paint(at: Place) -> vec4<f32> {
                        let color = image(0, at.pos / vec2<f32>(24.0, 18.0));
                        return vec4<f32>(color.xyz, color.w * image(1, at.uv).x);
                    }",
                )
                .image(mark().sharp().repeat())
                .image(ramp)
                .cpu(through),
            ),
        ))
}

fn streaks(_: Scope) -> Element {
    let tile = |effect: Effect| {
        stack()
            .size(64.0)
            .bg(Color::hex(0x2f6091))
            .effect(effect)
            .child(at(16.0, 16.0, row().size(32.0).bg(Color::hex(0xe9b44c))))
    };
    ground()
        .child(at(32.0, 48.0, tile(effects::streak(5.0))))
        .child(at(
            144.0,
            48.0,
            tile(effects::streak(3.0).with("angle", 90.0)),
        ))
}

/// A ripple, a dissolving card with a glowing edge, a bent one, and a slanted streak.
fn finished(_: Scope) -> Element {
    let card = |label: &str, effect: Effect| {
        row()
            .width(96.0)
            .height(56.0)
            .gap(8.0)
            .radius(10.0)
            .bg(linear_gradient(
                135.0,
                [Color::hex(0x2f6091), Color::hex(0x55834d)],
            ))
            .color(Color::WHITE)
            .center()
            .effect(effect)
            .child(row().size(16.0).bg(Color::hex(0xe9b44c)))
            .child(text(label.to_owned()))
    };
    let ripple = effects::ripple(6.0)
        .with("center", (30.0, 28.0))
        .with("radius", 34.0);
    let dissolve = effects::dissolve()
        .with("amount", 0.45)
        .with("edge", Color::hex(0xff7a1a));
    ground()
        .child(at(16.0, 16.0, card("Ripple", ripple)))
        .child(at(128.0, 16.0, card("Dissolve", dissolve)))
        .child(at(16.0, 88.0, card("Distort", effects::distort(10.0))))
        .child(at(
            128.0,
            88.0,
            card("Streak", effects::streak(3.0).with("angle", 30.0)),
        ))
}

fn mesh(_: Scope) -> Element {
    let colors = effects::mesh_gradient([
        ((0.0, 0.0), Color::hex(0x1e3a8a)),
        ((1.0, 0.1), Color::hex(0xf472b6)),
        ((0.5, 0.5), Color::hex(0x22d3ee)),
        ((0.1, 1.0), Color::hex(0xfbbf24)),
        ((1.0, 1.0), Color::hex(0x7c3aed)),
    ]);
    ground().child(at(
        16.0,
        16.0,
        row()
            .width(208.0)
            .height(128.0)
            .radius(20.0)
            .bg_effect(colors),
    ))
}
