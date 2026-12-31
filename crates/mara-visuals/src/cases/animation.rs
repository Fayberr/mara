use crate::{Case, Limits, case};
use mara_testing::TestApp;
use mara_ui::prelude::*;
use mara_widgets::spinner;

pub const CASES: &[Case] = &[
    case("animation-halfway", view, r#"
    <style>@keyframes slide { from { transform: translateX(0) } to { transform: translateX(80px) } }</style>
    <div style="margin: 20px; width: 40px; height: 32px; background: #be4b30;
                animation: slide 1s linear -500ms both paused"></div>
"#)
    .size(160, 76)
    .prepare(halfway)
    .animation(),
    case("animation-transition", transition, r#"
    <style>
      div div { animation-duration: 1s; animation-timing-function: linear; animation-delay: -500ms;
                animation-fill-mode: both; animation-play-state: paused }
      @keyframes a { from { width: 40px; background: #dc2626; border-radius: 2px }
                     to { width: 180px; background: #2563eb; border-radius: 14px } }
      @keyframes b { from { transform: translateX(0) rotate(0deg) } to { transform: translateX(130px) rotate(90deg) } }
      @keyframes c { from { height: 12px; background: rgba(22,163,74,.2) } to { height: 44px; background: rgba(147,51,234,.9) } }
    </style>
    <div style="padding: 14px 18px; display: flex; flex-direction: column; align-items: flex-start; gap: 10px">
      <div style="height: 28px; animation-name: a"></div>
      <div style="width: 32px; height: 24px; background: #0f766e; animation-name: b"></div>
      <div style="width: 90px; animation-name: c"></div>
    </div>
"#)
    .scale(1.25)
    .loosen(
        Limits {
            off_pixels: 0.0025,
            mean: 0.15,
        },
        "same shapes, checked at 9x: slanted and round edge pixels get coverage up to 100 levels \
         apart from the two rasterizers, about 120 pixels",
    )
    .prepare(click_and_half)
    .animation(),
    case("animation-springs", springs, "")
        .prepare(springs_at_150)
        .animation()
        .own("CSS has no spring timing to compare a moment with"),
    case("animation-curves", curves, r#"
    <style>
      .b { width: 24px; height: 16px; border-radius: 4px; background: #7c3aed; margin-bottom: 8px;
           animation: m 1s -700ms both paused }
      @keyframes m { from { transform: translateX(0) } to { transform: translateX(160px) } }
    </style>
    <div style="padding: 10px 14px">
      <div class="b" style="animation-timing-function: linear"></div>
      <div class="b" style="animation-timing-function: ease"></div>
      <div class="b" style="animation-timing-function: ease-in"></div>
      <div class="b" style="animation-timing-function: ease-out"></div>
      <div class="b" style="animation-timing-function: ease-in-out"></div>
      <div class="b" style="animation-timing-function: cubic-bezier(.34, 1.56, .64, 1)"></div>
    </div>
"#)
    .prepare(click_at_700)
    .animation(),
    case("animation-repeat", repeat, r#"
    <style>
      .b { width: 24px; height: 14px; background: #0369a1; margin-bottom: 6px; animation: m 1s linear both paused }
      @keyframes m { from { transform: translateX(0) } to { transform: translateX(160px) } }
    </style>
    <div style="padding: 10px 14px">
      <div class="b" style="animation-iteration-count: infinite; animation-delay: -2300ms"></div>
      <div class="b" style="animation-iteration-count: 5; animation-direction: alternate; animation-delay: -2300ms"></div>
      <div class="b" style="animation-iteration-count: 2; animation-direction: alternate; animation-delay: -2300ms"></div>
      <div class="b" style="animation-iteration-count: 2; animation-delay: -2300ms"></div>
      <div class="b" style="animation-delay: -300ms"></div>
      <div class="b" style="animation-delay: 700ms"></div>
      <div class="b" style="animation-duration: 1500ms; animation-iteration-count: infinite; animation-direction: alternate; animation-delay: -2300ms"></div>
    </div>
"#)
    .prepare(to_2300)
    .animation(),
    case("animation-appear", appear, r#"
    <style>
      .b { width: 60px; height: 50px; border-radius: 8px; animation: 1s linear -500ms both paused }
      @keyframes in { from { opacity: 0; transform: translate(-40px, 0) } to { opacity: 1; transform: translate(0, 0) } }
      @keyframes out { from { opacity: 1; transform: translate(0, 0) scale(1) } to { opacity: 0; transform: translate(0, 30px) scale(.5) } }
    </style>
    <div style="display: flex; padding: 40px 20px; gap: 40px">
      <div style="width: 80px; height: 60px; padding-left: 20px"><div class="b" style="background: #16a34a; animation-name: in"></div></div>
      <div style="width: 80px; height: 60px"><div class="b" style="background: #dc2626; animation-name: out"></div></div>
    </div>
"#)
    .prepare(click_and_half)
    .animation(),
    case("animation-list-glide", glide, r#"
    <div style="position: relative; width: 240px; height: 160px">
      <div style="position: absolute; left: 20px; top: 40px; width: 100px; height: 22px; background: #2563eb"></div>
      <div style="position: absolute; left: 20px; top: 36px; width: 150px; height: 30px; background: #16a34a"></div>
      <div style="position: absolute; left: 20px; top: 42px; width: 60px; height: 18px; background: #dc2626"></div>
    </div>
"#)
    .prepare(click_and_half)
    .animation(),
    case("animation-stagger", stagger, r#"
    <style>
      .b { width: 30px; height: 16px; border-radius: 8px; background: #be185d; margin-bottom: 8px;
           animation: m 600ms ease-out both paused }
      @keyframes m { from { transform: translateX(0); opacity: .2 } to { transform: translateX(150px); opacity: 1 } }
    </style>
    <div style="padding: 10px 20px">
      <div class="b" style="animation-delay: -500ms"></div>
      <div class="b" style="animation-delay: -400ms"></div>
      <div class="b" style="animation-delay: -300ms"></div>
      <div class="b" style="animation-delay: -200ms"></div>
      <div class="b" style="animation-delay: -100ms"></div>
      <div class="b" style="animation-delay: 0ms"></div>
    </div>
"#)
    .prepare(click_and_half)
    .animation(),
    case("animation-typing", typing, r#"
    <div style="padding: 16px; display: flex; flex-direction: column; gap: 12px">
      <div style="height: 20px; line-height: 20px">Hello, wo</div>
      <div style="height: 40px; line-height: 40px; font-size: 32px; font-variant-numeric: tabular-nums">500</div>
      <div style="width: 200px; height: 20px; border-radius: 10px; background: #e2e8f0; overflow: hidden">
        <div style="width: 60px; height: 20px; transform: translateX(70px);
                    background: linear-gradient(90deg, #e2e8f0, #94a3b8, #e2e8f0)"></div>
      </div>
    </div>
"#)
    .text()
    .prepare(click_and_half)
    .animation(),
    case("animation-spinner", spinners, "")
        .prepare(to_300)
        .animation()
        .own("the spinner is a widget with Mara's own look"),
    case("animation-pointer", pointer, r#"
    <div style="position: relative; width: 240px; height: 160px">
      <div style="position: absolute; left: 152px; top: 80px; width: 36px; height: 24px; border-radius: 6px; background: #0f766e"></div>
      <div style="position: absolute; left: 0; top: 140px; width: 170px; height: 10px; background: #f59e0b"></div>
    </div>
"#)
    .scale(1.25)
    .prepare(follow_pointer),
    case("animation-reduced-motion", reduced, r#"
    <div style="padding: 20px; display: flex; flex-direction: column; gap: 14px">
      <div style="width: 30px; height: 24px; background: #2563eb; transform: translateX(150px)"></div>
      <div style="width: 30px; height: 24px; background: #dc2626"></div>
      <div style="width: 30px; height: 24px; background: #16a34a; transform: translateX(150px)"></div>
    </div>
"#)
    .prepare(less_motion),
    case("animation-particles", particles, include_str!("../../assets/animation-particles.svg"))
        .loosen(
            Limits {
                off_pixels: 0.001,
                mean: 1.3,
            },
            "2400 dots 3 px wide are almost all edge: the two rasterizers round coverage \
             differently by up to 32 levels, and no pixel is off",
        )
        .prepare(to_500)
        .animation(),
    case("animation-keyframes", keyframes, r#"
    <style>
      div div { animation: 1s linear -450ms both paused }
      @keyframes move { 0% { transform: translate(0,0) } 20% { transform: translate(150px,0) }
                        70% { transform: translate(150px,60px) } 100% { transform: translate(0,60px) } }
      @keyframes paint { 0% { background: #dc2626 } 30% { background: #16a34a } 100% { background: #2563eb } }
      @keyframes wide { 0% { width: 20px } 60% { width: 200px } 100% { width: 40px } }
      @keyframes fade { 0% { opacity: 1 } 40% { opacity: .2 } 100% { opacity: .8 } }
    </style>
    <div style="padding: 12px; display: flex; flex-direction: column; align-items: flex-start; gap: 8px">
      <div style="width: 40px; height: 30px; background: #0f766e; animation-name: move; position: relative; z-index: 1"></div>
      <div style="width: 70px; height: 24px; animation-name: paint"></div>
      <div style="height: 24px; background: #a16207; border-radius: 12px; animation-name: wide"></div>
      <div style="width: 90px; height: 24px; background: #000; animation-name: fade"></div>
    </div>
"#)
    .scale(1.25)
    .prepare(to_450)
    .animation(),
    case("animation-subpixel-motion", scripted_curves, r#"
    <style>
      .b { width: 24px; height: 16px; border-radius: 4px; background: #7c3aed; margin-bottom: 8px;
           animation: m 1s -700ms both paused }
      @keyframes m { from { transform: translateX(0) } to { transform: translateX(160px) } }
    </style>
    <div style="padding: 10px 14px">
      <div class="b" style="animation-timing-function: linear"></div>
      <div class="b" style="animation-timing-function: ease"></div>
      <div class="b" style="animation-timing-function: ease-in"></div>
      <div class="b" style="animation-timing-function: ease-out"></div>
      <div class="b" style="animation-timing-function: ease-in-out"></div>
      <div class="b" style="animation-timing-function: cubic-bezier(.34, 1.56, .64, 1)"></div>
    </div>
"#)
    .prepare(to_700)
    .animation(),
    case("animation-to-content-size", to_content, GROW_HTML)
        .prepare(click_and_half)
        .animation(),
    case("animation-to-auto-height", to_auto, GROW_HTML)
        .prepare(click_and_half)
        .animation(),
    case("animation-to-auto-width", to_auto_width, r#"
    <style>
      :root { interpolate-size: allow-keywords }
      @keyframes open { from { width: 30px } to { width: auto } }
      @keyframes shut { from { width: auto } to { width: 30px } }
      .f { height: 30px; overflow: hidden; background: #c7d2fe; display: flex; animation: 1s linear -500ms both paused }
      .f div { width: 26px; height: 18px; margin: 6px 4px; background: #4338ca; flex: none }
    </style>
    <div style="padding: 16px; display: flex; flex-direction: column; align-items: flex-start; gap: 12px">
      <div class="f" style="animation-name: open"><div></div><div></div><div></div><div></div></div>
      <div class="f" style="animation-name: shut"><div></div><div></div><div></div><div></div></div>
    </div>
"#)
    .scale(1.25)
    .prepare(click_and_half)
    .animation(),
    case("animation-steps", steps, r#"
    <style>
      .b { width: 24px; height: 16px; background: #b45309; margin-bottom: 8px; animation: m 1s -620ms both paused }
      @keyframes m { from { transform: translateX(0) } to { transform: translateX(160px) } }
    </style>
    <div style="padding: 10px 14px">
      <div class="b" style="animation-timing-function: steps(4)"></div>
      <div class="b" style="animation-timing-function: steps(4, start)"></div>
      <div class="b" style="animation-timing-function: steps(1)"></div>
      <div class="b" style="animation-timing-function: steps(1, start)"></div>
      <div class="b" style="animation-timing-function: steps(10)"></div>
      <div class="b" style="animation-timing-function: steps(7, start)"></div>
    </div>
"#)
    .prepare(to_620)
    .animation(),
    case("animation-part-curves", part_curves, r#"
    <style>
      .b { width: 24px; height: 16px; background: #0e7490; margin-bottom: 8px; animation: m 1s linear both paused }
      @keyframes m {
        0% { transform: translateX(0); animation-timing-function: ease-in }
        40% { transform: translateX(160px); animation-timing-function: steps(3) }
        70% { transform: translateX(40px) }
        100% { transform: translateX(120px) }
      }
    </style>
    <div style="padding: 10px 14px">
      <div class="b" style="animation-delay: -100ms"></div>
      <div class="b" style="animation-delay: -250ms"></div>
      <div class="b" style="animation-delay: -450ms"></div>
      <div class="b" style="animation-delay: -560ms"></div>
      <div class="b" style="animation-delay: -650ms"></div>
      <div class="b" style="animation-delay: -870ms"></div>
    </div>
"#)
    .prepare(last_10)
    .animation(),
    case("animation-playback", playback, r#"
    <style>.b { width: 24px; height: 16px; background: #9d174d; margin-bottom: 8px }</style>
    <div style="padding: 10px 14px">
      <div class="b" style="transform: translateX(80px)"></div>
      <div class="b" style="transform: translateX(32px)"></div>
      <div class="b" style="transform: translateX(96px)"></div>
      <div class="b" style="transform: translateX(48px)"></div>
      <div class="b" style="transform: translateX(32px)"></div>
      <div class="b" style="transform: translateX(160px)"></div>
    </div>
"#)
    .prepare(play_by_hand)
    .animation(),
    case("animation-added", added, r#"
    <style>
      .b { width: 36px; height: 24px; border-radius: 6px; background: #15803d; animation-play-state: paused;
           animation-fill-mode: both; animation-timing-function: linear; animation-composition: replace, add }
      @keyframes glide { from { transform: translate(0, 0) } to { transform: translate(150px, 0) } }
      @keyframes shake { from { transform: translate(0, -9px) } to { transform: translate(0, 9px) } }
      @keyframes sway { from { transform: rotate(-20deg) } to { transform: rotate(20deg) } }
    </style>
    <div style="padding: 24px 16px; display: flex; flex-direction: column; gap: 24px; align-items: flex-start">
      <div class="b" style="animation-name: glide, shake; animation-duration: 1s, 400ms; animation-delay: -500ms, -100ms"></div>
      <div class="b" style="animation-name: glide, sway; animation-duration: 1s, 2s; animation-delay: -500ms"></div>
    </div>
"#)
    .scale(1.25)
    .prepare(click_and_half)
    .animation(),
    case("animation-path", along_path, r##"
    <style>
      .b { position: absolute; width: 24px; height: 16px; background: #1d4ed8; offset-rotate: 0deg;
           animation: go 1s linear both paused }
      .t { background: #dc2626; offset-rotate: auto }
      @keyframes go { from { offset-distance: 0% } to { offset-distance: 100% } }
    </style>
    <div style="position: relative; width: 240px; height: 160px">
      <svg style="position: absolute; left: 0; top: 0" width="240" height="160" fill="none" stroke="#cbd5e1" stroke-width="2">
        <path d="M20 40 C60 -20 100 -20 120 40 S200 100 220 40"/><path d="M20 130 H120 V90 H220"/></svg>
      <div class="b" style="offset-path: path('M20 40 C60 -20 100 -20 120 40 S200 100 220 40'); animation-delay: -50ms"></div>
      <div class="b t" style="offset-path: path('M20 40 C60 -20 100 -20 120 40 S200 100 220 40'); animation-delay: -300ms"></div>
      <div class="b" style="offset-path: path('M20 40 C60 -20 100 -20 120 40 S200 100 220 40'); animation-delay: -560ms"></div>
      <div class="b t" style="offset-path: path('M20 40 C60 -20 100 -20 120 40 S200 100 220 40'); animation-delay: -820ms"></div>
      <div class="b" style="offset-path: path('M20 130 H120 V90 H220'); animation-delay: -120ms"></div>
      <div class="b t" style="offset-path: path('M20 130 H120 V90 H220'); animation-delay: -350ms"></div>
      <div class="b" style="offset-path: path('M20 130 H120 V90 H220'); animation-delay: -520ms"></div>
      <div class="b t" style="offset-path: path('M20 130 H120 V90 H220'); animation-delay: -900ms"></div>
    </div>
"##)
    .scale(1.25)
    .prepare(last_10)
    .animation(),
];

/// A fixed box growing to the height of its five rows, halfway.
const GROW_HTML: &str = r#"
    <style>
      :root { interpolate-size: allow-keywords }
      @keyframes g { from { height: 20px } to { height: auto } }
      .f { width: 80px; overflow: hidden; background: #e2e8f0; animation: g 1s linear -500ms both paused }
      .r { height: 14px; margin: 3px 6px; background: #334155 }
    </style>
    <div style="padding: 16px">
      <div class="f"><div style="display: flex; flex-direction: column"><div class="r"></div><div class="r"></div><div class="r"></div><div class="r"></div><div class="r"></div></div></div>
    </div>
"#;

fn view(_: Scope) -> Element {
    let motion = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 80.0)]).play();
    column().padding(20.0).child(
        row()
            .width(40.0)
            .height(32.0)
            .bg(Color::hex(0xbe4b30))
            .translate_rx(move || (motion.get(), 0.0)),
    )
}

fn halfway(app: &mut TestApp) {
    app.advance(500);
}

fn to_300(app: &mut TestApp) {
    app.advance(300);
}

fn to_450(app: &mut TestApp) {
    app.advance(450);
}

fn to_500(app: &mut TestApp) {
    app.advance(500);
}

fn to_700(app: &mut TestApp) {
    app.advance(700);
}

fn click_at_700(app: &mut TestApp) {
    app.click_at(5.0, 5.0);
    app.advance(700);
}

fn to_2300(app: &mut TestApp) {
    app.advance(2300);
}

fn click_and_half(app: &mut TestApp) {
    app.click_at(5.0, 5.0);
    app.advance(500);
}

fn springs_at_150(app: &mut TestApp) {
    app.click_at(5.0, 5.0);
    app.advance(150);
}

fn linear<const N: usize>(props: [Prop; N]) -> Transition {
    Transition::new(props, ms(1000), Ease::LINEAR)
}

fn transition(cx: Scope) -> Element {
    let on = cx.signal(false);
    column()
        .width(240.0)
        .height(160.0)
        .padding((14.0, 18.0))
        .gap(10.0)
        .align(Align::Start)
        .on_click(move || on.set(true))
        .child(
            row()
                .height(28.0)
                .width_rx(move || if on.get() { 180.0 } else { 40.0 })
                .bg_rx(move || Color::hex(if on.get() { 0x2563eb } else { 0xdc2626 }))
                .radius_rx(move || if on.get() { 14.0 } else { 2.0 })
                .transition(linear([Prop::Width, Prop::Bg, Prop::Radius])),
        )
        .child(
            row()
                .width(32.0)
                .height(24.0)
                .bg(Color::hex(0x0f766e))
                .translate_rx(move || (if on.get() { 130.0 } else { 0.0 }, 0.0))
                .rotate_rx(move || if on.get() { 90.0 } else { 0.0 })
                .transition(linear([Prop::Transform])),
        )
        .child(
            row()
                .width(90.0)
                .height_rx(move || if on.get() { 44.0 } else { 12.0 })
                .bg_rx(move || {
                    if on.get() {
                        Color::rgba8(147, 51, 234, 230)
                    } else {
                        Color::rgba8(22, 163, 74, 51)
                    }
                })
                .transition(linear([Prop::Height, Prop::Bg])),
        )
}

fn springs(cx: Scope) -> Element {
    let on = cx.signal(false);
    let bar = move |damping: f32| {
        row()
            .width(24.0)
            .height(24.0)
            .radius(6.0)
            .bg(Color::hex(0x7c3aed))
            .translate_rx(move || (if on.get() { 150.0 } else { 0.0 }, 0.0))
            .transition(Transition::spring(
                [Prop::Transform],
                Spring::new(300.0, damping),
            ))
    };
    column()
        .width(240.0)
        .height(160.0)
        .padding(20.0)
        .gap(12.0)
        .on_click(move || on.set(true))
        .child(bar(8.0))
        .child(bar(18.0))
        .child(bar(2.0 * 300.0_f32.sqrt()))
        .child(bar(80.0))
}

const EASES: [Ease; 6] = [
    Ease::LINEAR,
    Ease::DEFAULT,
    Ease::IN,
    Ease::OUT,
    Ease::IN_OUT,
    Ease::cubic_bezier(0.34, 1.56, 0.64, 1.0),
];

fn curve_bar() -> Element {
    row()
        .width(24.0)
        .height(16.0)
        .radius(4.0)
        .bg(Color::hex(0x7c3aed))
}

fn curves(cx: Scope) -> Element {
    let on = cx.signal(false);
    column()
        .width(240.0)
        .height(160.0)
        .padding((10.0, 14.0))
        .gap(8.0)
        .align(Align::Start)
        .on_click(move || on.set(true))
        .children(EASES.map(|ease| {
            curve_bar()
                .translate_rx(move || (if on.get() { 160.0 } else { 0.0 }, 0.0))
                .transition(Transition::new([Prop::Transform], ms(1000), ease))
        }))
}

/// The same curves played as keyframe scripts.
fn scripted_curves(_: Scope) -> Element {
    column()
        .padding((10.0, 14.0))
        .gap(8.0)
        .children(EASES.map(|ease| {
            let x = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 160.0)])
                .ease(ease)
                .play();
            curve_bar().translate_rx(move || (x.get(), 0.0))
        }))
}

fn keyframes(_: Scope) -> Element {
    let second = ms(1000);
    let place = Keyframes::new(
        second,
        [
            (0.0, (0.0, 0.0)),
            (0.2, (150.0, 0.0)),
            (0.7, (150.0, 60.0)),
            (1.0, (0.0, 60.0)),
        ],
    )
    .play();
    let paint = Keyframes::new(
        second,
        [
            (0.0, Color::hex(0xdc2626)),
            (0.3, Color::hex(0x16a34a)),
            (1.0, Color::hex(0x2563eb)),
        ],
    )
    .play();
    let width = Keyframes::new(second, [(0.0, 20.0), (0.6, 200.0), (1.0, 40.0)]).play();
    let fade = Keyframes::new(second, [(0.0, 1.0), (0.4, 0.2), (1.0, 0.8)]).play();
    column()
        .padding(12.0)
        .gap(8.0)
        .align(Align::Start)
        .child(
            row()
                .width(40.0)
                .height(30.0)
                .z_index(1)
                .bg(Color::hex(0x0f766e))
                .translate_rx(move || place.get()),
        )
        .child(row().width(70.0).height(24.0).bg_rx(move || paint.get()))
        .child(
            row()
                .height(24.0)
                .radius(12.0)
                .bg(Color::hex(0xa16207))
                .width_rx(move || width.get()),
        )
        .child(
            row()
                .width(90.0)
                .height(24.0)
                .bg(Color::BLACK)
                .opacity_rx(move || fade.get()),
        )
}

fn repeat(_: Scope) -> Element {
    let script = |duration| Keyframes::new(ms(duration), [(0.0, 0.0), (1.0, 160.0)]);
    let plays = [
        script(1000).forever(),
        script(1000).repeat(5).alternate(),
        script(1000).repeat(2).alternate(),
        script(1000).repeat(2),
        script(1000).delay(ms(2000)),
        script(1000).delay(ms(3000)),
        script(1500).forever().alternate(),
    ];
    column()
        .padding((10.0, 14.0))
        .gap(6.0)
        .children(plays.map(|keys| {
            let x = keys.play();
            row()
                .width(24.0)
                .height(14.0)
                .bg(Color::hex(0x0369a1))
                .translate_rx(move || (x.get(), 0.0))
        }))
}

fn appear(cx: Scope) -> Element {
    let on = cx.signal(false);
    let block = |color| {
        column()
            .width(60.0)
            .height(50.0)
            .radius(8.0)
            .bg(Color::hex(color))
            .transition(linear([Prop::Opacity, Prop::Transform]))
    };
    let holder = || column().width(80.0).height(60.0).align(Align::Start);
    row()
        .width(240.0)
        .height(160.0)
        .padding((40.0, 20.0))
        .gap(40.0)
        .align(Align::Start)
        .on_click(move || on.set(true))
        .child(holder().padding_left(20.0).child(show(on, move |_| {
            block(0x16a34a).enter(|s| s.opacity(0.0).translate(-40.0, 0.0))
        })))
        .child(holder().child(show(
            move || !on.get(),
            move |_| block(0xdc2626).exit(|s| s.opacity(0.0).translate(0.0, 30.0).scale(0.5)),
        )))
}

fn glide(cx: Scope) -> Element {
    let order = cx.signal(vec![0_usize, 1, 2]);
    column()
        .width(240.0)
        .height(160.0)
        .on_click(move || order.update(|o| o.reverse()))
        .child(
            column()
                .padding((10.0, 20.0))
                .gap(6.0)
                .align(Align::Start)
                .child(each(
                    order,
                    |k| *k,
                    |_, k| {
                        let (w, h, color) = [
                            (60.0, 18.0, 0xdc2626),
                            (150.0, 30.0, 0x16a34a),
                            (100.0, 22.0, 0x2563eb),
                        ][k.get_untracked()];
                        row()
                            .width(w)
                            .height(h)
                            .bg(Color::hex(color))
                            .transition(linear([Prop::Position]))
                    },
                )),
        )
}

fn stagger(cx: Scope) -> Element {
    let on = cx.signal(false);
    column()
        .width(240.0)
        .height(160.0)
        .padding((10.0, 20.0))
        .gap(8.0)
        .align(Align::Start)
        .on_click(move || on.set(true))
        .children((0..6).map(|i| {
            row()
                .width(30.0)
                .height(16.0)
                .radius(8.0)
                .bg(Color::hex(0xbe185d))
                .translate_rx(move || (if on.get() { 150.0 } else { 0.0 }, 0.0))
                .opacity_rx(move || if on.get() { 1.0 } else { 0.2 })
                .transition(
                    Transition::new([Prop::Transform, Prop::Opacity], ms(600), Ease::OUT)
                        .delay(ms(i * 100)),
                )
        }))
}

fn typing(cx: Scope) -> Element {
    let sentence = "Hello, world, hi!!";
    let typed = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 18.0)]).play();
    let target = cx.signal(0.0_f32);
    let count = animated(target, (ms(1000), Ease::LINEAR));
    let shine = Keyframes::new(ms(1000), [(0.0, -60.0), (1.0, 200.0)]).play();
    column()
        .width(240.0)
        .height(160.0)
        .padding(16.0)
        .gap(12.0)
        .align(Align::Start)
        .on_click(move || target.set(1000.0))
        .child(
            text_rx(move || {
                let letters = typed.get().round() as usize;
                sentence.chars().take(letters).collect::<String>()
            })
            .height(20.0)
            .line_height(LineHeight::Px(20.0)),
        )
        .child(
            text_rx(move || format!("{:.0}", count.get()))
                .height(40.0)
                .line_height(LineHeight::Px(40.0))
                .font_size(32.0),
        )
        .child(
            row()
                .width(200.0)
                .height(20.0)
                .radius(10.0)
                .bg(Color::hex(0xe2e8f0))
                .overflow(Overflow::Hidden)
                .child(
                    row()
                        .width(60.0)
                        .height(20.0)
                        .shrink(0.0)
                        .bg(linear_gradient(
                            90.0,
                            [
                                Color::hex(0xe2e8f0),
                                Color::hex(0x94a3b8),
                                Color::hex(0xe2e8f0),
                            ],
                        ))
                        .translate_rx(move || (shine.get(), 0.0)),
                ),
        )
}

/// Widget spinners in three sizes and colors.
pub fn spinners(_: Scope) -> Element {
    row()
        .width(240.0)
        .height(160.0)
        .center()
        .gap(30.0)
        .child(spinner())
        .child(spinner().size(32.0).color(Color::hex(0x2563eb)))
        .child(spinner().size(56.0).color(Color::hex(0xdc2626)))
}

fn pointer(cx: Scope) -> Element {
    let at = cx.signal(Point::new(0.0, 0.0));
    stack()
        .width(240.0)
        .height(160.0)
        .on_pointer_move(move |e| at.set(e.position()))
        .child(
            row()
                .absolute()
                .left(0.0)
                .top(0.0)
                .width(36.0)
                .height(24.0)
                .radius(6.0)
                .bg(Color::hex(0x0f766e))
                .translate_rx(move || (at.get().x - 18.0, at.get().y - 12.0)),
        )
        .child(
            row()
                .absolute()
                .left(0.0)
                .top(140.0)
                .height(10.0)
                .bg(Color::hex(0xf59e0b))
                .width_rx(move || at.get().x),
        )
}

fn follow_pointer(app: &mut TestApp) {
    app.move_to(30.0, 30.0);
    app.move_to(100.0, 50.0);
    app.move_to(170.0, 92.0);
}

fn reduced(cx: Scope) -> Element {
    let on = cx.signal(false);
    let endless = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 150.0)])
        .forever()
        .play();
    let finite = Keyframes::new(ms(5000), [(0.0, 0.0), (1.0, 150.0)]).play();
    let block = |color| row().width(30.0).height(24.0).bg(Color::hex(color));
    column()
        .width(240.0)
        .height(160.0)
        .padding(20.0)
        .gap(14.0)
        .align(Align::Start)
        .on_click(move || on.set(true))
        .child(
            block(0x2563eb)
                .translate_rx(move || (if on.get() { 150.0 } else { 0.0 }, 0.0))
                .transition(linear([Prop::Transform])),
        )
        .child(block(0xdc2626).translate_rx(move || (endless.get(), 0.0)))
        .child(block(0x16a34a).translate_rx(move || (finite.get(), 0.0)))
}

fn less_motion(app: &mut TestApp) {
    app.advance(300);
    app.window_event(mara_types::WindowEvent::ReducedMotionChanged(true));
    app.click_at(5.0, 5.0);
    app.advance(100);
}

fn particles(_: Scope) -> Element {
    let drift = Keyframes::new(ms(1000), [(0.0, -10.0), (1.0, 10.0)]).play();
    canvas(move |p, _| {
        let shift = drift.get();
        let colors = [0xe11d48, 0x2563eb, 0x16a34a].map(|c| Color::hex(c).with_alpha(0.6));
        for i in 0..2400_u32 {
            let x = (i * 7919 % 22000) as f32 / 100.0 + 10.0 + shift;
            let y = (i * 5347 % 15600) as f32 / 100.0 + 2.0;
            p.circle(Point::new(x, y), 1.5, colors[i as usize % 3]);
        }
    })
    .width(240.0)
    .height(160.0)
}

fn grow_rows() -> Element {
    column().shrink(0.0).children((0..5).map(|_| {
        row()
            .height(14.0)
            .shrink(0.0)
            .margin((3.0, 6.0))
            .bg(Color::hex(0x334155))
    }))
}

fn grow_box() -> Element {
    column()
        .width(80.0)
        .shrink(0.0)
        .overflow(Overflow::Hidden)
        .bg(Color::hex(0xe2e8f0))
}

fn grow_page() -> Element {
    column()
        .width(240.0)
        .height(160.0)
        .padding(16.0)
        .align(Align::Start)
}

/// The app measures the content and animates to that number.
fn to_content(cx: Scope) -> Element {
    let height = cx.signal(20.0_f32);
    let content = BoundsRef::default();
    let measured = content.clone();
    grow_page()
        .on_click(move || {
            if let Some(rect) = measured.get() {
                height.set(rect.height);
            }
        })
        .child(
            grow_box()
                .height_rx(move || height.get())
                .transition(linear([Prop::Height]))
                .child(grow_rows().bounds_into(&content)),
        )
}

/// The same with `auto` as the target.
fn to_auto(cx: Scope) -> Element {
    let open = cx.signal(false);
    grow_page().on_click(move || open.set(true)).child(
        grow_box()
            .height_rx(move || {
                if open.get() {
                    auto()
                } else {
                    Length::from(20.0)
                }
            })
            .transition(linear([Prop::Height]))
            .child(grow_rows()),
    )
}

/// Two strips opening to and closing from the width of what is in them.
fn to_auto_width(cx: Scope) -> Element {
    let flipped = cx.signal(false);
    let strip = move |opens: bool| {
        row()
            .height(30.0)
            .overflow(Overflow::Hidden)
            .bg(Color::hex(0xc7d2fe))
            .width_rx(move || {
                if flipped.get() == opens {
                    auto()
                } else {
                    px(30.0)
                }
            })
            .transition(linear([Prop::Width]))
            .children((0..4).map(|_| {
                row()
                    .width(26.0)
                    .height(18.0)
                    .shrink(0.0)
                    .margin((6.0, 4.0))
                    .bg(Color::hex(0x4338ca))
            }))
    };
    column()
        .width(240.0)
        .height(160.0)
        .padding(16.0)
        .gap(12.0)
        .align(Align::Start)
        .on_click(move || flipped.set(true))
        .child(strip(true))
        .child(strip(false))
}

fn to_620(app: &mut TestApp) {
    app.advance(620);
}

fn steps(_: Scope) -> Element {
    let eases = [
        Ease::steps(4),
        Ease::steps_start(4),
        Ease::steps(1),
        Ease::steps_start(1),
        Ease::steps(10),
        Ease::steps_start(7),
    ];
    column()
        .padding((10.0, 14.0))
        .gap(8.0)
        .children(eases.map(|ease| {
            let x = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 160.0)])
                .ease(ease)
                .play();
            row()
                .width(24.0)
                .height(16.0)
                .bg(Color::hex(0xb45309))
                .translate_rx(move || (x.get(), 0.0))
        }))
}

/// The rest of the way for scripts that were put 10 ms before their place, so
/// that they are caught moving.
fn last_10(app: &mut TestApp) {
    app.advance(10);
}

/// One script at several places at once.
fn part_curves(cx: Scope) -> Element {
    column()
        .padding((10.0, 14.0))
        .gap(8.0)
        .children([100, 250, 450, 560, 650, 870].map(|at| {
            let play = cx.playback();
            play.seek(ms(at - 10));
            let stops = [(0.0, 0.0), (0.4, 160.0), (0.7, 40.0), (1.0, 120.0)];
            let x = Keyframes::new(ms(1000), stops)
                .ease_at(0.0, Ease::IN)
                .ease_at(0.4, Ease::steps(3))
                .play_on(play);
            row()
                .width(24.0)
                .height(16.0)
                .bg(Color::hex(0x0e7490))
                .translate_rx(move || (x.get(), 0.0))
        }))
}

/// Six bars, each handled differently after 200 ms and again after 100 more.
fn playback(cx: Scope) -> Element {
    let bars: Vec<Playback> = (0..6).map(|_| cx.playback()).collect();
    let round = cx.signal(0);
    let handles = bars.clone();
    column()
        .width(240.0)
        .height(160.0)
        .padding((10.0, 14.0))
        .gap(8.0)
        .on_click(move || {
            round.update(|r| *r += 1);
            if let [_, paused, fast, back, again, seeked] = handles[..] {
                if round.get_untracked() == 1 {
                    paused.pause();
                    fast.set_speed(3.0);
                    back.reverse();
                    again.pause();
                    seeked.seek(ms(900));
                } else {
                    fast.set_speed(0.5);
                    back.reverse();
                    again.restart();
                }
            }
        })
        .children(bars.into_iter().map(|play| {
            let x = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 160.0)]).play_on(play);
            row()
                .width(24.0)
                .height(16.0)
                .bg(Color::hex(0x9d174d))
                .translate_rx(move || (x.get(), 0.0))
        }))
}

fn play_by_hand(app: &mut TestApp) {
    app.advance(200);
    app.click_at(5.0, 5.0);
    app.advance(100);
    app.click_at(5.0, 5.0);
    app.advance(200);
}

/// A shake and a sway on top of a glide.
fn added(cx: Scope) -> Element {
    let on = cx.signal(false);
    let shake = Keyframes::new(ms(400), [(0.0, -9.0), (1.0, 9.0)]);
    let shake = shake.forever().play();
    let sway = Keyframes::new(ms(2000), [(0.0, -20.0), (1.0, 20.0)]).play();
    let gliding = move || {
        row()
            .width(36.0)
            .height(24.0)
            .radius(6.0)
            .bg(Color::hex(0x15803d))
            .translate_rx(move || (if on.get() { 150.0 } else { 0.0 }, 0.0))
            .transition(linear([Prop::Transform]))
    };
    column()
        .width(240.0)
        .height(160.0)
        .padding((24.0, 16.0))
        .gap(24.0)
        .align(Align::Start)
        .on_click(move || on.set(true))
        .child(gliding().add_translate_rx(move || (0.0, shake.get())))
        .child(gliding().add_rotate_rx(sway))
}

const WAVE: &str = "M20 40 C60 -20 100 -20 120 40 S200 100 220 40";
const STAIR: &str = "M20 130 H120 V90 H220";

/// Boxes at even distances along a curve and around corners, every other one
/// turned into the direction it goes.
fn along_path(cx: Scope) -> Element {
    let line = |data| {
        svg_path(data)
            .absolute()
            .view_box(0.0, 0.0, 240.0, 160.0)
            .width(240.0)
            .height(160.0)
            .stroke(2.0, Color::hex(0xcbd5e1))
    };
    let mut page = stack()
        .width(240.0)
        .height(160.0)
        .child(line(WAVE))
        .child(line(STAIR));
    for (data, places) in ROUTES {
        let Ok(path) = data.parse::<Path>() else {
            continue;
        };
        let way = Route::new(&path);
        for (i, at) in places.into_iter().enumerate() {
            let play = cx.playback();
            play.seek(ms(at - 10));
            let done = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 1.0)]).play_on(play);
            let (way, color) = match i % 2 {
                0 => (way.clone(), 0x1d4ed8),
                _ => (way.clone().turning(), 0xdc2626),
            };
            // The middle of the box goes along the line.
            let block = row()
                .absolute()
                .left(-12.0)
                .top(-8.0)
                .width(24.0)
                .height(16.0);
            page = page.child(block.bg(Color::hex(color)).along_rx(&way, done));
        }
    }
    page
}

const ROUTES: [(&str, [u64; 4]); 2] = [(WAVE, [50, 300, 560, 820]), (STAIR, [120, 350, 520, 900])];
