use mara_scene::host::WindowContent;
use mara_scene::{Brush, ColorSpace, ExtendMode, Op};
use mara_ui::prelude::*;
use mara_ui::{Gradient, Stops, Ui, UiConfig};

fn rect_brush(
    view: impl FnOnce(Scope) -> Element + 'static,
    size: (f32, f32),
    scale: f32,
) -> Brush {
    let mut ui = Ui::new(
        view,
        UiConfig {
            size: Size::new(size.0, size.1),
            scale,
            ..UiConfig::default()
        },
    );
    let frame = ui.frame(std::time::Instant::now());
    frame
        .scene
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Rect(r) => Some(r.brush.clone()),
            _ => None,
        })
        .expect("expected a rect op")
}

#[test]
fn gradient_type_sizes_do_not_grow() {
    assert!(
        size_of::<Gradient>() <= 40,
        "Gradient={}",
        size_of::<Gradient>()
    );
    assert!(size_of::<Stops>() <= 16, "Stops={}", size_of::<Stops>());
    assert!(
        size_of::<Background>() <= 48,
        "Background={}",
        size_of::<Background>()
    );
}

#[test]
fn pixel_stops_resolve_and_scale_with_device_scale() {
    let view = |_: Scope| {
        column().child(row().width(200.0).height(40.0).bg(linear_gradient(
            90.0,
            [(px(0.0), Color::BLACK), (px(50.0), Color::WHITE)],
        )))
    };
    let b1 = rect_brush(view, (200.0, 40.0), 1.0);
    let b2 = rect_brush(view, (200.0, 40.0), 1.25);
    let (Brush::Linear(g1), Brush::Linear(g2)) = (b1, b2) else {
        panic!("expected linear brushes");
    };
    assert!((g1.stops[1].offset - 0.25).abs() < 1.0e-5);
    assert!((g2.stops[1].offset - 0.25).abs() < 1.0e-5);
    assert!((g1.end.x - g1.start.x - 200.0).abs() < 1.0e-4);
    assert!((g2.end.x - g2.start.x - 250.0).abs() < 1.0e-4);
}

#[test]
fn radial_circle_and_ellipse_sizes_match_css_extents() {
    let check = |g: Gradient| {
        let b = rect_brush(
            move |_: Scope| row().width(200.0).height(100.0).bg(g),
            (200.0, 100.0),
            1.0,
        );
        match b {
            Brush::Radial(r) => (r.center, r.radius, r.radius * r.aspect),
            _ => panic!("expected radial brush"),
        }
    };
    let stops = [Color::BLACK, Color::WHITE];

    let (c, rx, ry) = check(
        radial_gradient(stops)
            .circle()
            .at(40.0, 30.0)
            .extent(RadialExtent::ClosestSide),
    );
    assert_eq!(c, Point::new(40.0, 30.0));
    assert!((rx - 30.0).abs() < 1.0e-4 && rx == ry);

    let (_, rx, ry) = check(
        radial_gradient(stops)
            .circle()
            .at(40.0, 30.0)
            .extent(RadialExtent::FarthestSide),
    );
    assert!((rx - 160.0).abs() < 1.0e-4 && rx == ry);

    let (_, rx, ry) = check(
        radial_gradient(stops)
            .ellipse()
            .at(pct(50.0), pct(50.0))
            .extent(RadialExtent::ClosestSide),
    );
    assert!((rx - 100.0).abs() < 1.0e-4 && (ry - 50.0).abs() < 1.0e-4);

    let (_, rx, ry) = check(
        radial_gradient(stops)
            .ellipse()
            .at(pct(50.0), pct(50.0))
            .extent(RadialExtent::FarthestCorner),
    );
    assert!(
        (rx - 100.0 * std::f32::consts::SQRT_2).abs() < 1.0e-3
            && (ry - 50.0 * std::f32::consts::SQRT_2).abs() < 1.0e-3
    );

    let (_, rx, ry) = check(radial_gradient(stops).radii(80.0, px(25.0)).at(50.0, 50.0));
    assert!((rx - 80.0).abs() < 1.0e-4 && (ry - 25.0).abs() < 1.0e-4);
}

#[test]
fn conic_own_center_and_repeat_mode_propagate() {
    let b = rect_brush(
        |_: Scope| {
            row()
                .width(100.0)
                .height(80.0)
                .bg(conic_gradient(90.0, [Color::BLACK, Color::WHITE])
                    .at(px(20.0), pct(75.0))
                    .repeat())
        },
        (100.0, 80.0),
        1.0,
    );
    let Brush::Conic(c) = b else {
        panic!("expected conic brush");
    };
    assert_eq!(c.center, Point::new(20.0, 60.0));
    assert!((c.start_angle - 0.0).abs() < 1.0e-5);
    assert_eq!(c.extend, ExtendMode::Repeat);
}

#[test]
fn oklch_hue_directions_and_midpoints_bake_into_stops() {
    // Red (~29 deg) to orange-yellow (~85 deg): shorter is ~56 deg, longer is ~304 deg.
    let longer = rect_brush(
        |_: Scope| {
            row().width(200.0).height(20.0).bg(linear_gradient(
                90.0,
                [Color::oklch(0.65, 0.2, 30.0), Color::oklch(0.65, 0.2, 90.0)],
            )
            .oklch()
            .hue(HueArc::Longer))
        },
        (200.0, 20.0),
        1.0,
    );
    let Brush::Linear(g) = longer else {
        panic!("expected linear brush");
    };
    assert_eq!(g.space, ColorSpace::Oklch);
    assert!(
        g.stops.len() >= 3,
        "longer hue arc must split into sub-spans"
    );

    // Midpoint at 20% shifts the 50% mix earlier and emits baked stops.
    let mid = rect_brush(
        |_: Scope| {
            row()
                .width(200.0)
                .height(20.0)
                .bg(linear_gradient(90.0, [Color::BLACK, Color::WHITE]).midpoint(0, pct(20.0)))
        },
        (200.0, 20.0),
        1.0,
    );
    let Brush::Linear(m) = mid else {
        panic!("expected linear brush");
    };
    assert_eq!(m.space, ColorSpace::Srgb);
    assert!(m.stops.len() > 2);

    // Other color spaces bake cleanly into sRGB stops.
    for g in [
        linear_gradient(90.0, [Color::hex(0x2563eb), Color::hex(0xfacc15)]).oklab(),
        linear_gradient(90.0, [Color::hex(0x2563eb), Color::hex(0xfacc15)]).linear_srgb(),
        linear_gradient(90.0, [Color::hex(0xff0000), Color::hex(0x0000ff)])
            .hsl()
            .hue(HueArc::Increasing),
    ] {
        let b = rect_brush(
            move |_: Scope| row().width(200.0).height(20.0).bg(g),
            (200.0, 20.0),
            1.0,
        );
        let Brush::Linear(lin) = b else {
            panic!("expected linear brush");
        };
        assert_eq!(lin.space, ColorSpace::Srgb);
        assert!(lin.stops.len() >= 2);
    }
}

#[test]
fn degenerate_ui_gradients_are_safe() {
    let cases = [
        linear_gradient(90.0, Vec::<(f32, Color)>::new()),
        linear_gradient(90.0, [Color::BLACK]).repeat(),
        linear_gradient(
            90.0,
            [(px(f32::NAN), Color::BLACK), (px(0.0), Color::WHITE)],
        )
        .midpoint(0, px(f32::INFINITY))
        .repeat(),
        radial_gradient([Color::BLACK, Color::WHITE])
            .circle_radius(0.0)
            .repeat(),
        radial_gradient([Color::BLACK, Color::WHITE])
            .radii(f32::NAN, -10.0)
            .at(f32::NAN, f32::INFINITY),
    ];
    for g in cases {
        let _ = rect_brush(
            move |_: Scope| row().width(100.0).height(40.0).bg(g),
            (100.0, 40.0),
            1.0,
        );
    }
}
