use crate::{Case, Limits, case};
use mara_ui::{Gradient, prelude::*};

const EDGE: &str = "Mara and Skia compute the coverage of curved edges slightly differently; the outlines match at 8x";

const CIRCLES: &str = r##"
<svg width="240" height="136" style="display:block">
  <defs>
    <radialGradient id="a" gradientUnits="userSpaceOnUse" cx="36" cy="28" r="28" fx="26" fy="16"><stop offset="0" stop-color="#fff"/><stop offset=".5" stop-color="#2563eb"/><stop offset="1" stop-color="#172554"/></radialGradient>
    <radialGradient id="b" gradientUnits="userSpaceOnUse" cx="36" cy="28" r="28" fx="30" fy="24" fr="8"><stop offset="0" stop-color="#fef08a"/><stop offset=".6" stop-color="#dc2626"/><stop offset="1" stop-color="#dc262600"/></radialGradient>
    <radialGradient id="c" cx=".5" cy=".5" r=".5" fx=".3" fy=".25"><stop offset="0" stop-color="#ecfccb"/><stop offset="1" stop-color="#15803d"/></radialGradient>
    <radialGradient id="d" gradientUnits="userSpaceOnUse" cx="48" cy="24" r="16" fx="10" fy="36" fr="4"><stop offset="0" stop-color="#f97316"/><stop offset="1" stop-color="#7c3aed"/></radialGradient>
    <radialGradient id="e" gradientUnits="userSpaceOnUse" cx="36" cy="28" r="16" fx="28" fy="28" spreadMethod="repeat"><stop offset="0" stop-color="#0f766e"/><stop offset=".5" stop-color="#fef9c3"/><stop offset="1" stop-color="#0f766e"/></radialGradient>
    <radialGradient id="f" gradientUnits="userSpaceOnUse" cx="36" cy="28" r="14" fx="30" fy="22" fr="2" spreadMethod="reflect"><stop offset="0" stop-color="#1e1b4b"/><stop offset="1" stop-color="#f0abfc"/></radialGradient>
  </defs>
  <g transform="translate(8 8)"><rect width="72" height="56" fill="url(#a)"/></g>
  <g transform="translate(88 8)"><rect width="72" height="56" fill="url(#b)"/></g>
  <g transform="translate(168 8)"><rect width="72" height="56" fill="url(#c)"/></g>
  <g transform="translate(8 72)"><rect width="72" height="56" fill="url(#d)"/></g>
  <g transform="translate(88 72)"><rect width="72" height="56" fill="url(#e)"/></g>
  <g transform="translate(168 72)"><rect width="72" height="56" fill="url(#f)"/></g>
</svg>
"##;

fn circles(_: Scope) -> Element {
    let hex = Color::hex;
    let round = |x: f32, y: f32, r: f32, stops: Vec<(f32, Color)>| {
        radial_gradient(stops).at(x, y).circle_radius(r)
    };
    let ends = |from, to| vec![(0.0, from), (1.0, to)];
    let red = Color::rgba8(0xdc, 0x26, 0x26, 0);
    let blues = vec![
        (0.0, Color::WHITE),
        (0.5, hex(0x2563eb)),
        (1.0, hex(0x172554)),
    ];
    let fires = vec![(0.0, hex(0xfef08a)), (0.6, hex(0xdc2626)), (1.0, red)];
    let rings = vec![
        (0.0, hex(0x0f766e)),
        (0.5, hex(0xfef9c3)),
        (1.0, hex(0x0f766e)),
    ];
    let fills = [
        round(36.0, 28.0, 28.0, blues).focus(26.0, 16.0),
        round(36.0, 28.0, 28.0, fires).focus_circle(30.0, 24.0, 8.0),
        radial_gradient(ends(hex(0xecfccb), hex(0x15803d)))
            .radii(36.0, 28.0)
            .focus(pct(30.0), pct(25.0)),
        round(48.0, 24.0, 16.0, ends(hex(0xf97316), hex(0x7c3aed))).focus_circle(10.0, 36.0, 4.0),
        round(36.0, 28.0, 16.0, rings).focus(28.0, 28.0).repeat(),
        round(36.0, 28.0, 14.0, ends(hex(0x1e1b4b), hex(0xf0abfc)))
            .focus_circle(30.0, 22.0, 2.0)
            .reflect(),
    ];
    stack().children(fills.into_iter().enumerate().map(|(i, fill)| {
        row()
            .absolute()
            .left(8.0 + (i % 3) as f32 * 80.0)
            .top(8.0 + (i / 3) as f32 * 64.0)
            .width(72.0)
            .height(56.0)
            .bg(fill)
    }))
}

pub const CASES: &[Case] = &[
    case("gradients-circles", circles, CIRCLES).size(240, 136),
    case("gradients-circles-125", circles, CIRCLES)
        .size(240, 136)
        .scale(1.25),
    case(
        "linear-gradient",
        view,
        r#"
    <div style="margin: 16px; width: 160px; height: 70px;
                background: linear-gradient(110deg in srgb, #164570, #85dbc9 65%, #e8ba75)"></div>
"#,
    )
    .size(192, 102),
    case(
        "gradients-stops",
        stops,
        r#"
        <div style="padding: 10px; display: flex; flex-direction: column; gap: 10px">
          <div style="width: 220px; height: 34px; background: linear-gradient(90deg, #ef4444 33%, #fbbf24 33%, #fbbf24 66%, #10b981 66%)"></div>
          <div style="width: 220px; height: 34px; background: linear-gradient(90deg, #111827 10%, #38bdf8 30%, #f8fafc 35%, #f472b6 80%, #111827 95%)"></div>
          <div style="width: 101px; height: 40px; border-radius: 14px; background: linear-gradient(45deg, #1d4ed8 50%, #fde047 50%)"></div>
        </div>
    "#,
    ),
    case(
        "gradients-radial",
        radial,
        r#"
        <div style="display: flex; gap: 10px; padding: 10px">
          <div style="width: 130px; height: 70px; background: radial-gradient(circle farthest-corner at center, #fef08a, #dc2626 60%, #1e1b4b)"></div>
          <div style="width: 70px; height: 112px; border-radius: 30px; background: radial-gradient(circle farthest-corner at center, #ffffff, #0e7490)"></div>
        </div>
    "#,
    )
    .size(240, 132),
    case(
        "gradients-conic",
        conic,
        r#"
        <div style="display: flex; gap: 10px; padding: 10px">
          <div style="width: 90px; height: 90px; border-radius: 45px; background: conic-gradient(from 0deg, #ef4444, #eab308, #22c55e, #3b82f6, #ef4444)"></div>
          <div style="width: 120px; height: 70px; background: conic-gradient(from 45deg, #111827 25%, #f8fafc 25%, #f8fafc 75%, #7c3aed)"></div>
        </div>
    "#,
    )
    .size(240, 110)
    .loosen(
        Limits {
            off_pixels: 0.0022,
            mean: 0.2,
        },
        EDGE,
    ),
    case(
        "gradients-oklch",
        oklch,
        r#"
        <div style="padding: 10px; display: flex; flex-direction: column; gap: 8px">
          <div style="width: 220px; height: 26px; background: linear-gradient(90deg in srgb, #2563eb, #facc15)"></div>
          <div style="width: 220px; height: 26px; background: linear-gradient(90deg in oklch, #2563eb, #facc15)"></div>
          <div style="width: 220px; height: 26px; background: linear-gradient(90deg in oklch, #dc2626, #16a34a 50%, #dc2626)"></div>
          <div style="width: 90px; height: 34px; background: radial-gradient(circle farthest-corner in oklch, #f0abfc, #0f766e)"></div>
        </div>
    "#,
    ),
    case(
        "gradients-fade",
        fade,
        r#"
        <div style="width: 240px; height: 110px; background: #1e293b">
          <div style="position: relative; left: 10px; top: 10px; width: 220px; height: 40px; background: linear-gradient(90deg, #ef4444, transparent)"></div>
          <div style="position: relative; left: 10px; top: 20px; width: 220px; height: 40px; background: linear-gradient(90deg, #ffffff, #22c55e00)"></div>
        </div>
    "#,
    )
    .size(240, 110),
    case(
        "gradients-layered",
        layered,
        r#"
        <div style="position: relative; width: 220px; height: 130px; margin: 10px; border-radius: 18px;
                    background: radial-gradient(circle farthest-corner at center, #ffffffcc, #ffffff00 45%),
                      linear-gradient(0deg, #000000aa, #00000000 60%), linear-gradient(90deg, #7c3aed, #f97316)"></div>
    "#,
    )
    .size(240, 150),
    case(
        "gradients-radial-circle",
        radial_circle,
        r#"
        <div style="display: flex; gap: 10px; padding: 10px">
          <div style="width: 70px; height: 90px; background: radial-gradient(circle closest-side at 25% 40%, #fef08a, #dc2626 60%, #1e1b4b)"></div>
          <div style="width: 70px; height: 90px; background: radial-gradient(circle farthest-side at 25% 40%, #fef08a, #0e7490)"></div>
          <div style="width: 60px; height: 90px; background: radial-gradient(circle 28px at 36px 26px, #ffffff, #7c3aed 70%, #1e1b4b)"></div>
        </div>
    "#,
    )
    .size(240, 110),
    case(
        "gradients-radial-ellipse",
        radial_ellipse,
        r#"
        <div style="display: flex; flex-direction: column; gap: 8px; padding: 10px">
          <div style="width: 220px; height: 34px; background: radial-gradient(ellipse farthest-corner at center, #fef08a, #dc2626 60%, #1e1b4b)"></div>
          <div style="width: 220px; height: 34px; background: radial-gradient(ellipse closest-side at 35% 50%, #f0abfc, #0f766e)"></div>
          <div style="width: 220px; height: 34px; background: radial-gradient(ellipse 46px 18px at 50% 50%, #ffffff, #2563eb 75%, #0f172a)"></div>
        </div>
    "#,
    )
    .size(240, 138),
    case(
        "gradients-conic-center",
        conic_center,
        r#"
        <div style="display: flex; gap: 10px; padding: 10px">
          <div style="width: 105px; height: 90px; background: conic-gradient(from 0deg at 25% 70%, #ef4444, #eab308, #22c55e, #3b82f6, #ef4444)"></div>
          <div style="width: 105px; height: 90px; background: conic-gradient(from 30deg at 80px 22px, #0ea5e9, #a855f7, #f97316, #0ea5e9)"></div>
        </div>
    "#,
    )
    .size(240, 110),
    case(
        "gradients-repeating",
        repeating,
        r#"
        <div style="display: flex; flex-wrap: wrap; gap: 8px; padding: 10px">
          <div style="width: 106px; height: 48px; background: repeating-linear-gradient(45deg, #1d4ed8 0px, #1d4ed8 10px, #fde047 10px, #fde047 20px)"></div>
          <div style="width: 106px; height: 48px; background: repeating-linear-gradient(90deg, #ef4444 0px, #ef4444 7px, #f8fafc 7px, #f8fafc 14px)"></div>
          <div style="width: 106px; height: 56px; background: repeating-radial-gradient(circle at center, #0f172a 0px, #0f172a 6px, #38bdf8 6px, #38bdf8 12px)"></div>
          <div style="width: 106px; height: 56px; background: repeating-conic-gradient(from 0deg at center, #111827 0%, #111827 12.5%, #f59e0b 12.5%, #f59e0b 25%)"></div>
        </div>
    "#,
    )
    .size(240, 132)
    .loosen(
        Limits {
            off_pixels: 0.035,
            mean: 1.45,
        },
        "Mara smooths repeating hard edges analytically; Chromium leaves diagonal, radial and conic stripes jagged",
    ),
    case(
        "gradients-repeating-scaled",
        repeating,
        r#"
        <div style="display: flex; flex-wrap: wrap; gap: 8px; padding: 10px">
          <div style="width: 106px; height: 48px; background: repeating-linear-gradient(45deg, #1d4ed8 0px, #1d4ed8 10px, #fde047 10px, #fde047 20px)"></div>
          <div style="width: 106px; height: 48px; background: repeating-linear-gradient(90deg, #ef4444 0px, #ef4444 7px, #f8fafc 7px, #f8fafc 14px)"></div>
          <div style="width: 106px; height: 56px; background: repeating-radial-gradient(circle at center, #0f172a 0px, #0f172a 6px, #38bdf8 6px, #38bdf8 12px)"></div>
          <div style="width: 106px; height: 56px; background: repeating-conic-gradient(from 0deg at center, #111827 0%, #111827 12.5%, #f59e0b 12.5%, #f59e0b 25%)"></div>
        </div>
    "#,
    )
    .size(240, 132)
    .scale(1.25)
    .loosen(
        Limits {
            off_pixels: 0.045,
            mean: 1.65,
        },
        "Mara smooths repeating hard edges analytically at scale 1.25; Chromium leaves them jagged",
    ),
    case(
        "gradients-pixel-stops",
        pixel_stops,
        r#"
        <div style="display: flex; flex-direction: column; gap: 8px; padding: 10px">
          <div style="width: 220px; height: 28px; background: linear-gradient(90deg, #1e293b 0px, #38bdf8 40px, #f472b6 140px, #fef08a 180px)"></div>
          <div style="width: 220px; height: 48px; background: radial-gradient(circle farthest-corner at 30px 24px, #ffffff 0px, #0284c7 20px, #1e1b4b 64px)"></div>
          <div style="width: 220px; height: 28px; background: linear-gradient(90deg, #ef4444 24px, #fbbf24 50%, #10b981 180px)"></div>
        </div>
    "#,
    )
    .size(240, 140),
    case(
        "gradients-pixel-stops-scaled",
        pixel_stops,
        r#"
        <div style="display: flex; flex-direction: column; gap: 8px; padding: 10px">
          <div style="width: 220px; height: 28px; background: linear-gradient(90deg, #1e293b 0px, #38bdf8 40px, #f472b6 140px, #fef08a 180px)"></div>
          <div style="width: 220px; height: 48px; background: radial-gradient(circle farthest-corner at 30px 24px, #ffffff 0px, #0284c7 20px, #1e1b4b 64px)"></div>
          <div style="width: 220px; height: 28px; background: linear-gradient(90deg, #ef4444 24px, #fbbf24 50%, #10b981 180px)"></div>
        </div>
    "#,
    )
    .size(240, 140)
    .scale(1.25),
    case(
        "gradients-color-paths",
        color_paths,
        r#"
        <div style="display: flex; flex-direction: column; gap: 6px; padding: 10px">
          <div style="width: 220px; height: 16px; background: linear-gradient(90deg in oklch longer hue, #ef4444, #f59e0b)"></div>
          <div style="width: 220px; height: 16px; background: linear-gradient(90deg in oklch increasing hue, #3b82f6, #ef4444)"></div>
          <div style="width: 220px; height: 16px; background: linear-gradient(90deg in oklch decreasing hue, #3b82f6, #ef4444)"></div>
          <div style="width: 220px; height: 16px; background: linear-gradient(90deg in oklab, #2563eb, #facc15)"></div>
          <div style="width: 220px; height: 16px; background: linear-gradient(90deg in srgb-linear, #ef4444, #22c55e)"></div>
          <div style="width: 220px; height: 16px; background: linear-gradient(90deg in hsl longer hue, #ef4444, #f59e0b)"></div>
          <div style="width: 220px; height: 16px; background: linear-gradient(90deg, #000000, 20%, #ffffff)"></div>
          <div style="width: 220px; height: 16px; background: linear-gradient(90deg, #2563eb, 75%, #facc15)"></div>
        </div>
    "#,
    )
    .size(240, 190),
    case(
        "gradients-reuse-dark",
        reuse_dark,
        r#"
        <div style="width: 240px; height: 132px; background: #0f172a; padding: 12px; display: flex; flex-direction: column; gap: 10px">
          <div style="font-size: 28px; font-weight: 700; line-height: 1.1;
                      background: linear-gradient(90deg in oklch longer hue, #f97316, #fbbf24);
                      -webkit-background-clip: text; color: transparent">Spectrum</div>
          <div style="display: flex; gap: 10px">
            <div style="width: 100px; height: 52px;
                        background: repeating-linear-gradient(45deg, #38bdf8 0px, #38bdf8 8px, #1e293b 8px, #1e293b 16px);
                        -webkit-mask-image: radial-gradient(ellipse closest-side at 50% 50%, #000, transparent);
                        mask-image: radial-gradient(ellipse closest-side at 50% 50%, #000, transparent)"></div>
            <div style="width: 100px; height: 52px; border-radius: 10px;
                        background: conic-gradient(from 45deg at 30px 26px, #22d3ee, #a855f7, #f43f5e, #22d3ee)"></div>
          </div>
        </div>
    "#,
    )
    .size(240, 132)
    .text()
    .loosen(
        Limits {
            off_pixels: 0.02,
            mean: 0.65,
        },
        "Text keeps colored subpixel edges and repeating masked stripes are smoothed analytically; Chromium turns text gray and leaves stripes jagged",
    ),
];

pub const FLAWS: &[Case] = &[];

fn view(_: Scope) -> Element {
    column()
        .padding(16.0)
        .child(row().width(160.0).height(70.0).bg(linear_gradient(
            110.0,
            [
                (0.0, Color::hex(0x164570)),
                (0.65, Color::hex(0x85dbc9)),
                (1.0, Color::hex(0xe8ba75)),
            ],
        )))
}

fn hex(stops: &[(f32, u32)]) -> Vec<(f32, Color)> {
    stops.iter().map(|&(at, c)| (at, Color::hex(c))).collect()
}

fn bar(width: f32, height: f32, gradient: Gradient) -> Element {
    row().width(width).height(height).bg(gradient)
}

fn stops(_: Scope) -> Element {
    column()
        .padding(10.0)
        .gap(10.0)
        .align(Align::Start)
        .child(bar(
            220.0,
            34.0,
            linear_gradient(
                90.0,
                hex(&[
                    (0.33, 0xef4444),
                    (0.33, 0xfbbf24),
                    (0.66, 0xfbbf24),
                    (0.66, 0x10b981),
                ]),
            ),
        ))
        .child(bar(
            220.0,
            34.0,
            linear_gradient(
                90.0,
                hex(&[
                    (0.1, 0x111827),
                    (0.3, 0x38bdf8),
                    (0.35, 0xf8fafc),
                    (0.8, 0xf472b6),
                    (0.95, 0x111827),
                ]),
            ),
        ))
        .child(
            bar(
                101.0,
                40.0,
                linear_gradient(45.0, hex(&[(0.5, 0x1d4ed8), (0.5, 0xfde047)])),
            )
            .radius(14.0),
        )
}

fn radial(_: Scope) -> Element {
    row()
        .align(Align::Start)
        .gap(10.0)
        .padding(10.0)
        .child(bar(
            130.0,
            70.0,
            radial_gradient(hex(&[(0.0, 0xfef08a), (0.6, 0xdc2626), (1.0, 0x1e1b4b)])),
        ))
        .child(
            bar(
                70.0,
                112.0,
                radial_gradient(hex(&[(0.0, 0xffffff), (1.0, 0x0e7490)])),
            )
            .radius(30.0),
        )
}

fn conic(_: Scope) -> Element {
    row()
        .align(Align::Start)
        .gap(10.0)
        .padding(10.0)
        .child(
            bar(
                90.0,
                90.0,
                conic_gradient(
                    0.0,
                    hex(&[
                        (0.0, 0xef4444),
                        (0.25, 0xeab308),
                        (0.5, 0x22c55e),
                        (0.75, 0x3b82f6),
                        (1.0, 0xef4444),
                    ]),
                ),
            )
            .radius(45.0),
        )
        .child(bar(
            120.0,
            70.0,
            conic_gradient(
                45.0,
                hex(&[
                    (0.25, 0x111827),
                    (0.25, 0xf8fafc),
                    (0.75, 0xf8fafc),
                    (1.0, 0x7c3aed),
                ]),
            ),
        ))
}

fn oklch(_: Scope) -> Element {
    let two = |a, b| linear_gradient(90.0, [Color::hex(a), Color::hex(b)]);
    column()
        .padding(10.0)
        .gap(8.0)
        .align(Align::Start)
        .child(bar(220.0, 26.0, two(0x2563eb, 0xfacc15)))
        .child(bar(220.0, 26.0, two(0x2563eb, 0xfacc15).oklch()))
        .child(bar(
            220.0,
            26.0,
            linear_gradient(
                90.0,
                hex(&[(0.0, 0xdc2626), (0.5, 0x16a34a), (1.0, 0xdc2626)]),
            )
            .oklch(),
        ))
        .child(bar(
            90.0,
            34.0,
            radial_gradient([Color::hex(0xf0abfc), Color::hex(0x0f766e)]).oklch(),
        ))
}

fn fade(_: Scope) -> Element {
    let strip = |top, from: Color, to: Color| {
        row()
            .absolute()
            .left(10.0)
            .top(top)
            .width(220.0)
            .height(40.0)
            .bg(linear_gradient(90.0, [from, to]))
    };
    stack()
        .width(240.0)
        .height(110.0)
        .bg(Color::hex(0x1e293b))
        .child(strip(10.0, Color::hex(0xef4444), Color::TRANSPARENT))
        .child(strip(
            60.0,
            Color::WHITE,
            Color::hex(0x22c55e).with_alpha(0.0),
        ))
}

fn layered(_: Scope) -> Element {
    let white = |a| Color::rgba8(255, 255, 255, a);
    let black = |a| Color::rgba8(0, 0, 0, a);
    let layer = |gradient: Gradient| {
        row()
            .absolute()
            .left(0.0)
            .top(0.0)
            .width(220.0)
            .height(130.0)
            .radius(18.0)
            .bg(gradient)
    };
    column().padding(10.0).child(
        stack()
            .width(220.0)
            .height(130.0)
            .child(layer(linear_gradient(
                90.0,
                [Color::hex(0x7c3aed), Color::hex(0xf97316)],
            )))
            .child(layer(linear_gradient(
                0.0,
                [(0.0, black(0xaa)), (0.6, black(0))],
            )))
            .child(layer(radial_gradient([
                (0.0, white(0xcc)),
                (0.45, white(0)),
            ]))),
    )
}

fn radial_circle(_: Scope) -> Element {
    row()
        .padding(10.0)
        .gap(10.0)
        .align(Align::Start)
        .child(bar(
            70.0,
            90.0,
            radial_gradient(hex(&[(0.0, 0xfef08a), (0.6, 0xdc2626), (1.0, 0x1e1b4b)]))
                .circle()
                .at(pct(25.0), pct(40.0))
                .extent(RadialExtent::ClosestSide),
        ))
        .child(bar(
            70.0,
            90.0,
            radial_gradient([Color::hex(0xfef08a), Color::hex(0x0e7490)])
                .circle()
                .at(pct(25.0), pct(40.0))
                .extent(RadialExtent::FarthestSide),
        ))
        .child(bar(
            60.0,
            90.0,
            radial_gradient(hex(&[(0.0, 0xffffff), (0.7, 0x7c3aed), (1.0, 0x1e1b4b)]))
                .at(36.0, 26.0)
                .circle_radius(28.0),
        ))
}

fn radial_ellipse(_: Scope) -> Element {
    column()
        .padding(10.0)
        .gap(8.0)
        .align(Align::Start)
        .child(bar(
            220.0,
            34.0,
            radial_gradient(hex(&[(0.0, 0xfef08a), (0.6, 0xdc2626), (1.0, 0x1e1b4b)]))
                .ellipse()
                .extent(RadialExtent::FarthestCorner),
        ))
        .child(bar(
            220.0,
            34.0,
            radial_gradient([Color::hex(0xf0abfc), Color::hex(0x0f766e)])
                .ellipse()
                .at(pct(35.0), pct(50.0))
                .extent(RadialExtent::ClosestSide),
        ))
        .child(bar(
            220.0,
            34.0,
            radial_gradient(hex(&[(0.0, 0xffffff), (0.75, 0x2563eb), (1.0, 0x0f172a)]))
                .radii(46.0, 18.0),
        ))
}

fn conic_center(_: Scope) -> Element {
    row()
        .padding(10.0)
        .gap(10.0)
        .align(Align::Start)
        .child(bar(
            105.0,
            90.0,
            conic_gradient(
                0.0,
                hex(&[
                    (0.0, 0xef4444),
                    (0.25, 0xeab308),
                    (0.5, 0x22c55e),
                    (0.75, 0x3b82f6),
                    (1.0, 0xef4444),
                ]),
            )
            .at(pct(25.0), pct(70.0)),
        ))
        .child(bar(
            105.0,
            90.0,
            conic_gradient(
                30.0,
                [
                    Color::hex(0x0ea5e9),
                    Color::hex(0xa855f7),
                    Color::hex(0xf97316),
                    Color::hex(0x0ea5e9),
                ],
            )
            .at(80.0, 22.0),
        ))
}

fn repeating(_: Scope) -> Element {
    row()
        .width(240.0)
        .padding(10.0)
        .gap(8.0)
        .wrap(true)
        .align(Align::Start)
        .child(bar(
            106.0,
            48.0,
            linear_gradient(
                45.0,
                [
                    (px(0.0), Color::hex(0x1d4ed8)),
                    (px(10.0), Color::hex(0x1d4ed8)),
                    (px(10.0), Color::hex(0xfde047)),
                    (px(20.0), Color::hex(0xfde047)),
                ],
            )
            .repeat(),
        ))
        .child(bar(
            106.0,
            48.0,
            linear_gradient(
                90.0,
                [
                    (px(0.0), Color::hex(0xef4444)),
                    (px(7.0), Color::hex(0xef4444)),
                    (px(7.0), Color::hex(0xf8fafc)),
                    (px(14.0), Color::hex(0xf8fafc)),
                ],
            )
            .repeat(),
        ))
        .child(bar(
            106.0,
            56.0,
            radial_gradient([
                (px(0.0), Color::hex(0x0f172a)),
                (px(6.0), Color::hex(0x0f172a)),
                (px(6.0), Color::hex(0x38bdf8)),
                (px(12.0), Color::hex(0x38bdf8)),
            ])
            .repeat(),
        ))
        .child(bar(
            106.0,
            56.0,
            conic_gradient(
                0.0,
                hex(&[
                    (0.0, 0x111827),
                    (0.125, 0x111827),
                    (0.125, 0xf59e0b),
                    (0.25, 0xf59e0b),
                ]),
            )
            .repeat(),
        ))
}

fn pixel_stops(_: Scope) -> Element {
    column()
        .padding(10.0)
        .gap(8.0)
        .align(Align::Start)
        .child(bar(
            220.0,
            28.0,
            linear_gradient(
                90.0,
                [
                    (px(0.0), Color::hex(0x1e293b)),
                    (px(40.0), Color::hex(0x38bdf8)),
                    (px(140.0), Color::hex(0xf472b6)),
                    (px(180.0), Color::hex(0xfef08a)),
                ],
            ),
        ))
        .child(bar(
            220.0,
            48.0,
            radial_gradient([
                (px(0.0), Color::hex(0xffffff)),
                (px(20.0), Color::hex(0x0284c7)),
                (px(64.0), Color::hex(0x1e1b4b)),
            ])
            .at(30.0, 24.0),
        ))
        .child(bar(
            220.0,
            28.0,
            linear_gradient(
                90.0,
                [
                    (px(24.0), Color::hex(0xef4444)),
                    (pct(50.0), Color::hex(0xfbbf24)),
                    (px(180.0), Color::hex(0x10b981)),
                ],
            ),
        ))
}

fn color_paths(_: Scope) -> Element {
    let two = |a, b| linear_gradient(90.0, [Color::hex(a), Color::hex(b)]);
    column()
        .padding(10.0)
        .gap(6.0)
        .align(Align::Start)
        .child(bar(
            220.0,
            16.0,
            two(0xef4444, 0xf59e0b).oklch().hue(HueArc::Longer),
        ))
        .child(bar(
            220.0,
            16.0,
            two(0x3b82f6, 0xef4444).oklch().hue(HueArc::Increasing),
        ))
        .child(bar(
            220.0,
            16.0,
            two(0x3b82f6, 0xef4444).oklch().hue(HueArc::Decreasing),
        ))
        .child(bar(220.0, 16.0, two(0x2563eb, 0xfacc15).oklab()))
        .child(bar(220.0, 16.0, two(0xef4444, 0x22c55e).linear_srgb()))
        .child(bar(
            220.0,
            16.0,
            two(0xef4444, 0xf59e0b).hsl().hue(HueArc::Longer),
        ))
        .child(bar(
            220.0,
            16.0,
            two(0x000000, 0xffffff).midpoint(0, pct(20.0)),
        ))
        .child(bar(
            220.0,
            16.0,
            two(0x2563eb, 0xfacc15).midpoint(0, pct(75.0)),
        ))
}

fn reuse_dark(_: Scope) -> Element {
    column()
        .width(240.0)
        .height(132.0)
        .padding(12.0)
        .gap(10.0)
        .bg(Color::hex(0x0f172a))
        .child(
            text("Spectrum")
                .font_size(28.0)
                .font_weight(700)
                .line_height(1.1)
                .text_fill(
                    linear_gradient(90.0, [Color::hex(0xf97316), Color::hex(0xfbbf24)])
                        .oklch()
                        .hue(HueArc::Longer),
                ),
        )
        .child(
            row()
                .gap(10.0)
                .child(
                    row()
                        .width(100.0)
                        .height(52.0)
                        .bg(linear_gradient(
                            45.0,
                            [
                                (px(0.0), Color::hex(0x38bdf8)),
                                (px(8.0), Color::hex(0x38bdf8)),
                                (px(8.0), Color::hex(0x1e293b)),
                                (px(16.0), Color::hex(0x1e293b)),
                            ],
                        )
                        .repeat())
                        .mask(
                            radial_gradient([Color::BLACK, Color::TRANSPARENT])
                                .ellipse()
                                .extent(RadialExtent::ClosestSide),
                        ),
                )
                .child(
                    canvas(|p, size| {
                        p.fill_rounded(
                            Rect::new(0.0, 0.0, size.width, size.height),
                            10.0,
                            conic_gradient(
                                45.0,
                                [
                                    Color::hex(0x22d3ee),
                                    Color::hex(0xa855f7),
                                    Color::hex(0xf43f5e),
                                    Color::hex(0x22d3ee),
                                ],
                            )
                            .at(30.0, 26.0),
                        );
                    })
                    .width(100.0)
                    .height(52.0),
                ),
        )
}
