use mara_cpu::{CpuRenderer, Damage, Target};
use mara_scene::{
    Brush, ConicGradient, DamageTracker, ExtendMode, GlyphSource, GradientStop, LinearGradient, Op,
    RadialGradient, RectOp, Scene, Shape,
};
use mara_types::{Color, Point, Rect};
use std::sync::Arc;

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &mara_scene::GlyphKey) -> Option<mara_scene::GlyphBitmap> {
        None
    }
}

fn render(scene: &Scene) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut pixels = vec![0u32; (w * h) as usize];
    let mut renderer = CpuRenderer::new();
    let mut target = Target::new(&mut pixels, w, h);
    renderer.render(scene, &Damage::Full, &mut NoGlyphs, &mut target);
    pixels
}

fn fill_scene(size: (u32, u32), brush: Brush) -> Scene {
    let mut s = Scene::new(size, Color::TRANSPARENT);
    s.push(Op::Rect(RectOp::new(
        Shape::rect(Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32)),
        brush,
    )));
    s
}

#[test]
fn repeating_diagonal_stripes_are_antialiased() {
    let mut g = LinearGradient::new(
        Point::new(0.0, 0.0),
        Point::new(16.0, 16.0),
        [
            GradientStop::new(0.0, Color::hex(0xff0000)),
            GradientStop::new(0.5, Color::hex(0xff0000)),
            GradientStop::new(0.5, Color::hex(0x0000ff)),
            GradientStop::new(1.0, Color::hex(0x0000ff)),
        ],
    );
    g.extend = ExtendMode::Repeat;
    let pixels = render(&fill_scene((64, 64), Brush::Linear(Arc::new(g))));
    let mixed = pixels
        .iter()
        .filter(|&&p| {
            let r = (p >> 16) & 0xff;
            let b = p & 0xff;
            r > 20 && r < 235 && b > 20 && b < 235
        })
        .count();
    assert!(
        mixed > 0,
        "expected antialiased transition pixels on repeating diagonal stripes"
    );
}

#[test]
fn repeating_radial_hard_stops_are_antialiased() {
    let mut g = RadialGradient::new(
        Point::new(32.0, 32.0),
        10.0,
        [
            GradientStop::new(0.0, Color::hex(0xffffff)),
            GradientStop::new(0.5, Color::hex(0xffffff)),
            GradientStop::new(0.5, Color::hex(0x000000)),
            GradientStop::new(1.0, Color::hex(0x000000)),
        ],
    );
    g.extend = ExtendMode::Repeat;
    let pixels = render(&fill_scene((64, 64), Brush::Radial(Arc::new(g))));
    let mixed = pixels
        .iter()
        .filter(|&&p| {
            let r = (p >> 16) & 0xff;
            r > 20 && r < 235
        })
        .count();
    assert!(
        mixed > 0,
        "expected antialiased transition pixels on repeating radial rings"
    );
}

#[test]
fn degenerate_gradients_do_not_panic_or_hang() {
    let cases = [
        // No stops
        Brush::Linear(Arc::new(LinearGradient::new(
            Point::ZERO,
            Point::new(10.0, 0.0),
            [],
        ))),
        // Zero-length linear
        Brush::Linear(Arc::new(LinearGradient::new(
            Point::new(5.0, 5.0),
            Point::new(5.0, 5.0),
            [
                GradientStop::new(0.0, Color::BLACK),
                GradientStop::new(1.0, Color::WHITE),
            ],
        ))),
        // One stop, repeating
        {
            let mut g = LinearGradient::new(
                Point::ZERO,
                Point::new(10.0, 0.0),
                [GradientStop::new(0.5, Color::hex(0x123456))],
            );
            g.extend = ExtendMode::Repeat;
            Brush::Linear(Arc::new(g))
        },
        // Equal stop offsets, repeating
        {
            let mut g = RadialGradient::new(
                Point::new(8.0, 8.0),
                10.0,
                [
                    GradientStop::new(0.5, Color::BLACK),
                    GradientStop::new(0.5, Color::WHITE),
                ],
            );
            g.extend = ExtendMode::Repeat;
            Brush::Radial(Arc::new(g))
        },
        // Zero radius
        Brush::Radial(Arc::new(RadialGradient::new(
            Point::new(8.0, 8.0),
            0.0,
            [
                GradientStop::new(0.0, Color::BLACK),
                GradientStop::new(1.0, Color::WHITE),
            ],
        ))),
        // Zero vertical radius ellipse
        Brush::Radial(Arc::new(RadialGradient::ellipse(
            Point::new(8.0, 8.0),
            12.0,
            0.0,
            [
                GradientStop::new(0.0, Color::BLACK),
                GradientStop::new(1.0, Color::WHITE),
            ],
        ))),
        // Unsorted stops
        Brush::Linear(Arc::new(LinearGradient::new(
            Point::ZERO,
            Point::new(16.0, 0.0),
            [
                GradientStop::new(0.8, Color::hex(0xff0000)),
                GradientStop::new(0.2, Color::hex(0x00ff00)),
                GradientStop::new(0.5, Color::hex(0x0000ff)),
            ],
        ))),
        // NaN values everywhere
        {
            let mut g = LinearGradient::new(
                Point::new(f32::NAN, 0.0),
                Point::new(16.0, f32::NAN),
                [
                    GradientStop::new(f32::NAN, Color::BLACK),
                    GradientStop::new(1.0, Color::WHITE),
                ],
            );
            g.extend = ExtendMode::Repeat;
            Brush::Linear(Arc::new(g))
        },
        {
            let mut g = RadialGradient::new(
                Point::new(8.0, 8.0),
                f32::NAN,
                [
                    GradientStop::new(0.0, Color::BLACK),
                    GradientStop::new(1.0, Color::WHITE),
                ],
            );
            g.extend = ExtendMode::Repeat;
            Brush::Radial(Arc::new(g))
        },
        {
            let mut g = ConicGradient::new(
                Point::new(8.0, 8.0),
                f32::NAN,
                [
                    GradientStop::new(0.0, Color::BLACK),
                    GradientStop::new(1.0, Color::WHITE),
                ],
            );
            g.extend = ExtendMode::Repeat;
            Brush::Conic(Arc::new(g))
        },
        // Tiny repeat period (huge repeats)
        {
            let mut g = LinearGradient::new(
                Point::ZERO,
                Point::new(16.0, 0.0),
                [
                    GradientStop::new(0.0, Color::BLACK),
                    GradientStop::new(1.0e-6, Color::WHITE),
                ],
            );
            g.extend = ExtendMode::Repeat;
            Brush::Linear(Arc::new(g))
        },
    ];
    for brush in cases {
        let pixels = render(&fill_scene((16, 16), brush));
        assert_eq!(pixels.len(), 256);
    }
}

#[test]
fn elliptical_radial_gradient_uses_aspect_and_preserves_circle_on_radius_change() {
    let mut circle = RadialGradient::new(
        Point::new(10.0, 10.0),
        5.0,
        [
            GradientStop::new(0.0, Color::BLACK),
            GradientStop::new(1.0, Color::WHITE),
        ],
    );
    circle.radius = 20.0;
    assert_eq!(circle.aspect, 1.0);

    let g = RadialGradient::ellipse(
        Point::new(40.5, 20.5),
        30.0,
        10.0,
        [
            GradientStop::new(0.0, Color::hex(0xff0000)),
            GradientStop::new(1.0, Color::hex(0x0000ff)),
        ],
    );
    let w = 80;
    let pixels = render(&fill_scene((w, 40), Brush::Radial(Arc::new(g))));
    let at = |x: usize, y: usize| pixels[y * w as usize + x];
    // At center (40, 20): red
    assert_eq!(at(40, 20), 0xffff0000);
    // At (40 + 30, 20): blue (offset 1.0 horizontally)
    assert_eq!(at(70, 20), 0xff0000ff);
    // At (40, 20 + 10): blue (offset 1.0 vertically)
    assert_eq!(at(40, 30), 0xff0000ff);
    // At (40 + 15, 20) and (40, 20 + 5): equal midpoint (~purple)
    let mid_x = at(55, 20);
    let mid_y = at(40, 25);
    assert!(((mid_x >> 16) & 0xff).abs_diff((mid_y >> 16) & 0xff) <= 1);
    assert!((mid_x & 0xff).abs_diff(mid_y & 0xff) <= 1);
    assert!((120..=135).contains(&((mid_x >> 16) & 0xff)));
}

#[test]
fn repeating_conic_and_seam_are_antialiased() {
    let mut conic = ConicGradient::new(
        Point::new(32.0, 32.25),
        0.0,
        [
            GradientStop::new(0.0, Color::hex(0xff0000)),
            GradientStop::new(0.125, Color::hex(0x0000ff)),
        ],
    );
    conic.extend = ExtendMode::Repeat;
    let pixels = render(&fill_scene((64, 64), Brush::Conic(Arc::new(conic))));
    // At pixel (56, 32) center (56.5, 32.5), angle 0 crosses 0.25 px away.
    let seam = pixels[32 * 64 + 56];
    let r = (seam >> 16) & 0xff;
    let b = seam & 0xff;
    assert!(
        r > 40 && b > 40,
        "expected smoothed wrap seam pixel, got {seam:#010x}"
    );
}

#[test]
fn hard_edges_between_two_circles_are_smooth_and_moving_them_leaves_no_traces() {
    let scene = |x: f32| {
        let white = GradientStop::new(0.0, Color::WHITE);
        let black = GradientStop::new(1.0, Color::BLACK);
        let mut g = RadialGradient::new(Point::new(40.0, 30.0), 10.0, [white, black]);
        g.stops = [
            white,
            GradientStop::new(0.5, Color::WHITE),
            GradientStop::new(0.5, Color::BLACK),
            black,
        ]
        .into();
        g.extend = ExtendMode::Repeat;
        g.focus = Some((Point::new(x, 28.0), 1.0));
        let mut s = Scene::new((80, 60), Color::hex(0x3b82f6));
        s.push(Op::Rect(RectOp::new(
            Shape::rect(Rect::new(4.0, 4.0, 70.0, 50.0)),
            Brush::Radial(Arc::new(g)),
        )));
        s
    };
    let after = scene(37.0);
    let mut kept = render(&scene(36.0));
    let grays = kept
        .iter()
        .filter(|&&p| (40..216).contains(&(p & 0xff)) && p & 0xff == p >> 8 & 0xff)
        .count();
    assert!(grays > 100, "{grays} soft pixels");
    let fresh = render(&after);
    assert_ne!(kept, fresh);
    let mut tracker = DamageTracker::new();
    tracker.update(&scene(36.0));
    let damage = tracker.update(&after);
    let mut target = Target::new(&mut kept, 80, 60);
    CpuRenderer::new().render(&after, &damage, &mut NoGlyphs, &mut target);
    assert!(kept == fresh, "{damage:?}");
}
