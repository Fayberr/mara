use crate::{Case, Limits, case};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;

const CURVE_SMOOTHING: &str =
    "Turned glyphs use grayscale coverage in Mara and colored subpixel coverage in Chromium.";

pub const CASES: &[Case] = &[
    case("vector-text-path", curved_label, CURVED_LABEL)
        .text()
        .loosen(Limits { off_pixels: 0.024, mean: 0.90 }, CURVE_SMOOTHING),
    case("vector-text-path-125", curved_label, CURVED_LABEL)
        .scale(1.25)
        .text()
        .loosen(Limits { off_pixels: 0.021, mean: 0.85 }, CURVE_SMOOTHING),
    case("vector-curves-gradient", curves, r##"
<div style="position:relative;width:200px;height:132px;margin:8px;background:#edf0e9">
  <svg width="200" height="132" viewBox="0 0 200 132" style="display:block">
    <path d="M12 92 Q24 14 72 24 C116 26 132 8 176 20 Q180 72 108 100 Z" fill="#55834d"/>
  </svg>
  <div style="position:absolute;left:36px;top:56px;width:144px;height:60px;
              clip-path:polygon(0px 60px,24px 12px,88px 0px,144px 40px,112px 60px);
              background:linear-gradient(180deg in srgb,#b74546,rgb(47 96 145 / .55))"></div>
</div>
"##).scale(1.25),
    case("vector-stroke-caps-joins", stroke_styles, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9" fill="none">
  <path d="M12 32 L52 12 L96 36" stroke="#b74546" stroke-width="6" stroke-linecap="butt" stroke-linejoin="miter"/>
  <path d="M28 66 L80 30 L124 70" stroke="#2f6091" stroke-width="10" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M68 110 L120 54 L180 86" stroke="#55834d" stroke-width="14" stroke-linecap="square" stroke-linejoin="bevel"/>
</svg>
"##),
    case("vector-moving-dashes-trace", dash_and_trace, r##"
<style>
@keyframes march { from { stroke-dashoffset:0 } to { stroke-dashoffset:20 } }
@keyframes draw { from { stroke-dashoffset:160 } to { stroke-dashoffset:0 } }
</style>
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9" fill="none">
  <path d="M16 28 H84 V56 H172" stroke="#b74546" stroke-width="6" stroke-dasharray="14 6 4 6"
        style="animation: march 400ms -200ms linear paused both"/>
  <path d="M20 88 H100 V120 H148" stroke="#d3ddd4" stroke-width="8"/>
  <path d="M20 88 H100 V120 H148" stroke="#2f6091" stroke-width="8" stroke-dasharray="160 160"
        style="animation: draw 400ms -200ms linear paused both"/>
</svg>
"##).animation().prepare(sample_dashes),
    case("vector-path-morph", morph, r##"
<style>
@keyframes fold {
  from { d:path('M 16 24 L 132 32 L 124 100 L 36 96 Z') }
  to { d:path('M 68 14 L 160 54 L 94 118 L 32 70 Z') }
}
</style>
<svg width="192" height="136" viewBox="0 0 192 136" style="display:block;margin:8px;background:#edf0e9">
  <path d="M16 24 L132 32 L124 100 L36 96 Z" fill="none" stroke="#ccd7cf"/>
  <path fill="#2f6091" fill-opacity=".72" style="animation:fold 400ms -200ms linear paused both"/>
</svg>
"##).animation().prepare(sample_morph),
    case("vector-many-marks", many_marks, r##"
<svg width="208" height="138" viewBox="0 0 208 138" style="display:block;margin:8px;background:#edf0e9">
  <defs>
    <pattern id="cells" x="11" y="12" width="9" height="9" patternUnits="userSpaceOnUse">
      <path d="M0 0h2v1H0ZM6 3h2v1H6ZM3 6h2v1H3Z" fill="#b74546"/>
      <path d="M3 0h2v1H3ZM0 3h2v1H0ZM6 6h2v1H6Z" fill="#2f6091"/>
      <path d="M6 0h2v1H6ZM3 3h2v1H3ZM0 6h2v1H0Z" fill="#55834d"/>
    </pattern>
  </defs>
  <rect x="11" y="12" width="180" height="120" fill="url(#cells)"/>
</svg>
"##),
    case("vector-program-pixels", pixels, r##"
<div style="margin:12px;padding:8px;background:#202632;width:76px;height:60px">
  <img src="assets/vector-pixels.png" style="display:block;width:48px;height:32px" alt="">
</div>
"##),
    case("vector-holes", holes, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9">
  <path fill-rule="evenodd" fill="#2f6091" d="M56 8 L88 112 L4 44 H108 L24 112 Z"/>
  <path fill-rule="evenodd" fill="#b74546" d="M116 20H196V110H116ZM132 36V94H180V36ZM144 48H168V82H144Z"/>
</svg>
"##).scale(1.25),
    case("vector-painted-lines", painted_lines, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9">
  <defs>
    <linearGradient id="warm" gradientUnits="userSpaceOnUse" x1="12" x2="188"><stop stop-color="#b74546"/><stop offset="1" stop-color="#2f6091"/></linearGradient>
    <pattern id="tile" width="16" height="16" patternUnits="userSpaceOnUse"><image href="assets/vector-tile.png" width="16" height="16"/></pattern>
  </defs>
  <g fill="none" stroke-width="16">
    <path d="M20 50 C60 -20 120 100 180 30" stroke="url(#warm)" stroke-linecap="round"/>
    <path d="M24 112 H96 V80 H184" stroke="url(#tile)"/>
  </g>
</svg>
"##),
    case("vector-fixed-line", fixed_line, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9">
  <g fill="none" stroke="#2f6091" stroke-width="3">
    <g transform="translate(10 12)"><path vector-effect="non-scaling-stroke" d="M0 0H20L10 16Z"/></g>
    <g transform="translate(46 12) scale(2.5)"><path vector-effect="non-scaling-stroke" d="M0 0H20L10 16Z"/></g>
    <g transform="translate(116 12) scale(4 7)"><path vector-effect="non-scaling-stroke" stroke-dasharray="9 5" d="M0 0H20L10 16Z"/></g>
  </g>
</svg>
"##).scale(1.25),
    case("vector-hard-edges", hard_edges, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9" shape-rendering="crispEdges">
  <circle cx="34" cy="34" r="24.3" fill="#2f6091"/>
  <g fill="none" stroke="#b74546">
    <path d="M70 10L120 32" stroke-width="1"/><path d="M70 18L120 58" stroke-width="2.2"/>
    <path d="M72 30C80 70 96 40 112 62" stroke-width="3" stroke-dasharray="9 5"/>
  </g>
  <path fill="#55834d" fill-rule="evenodd" d="M144 10H180A14 14 0 0 1 194 24V40A14 14 0 0 1 180 54H144A14 14 0 0 1 130 40V24A14 14 0 0 1 144 10ZM144 16A8 8 0 0 0 136 24V40A8 8 0 0 0 144 48H180A8 8 0 0 0 188 40V24A8 8 0 0 0 180 16Z"/>
  <g transform="translate(24 72) rotate(17) scale(3)"><path fill="#b74546" d="M0 0H8V8H16V16H8V8H0Z"/><path fill="#2f6091" d="M8 0H16V8H8V16H0V8H8Z"/><path fill="#e7b44b" d="M2 2H6V6H2Z"/></g>
  <g transform="translate(84 80) rotate(-9)"><rect width="42" height="34" rx="8" fill="#202632"/></g>
  <g transform="translate(138 76)"><path fill="#2f6091" d="M0 40L30 0L60 40Z"/><path fill="#b74546" d="M15 20H45L51.75 29H8.25Z"/></g>
</svg>
"##).scale(1.25),
    case("vector-nested", nested, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9">
  <defs><clipPath id="ring"><path clip-rule="evenodd" d="M0 0H60V60H0ZM18 18V42H42V18Z"/></clipPath>
    <clipPath id="plate"><rect width="70" height="40" rx="14"/></clipPath></defs>
  <g transform="translate(14 14) rotate(12 30 30)" clip-path="url(#ring)">
    <rect width="60" height="30" fill="#b74546"/><circle cx="30" cy="44" r="26" fill="#2f6091"/>
  </g>
  <g transform="translate(110 16) scale(1.2 .9)" opacity=".6">
    <g clip-path="url(#plate)"><rect width="70" height="40" fill="#55834d"/><circle cx="66" cy="36" r="20" fill="#202632"/></g>
  </g>
  <g transform="matrix(1 .2 -.4 1 120 74)" opacity=".5">
    <rect width="40" height="40" fill="#b74546"/><rect x="20" y="12" width="50" height="20" fill="#2f6091"/>
  </g>
</svg>
"##).scale(1.25),
    case("vector-nested-in-turned", nested_in_turned, r##"
<div style="transform:rotate(-14deg) scale(.8)"><svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9">
  <defs><clipPath id="ring"><path clip-rule="evenodd" d="M0 0H60V60H0ZM18 18V42H42V18Z"/></clipPath>
    <clipPath id="plate"><rect width="70" height="40" rx="14"/></clipPath></defs>
  <g transform="translate(14 14) rotate(12 30 30)" clip-path="url(#ring)">
    <rect width="60" height="30" fill="#b74546"/><circle cx="30" cy="44" r="26" fill="#2f6091"/>
  </g>
  <g transform="translate(110 16) scale(1.2 .9)" opacity=".6">
    <g clip-path="url(#plate)"><rect width="70" height="40" fill="#55834d"/><circle cx="66" cy="36" r="20" fill="#202632"/></g>
  </g>
  <g transform="matrix(1 .2 -.4 1 120 74)" opacity=".5">
    <rect width="40" height="40" fill="#b74546"/><rect x="20" y="12" width="50" height="20" fill="#2f6091"/>
  </g>
</svg></div>
"##).scale(1.25),
    case("vector-blend-filters", blend_filters, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9">
  <defs>
    <linearGradient id="away"><stop/><stop offset="1" stop-opacity="0"/></linearGradient>
    <mask id="fade" style="mask-type:alpha" maskUnits="userSpaceOnUse" x="112" y="76" width="84" height="48"><rect x="112" y="76" width="84" height="48" fill="url(#away)"/></mask>
  </defs>
  <g style="isolation:isolate">
    <rect width="208" height="136" fill="#edf0e9"/>
    <circle cx="40" cy="36" r="26" fill="#e7b44b"/>
    <circle cx="68" cy="36" r="26" fill="#2f6091" style="mix-blend-mode:multiply"/>
  </g>
  <g style="filter:drop-shadow(5px 6px 3px rgb(0 0 0 / .5))">
    <path d="M150 10 L186 58 H114 Z" fill="#b74546"/><circle cx="180" cy="22" r="10" fill="#55834d"/>
  </g>
  <g style="filter:blur(4px)"><rect x="20" y="82" width="70" height="34" fill="#55834d"/></g>
  <g mask="url(#fade)"><rect x="104" y="70" width="100" height="60" rx="10" fill="#202632"/></g>
</svg>
"##),
    case("vector-text", labels, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9">
  <defs><linearGradient id="ink"><stop stop-color="#b74546"/><stop offset="1" stop-color="#2f6091"/></linearGradient></defs>
  <g font-family="Inter" font-size="14">
    <path d="M36 8V104H200" fill="none" stroke="#202632"/>
    <text x="118" y="124" text-anchor="middle">Seconds</text>
    <text transform="translate(24 56) rotate(-90)" text-anchor="middle" fill="#55834d">Height</text>
    <text x="196" y="34" text-anchor="end" font-size="24" font-weight="700" fill="url(#ink)">Gradient</text>
    <text transform="translate(48 60) scale(1.5)" font-size="12">Scaled</text>
    <text transform="translate(120 92) rotate(-20)">Turned</text>
  </g>
</svg>
"##).scale(1.25).text().loosen(Limits { off_pixels: 0.032, mean: 1.35 },
        "Mara puts upright baselines on whole pixels, where Chromium leaves the text of an SVG between them. Turned letters are smoothed a little more, as in turned elements."),
    case("vector-turned-pattern", turned_pattern, r##"
<svg width="208" height="136" viewBox="0 0 208 136" style="display:block;margin:8px;background:#edf0e9">
  <defs><pattern id="turned" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="translate(20 10) rotate(30) scale(1.5)"><image href="assets/vector-tile.png" width="16" height="16"/></pattern></defs>
  <g fill="url(#turned)"><rect x="10" y="10" width="88" height="116" rx="16"/><circle cx="152" cy="68" r="48"/></g>
</svg>
"##).loosen(Limits { off_pixels: 0.001, mean: 0.67 },
        "The two filter the enlarged pixels of the turned picture with different rounding, at most 42 levels apart along the edges between colors."),
];

fn drawing(view: impl FnMut(&mut Painter, Size) + 'static, w: f32, h: f32) -> Element {
    column()
        .padding(8.0)
        .child(canvas(view).width(w).height(h).bg(Color::hex(0xedf0e9)))
}

fn parsed(data: &str) -> Path {
    Path::from_svg(data).expect("fixture path")
}

fn curves(_: Scope) -> Element {
    drawing(
        |p, _| {
            let mut wave = Path::new();
            wave.move_to(Point::new(12.0, 92.0))
                .quad_to(Point::new(24.0, 14.0), Point::new(72.0, 24.0))
                .cubic_to(
                    Point::new(116.0, 26.0),
                    Point::new(132.0, 8.0),
                    Point::new(176.0, 20.0),
                )
                .quad_to(Point::new(180.0, 72.0), Point::new(108.0, 100.0))
                .close();
            p.fill_path(wave, Color::hex(0x55834d));
            p.fill_path(
                parsed("M36 116 L60 68 L124 56 L180 96 L148 116 Z"),
                linear_gradient(
                    180.0,
                    [Color::hex(0xb74546), Color::hex(0x2f6091).with_alpha(0.55)],
                ),
            );
        },
        200.0,
        132.0,
    )
}

fn stroke_styles(_: Scope) -> Element {
    drawing(
        |p, _| {
            for (d, width, cap, join, color) in [
                (
                    "M12 32 L52 12 L96 36",
                    6.0,
                    LineCap::Butt,
                    LineJoin::Miter,
                    0xb74546,
                ),
                (
                    "M28 66 L80 30 L124 70",
                    10.0,
                    LineCap::Round,
                    LineJoin::Round,
                    0x2f6091,
                ),
                (
                    "M68 110 L120 54 L180 86",
                    14.0,
                    LineCap::Square,
                    LineJoin::Bevel,
                    0x55834d,
                ),
            ] {
                let mut stroke = Stroke::new(width);
                stroke.cap = cap;
                stroke.join = join;
                p.stroke(parsed(d), stroke, Color::hex(color));
            }
        },
        208.0,
        136.0,
    )
}

fn animation_trigger(run: impl FnMut() -> bool + 'static) -> Element {
    row()
        .absolute()
        .right(0.0)
        .bottom(0.0)
        .size(12.0)
        .test_id("animate")
        .on_click(run)
}

fn dash_and_trace(cx: Scope) -> Element {
    let target = cx.signal(0.0_f32);
    let elapsed = animated(target, (ms(400), Ease::LINEAR));
    stack()
        .child(drawing(
            move |p, _| {
                let t = elapsed.get();
                let mut dash = Stroke::new(6.0);
                dash.dashes = [14.0, 6.0, 4.0, 6.0].into();
                dash.dash_offset = t * 20.0;
                p.stroke(parsed("M16 28 H84 V56 H172"), dash, Color::hex(0xb74546));
                let trace = parsed("M20 88 H100 V120 H148");
                p.stroke(trace.clone(), Stroke::new(8.0), Color::hex(0xd3ddd4));
                let mut reveal = Stroke::new(8.0);
                reveal.dashes = [160.0, 160.0].into();
                reveal.dash_offset = 160.0 * (1.0 - t);
                p.stroke(trace, reveal, Color::hex(0x2f6091));
            },
            208.0,
            136.0,
        ))
        .child(animation_trigger(move || target.set(1.0)))
}

fn sample_dashes(app: &mut TestApp) {
    app.click(test_id("animate"));
    app.advance(200);
}

fn morph(cx: Scope) -> Element {
    let target = cx.signal(0.0_f32);
    let progress = animated(target, (ms(400), Ease::LINEAR));
    stack()
        .child(drawing(
            move |p, _| {
                let start = [(16.0, 24.0), (132.0, 32.0), (124.0, 100.0), (36.0, 96.0)];
                let end = [(68.0, 14.0), (160.0, 54.0), (94.0, 118.0), (32.0, 70.0)];
                p.stroke(
                    parsed("M16 24 L132 32 L124 100 L36 96 Z"),
                    Stroke::new(1.0),
                    Color::hex(0xccd7cf),
                );
                let t = progress.get();
                let mut outline = Path::new();
                for (i, ((x0, y0), (x1, y1))) in start.into_iter().zip(end).enumerate() {
                    let point = Point::new(x0 + t * (x1 - x0), y0 + t * (y1 - y0));
                    if i == 0 {
                        outline.move_to(point);
                    } else {
                        outline.line_to(point);
                    }
                }
                outline.close();
                p.fill_path(outline, Color::hex(0x2f6091).with_alpha(0.72));
            },
            192.0,
            136.0,
        ))
        .child(animation_trigger(move || target.set(1.0)))
}

fn sample_morph(app: &mut TestApp) {
    app.click(test_id("animate"));
    app.advance(200);
}

fn many_marks(_: Scope) -> Element {
    drawing(
        |p, _| {
            for y in 0..40 {
                for x in 0..60 {
                    let fill = [0xb74546, 0x2f6091, 0x55834d][(x + y) % 3];
                    p.fill_rect(
                        Rect::new(11.0 + x as f32 * 3.0, 12.0 + y as f32 * 3.0, 2.0, 1.0),
                        Color::hex(fill),
                    );
                }
            }
        },
        208.0,
        138.0,
    )
}

fn pixels(_: Scope) -> Element {
    let data = (0..32)
        .flat_map(|y| {
            (0..48).map(move |x| {
                if (x + 2 * y) % 13 < 4 {
                    0x995d_2a2a
                } else if x < 12 + y {
                    0xffe7_b44b
                } else {
                    0xff55_834d
                }
            })
        })
        .collect::<Vec<_>>();
    column().padding(12.0).child(
        column()
            .width(76.0)
            .height(60.0)
            .padding(8.0)
            .bg(Color::hex(0x202632))
            .child(
                image(Image::new(ImageId(18), (48, 32), 1, data))
                    .width(48.0)
                    .height(32.0),
            ),
    )
}

/// The same pixels as `assets/vector-tile.png`.
pub(super) fn tile() -> Image {
    let data = (0..16)
        .flat_map(|y| {
            (0..16).map(move |x| {
                if (2..6).contains(&x) && (2..6).contains(&y) {
                    0xffe7_b44b
                } else if (x / 8 + y / 8) % 2 == 0 {
                    0xffb7_4546
                } else {
                    0xff2f_6091
                }
            })
        })
        .collect::<Vec<_>>();
    Image::new(ImageId(19), (16, 16), 1, data)
}

const RED: Color = Color::hex(0xb74546);
const BLUE: Color = Color::hex(0x2f6091);
const GREEN: Color = Color::hex(0x55834d);
const DARK: Color = Color::hex(0x202632);

fn board(mut draw: impl FnMut(&mut Painter) + 'static) -> Element {
    drawing(move |p, _| draw(p), 208.0, 136.0)
}

fn holes(_: Scope) -> Element {
    board(|p| {
        let star = parsed("M56 8 L88 112 L4 44 H108 L24 112 Z");
        p.fill_path_rule(star, FillRule::EvenOdd, BLUE);
        let frames = parsed("M116 20H196V110H116ZM132 36V94H180V36ZM144 48H168V82H144Z");
        p.fill_path_rule(frames, FillRule::EvenOdd, RED);
    })
}

fn painted_lines(_: Scope) -> Element {
    board(|p| {
        let mut stroke = Stroke::new(16.0);
        let steps = parsed("M24 112 H96 V80 H184");
        p.stroke(steps, stroke.clone(), Pattern::new(tile()));
        stroke.cap = LineCap::Round;
        let wave = parsed("M20 50 C60 -20 120 100 180 30");
        p.stroke(wave, stroke, linear_gradient(90.0, [RED, BLUE]));
    })
}

fn fixed_line(_: Scope) -> Element {
    board(|p| {
        let shape = parsed("M0 0H20L10 16Z");
        let mut stroke = Stroke::new(3.0);
        for (x, zoom, dashes) in [
            (10.0, Affine::IDENTITY, vec![]),
            (46.0, Affine::scale(2.5, 2.5), vec![]),
            (116.0, Affine::scale(4.0, 7.0), vec![9.0, 5.0]),
        ] {
            stroke.dashes = dashes.into();
            p.transform(Affine::translate(x, 12.0) * zoom, |p| {
                p.stroke_fixed(shape.clone(), stroke.clone(), BLUE);
            });
        }
    })
}

fn hard_edges(_: Scope) -> Element {
    let tile = tile();
    board(move |p| {
        p.hard_edges(|p| {
            p.circle(Point::new(34.0, 34.0), 24.3, BLUE);
            let mut stroke = Stroke::new(1.0);
            let path = parsed("M70 10L120 32");
            p.stroke(path, stroke.clone(), RED);
            stroke.width = 2.2;
            p.stroke(parsed("M70 18L120 58"), stroke.clone(), RED);
            stroke.width = 3.0;
            stroke.dashes = [9.0, 5.0].into();
            p.stroke(parsed("M72 30C80 70 96 40 112 62"), stroke, RED);
            p.stroke_rect(Rect::new(130.0, 10.0, 64.0, 44.0), 14.0, 6.0, GREEN);
            p.translate(Point::new(24.0, 72.0), |p| {
                p.rotate(17.0, Point::ZERO, |p| {
                    let look = DrawImage::new().sharp();
                    p.image_with(tile.clone(), Rect::new(0.0, 0.0, 48.0, 48.0), look);
                });
            });
            p.translate(Point::new(84.0, 80.0), |p| {
                p.rotate(-9.0, Point::ZERO, |p| {
                    p.fill_rounded(Rect::new(0.0, 0.0, 42.0, 34.0), 8.0, Color::hex(0x202632));
                });
            });
            p.translate(Point::new(138.0, 76.0), |p| {
                p.clip_path(parsed("M0 40L30 0L60 40Z"), FillRule::NonZero, |p| {
                    p.fill_rect(Rect::new(0.0, 0.0, 60.0, 40.0), BLUE);
                    p.fill_rect(Rect::new(0.0, 20.0, 60.0, 9.0), RED);
                });
            });
        });
    })
}

fn nested(_: Scope) -> Element {
    board(nest)
}

fn nested_in_turned(_: Scope) -> Element {
    column().align(Align::Start).child(
        column()
            .width(240.0)
            .rotate(-14.0)
            .scale(0.8)
            .child(board(nest)),
    )
}

fn nest(p: &mut Painter) {
    p.translate(Point::new(14.0, 14.0), |p| {
        p.rotate(12.0, Point::new(30.0, 30.0), |p| {
            let ring = parsed("M0 0H60V60H0ZM18 18V42H42V18Z");
            p.clip_path(ring, FillRule::EvenOdd, |p| {
                p.fill_rect(Rect::new(0.0, 0.0, 60.0, 30.0), RED);
                p.circle(Point::new(30.0, 44.0), 26.0, BLUE);
            });
        });
    });
    p.transform(
        Affine::translate(110.0, 16.0) * Affine::scale(1.2, 0.9),
        |p| {
            p.group(0.6, |p| {
                let plate = Rect::new(0.0, 0.0, 70.0, 40.0);
                p.clip_rounded(plate, 14.0, |p| {
                    p.fill_rect(plate, GREEN);
                    p.circle(Point::new(66.0, 36.0), 20.0, DARK);
                });
            });
        },
    );
    p.transform(Affine::new(1.0, 0.2, -0.4, 1.0, 120.0, 74.0), |p| {
        p.group(0.5, |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), RED);
            p.fill_rect(Rect::new(20.0, 12.0, 50.0, 20.0), BLUE);
        });
    });
}

fn blend_filters(_: Scope) -> Element {
    board(|p| {
        p.circle(Point::new(40.0, 36.0), 26.0, Color::hex(0xe7b44b));
        p.group(BlendMode::Multiply, |p| {
            p.circle(Point::new(68.0, 36.0), 26.0, BLUE);
        });
        let shadow = Filter::DropShadow {
            offset: Point::new(5.0, 6.0),
            blur: 3.0,
            color: Color::BLACK.with_alpha(0.5),
        };
        p.group(shadow, |p| {
            p.fill_path(parsed("M150 10 L186 58 H114 Z"), RED);
            p.circle(Point::new(180.0, 22.0), 10.0, GREEN);
        });
        p.group(Filter::Blur(4.0), |p| {
            p.fill_rect(Rect::new(20.0, 82.0, 70.0, 34.0), GREEN);
        });
        let fade = linear_gradient(90.0, [Color::BLACK, Color::BLACK.with_alpha(0.0)]);
        let fade = DrawGroup::new().mask(Rect::new(112.0, 76.0, 84.0, 48.0), fade);
        p.group(fade, |p| {
            p.fill_rounded(Rect::new(104.0, 70.0, 100.0, 60.0), 10.0, DARK);
        });
    })
}

fn labels(_: Scope) -> Element {
    board(|p| {
        let label = DrawText::new().baseline();
        p.stroke(parsed("M36 8V104H200"), Stroke::new(1.0), DARK);
        p.text_with("Seconds", Point::new(118.0, 124.0), label.clone().center());
        p.translate(Point::new(24.0, 56.0), |p| {
            p.rotate(-90.0, Point::ZERO, |p| {
                p.text_with("Height", Point::ZERO, label.clone().center().fill(GREEN));
            });
        });
        let title = label.clone().end().size(24.0).weight(700);
        let title = title.fill(linear_gradient(90.0, [RED, BLUE]));
        p.text_with("Gradient", Point::new(196.0, 34.0), title);
        p.transform(
            Affine::translate(48.0, 60.0) * Affine::scale(1.5, 1.5),
            |p| {
                p.text_with("Scaled", Point::ZERO, label.clone().size(12.0));
            },
        );
        p.translate(Point::new(120.0, 92.0), |p| {
            p.rotate(-20.0, Point::ZERO, |p| {
                p.text_with("Turned", Point::ZERO, label);
            });
        });
    })
}

fn turned_pattern(_: Scope) -> Element {
    board(|p| {
        let pattern = Pattern::new(tile()).transform(
            Affine::translate(20.0, 10.0)
                * Affine::rotate(30_f32.to_radians())
                * Affine::scale(1.5, 1.5),
        );
        p.fill_rounded(Rect::new(10.0, 10.0, 88.0, 116.0), 16.0, pattern.clone());
        p.circle(Point::new(152.0, 68.0), 48.0, pattern);
    })
}

const CURVED_LABEL: &str = r##"
<svg width="240" height="160" style="display:block">
  <path id="arc" d="M22 96 C53 19 152 22 218 96" fill="none" stroke="#adbac8"/>
  <text fill="#152034" font-size="24" text-anchor="middle" style="font-optical-sizing:none">
    <textPath href="#arc" startOffset="50%">Harbor lights</textPath>
  </text>
</svg>
"##;

fn curved_label(_: Scope) -> Element {
    let path = Path::from_svg("M22 96 C53 19 152 22 218 96").expect("case path");
    let length = Route::new(&path).length();
    let options = PathText::new()
        .color(Color::hex(0x152034))
        .size(24.0)
        .start_offset(length * 0.5)
        .align(TextAlign::Center);
    canvas(move |p, _| {
        p.stroke_path(path.clone(), 1.0, Color::hex(0xadbac8));
        p.text_on_path("Harbor lights", &path, &options);
    })
    .width(240.0)
    .height(160.0)
}
