use crate::{Case, case};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;

pub const CASES: &[Case] = &[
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
