use crate::{Case, Limits, case};
use mara_ui::{Gradient, prelude::*};

const EDGE: &str = "Mara and Skia compute the coverage of curved edges slightly differently; the outlines match at 8x";

pub const CASES: &[Case] = &[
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
