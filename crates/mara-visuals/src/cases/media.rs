use crate::{Case, case};
use mara_testing::TestApp;
use mara_ui::prelude::*;
use mara_ui::{VideoColor, VideoRotation};

pub const CASES: &[Case] = &[
    case("media-video-frames", video_frames, r#"
    <div style="padding: 12px; background: #1e293b; width: 280px; height: 180px; display: flex; flex-wrap: wrap; gap: 12px; align-content: flex-start">
      <img src="assets/media-frame.png" style="width: 128px; height: 72px; border-radius: 16px">
      <img src="assets/media-frame.png" style="width: 112px; height: 72px; object-fit: cover; border-radius: 36px">
      <img src="assets/media-frame.png" style="width: 80px; height: 72px; object-fit: contain; background: #f59e0b; border-radius: 6px">
      <img src="assets/media-frame.png" style="width: 72px; height: 72px; object-fit: cover; border-radius: 50%">
    </div>
"#)
    .size(280, 180)
    .scale(1.25),
    case("media-video-placeholder-corners", placeholder_corners, r#"
    <div style="padding: 16px; display: flex; gap: 16px">
      <div style="width: 120px; height: 72px; border-radius: 24px; background: #334155"></div>
      <div style="width: 120px; height: 72px; border-radius: 24px; border: 4px solid #e11d48; overflow: hidden">
        <div style="height: 100%; background: #334155"></div>
      </div>
    </div>
"#)
    .size(288, 104)
    .scale(1.25)
    // Against 32x32 samples of the round box Mara is 2 levels off at most, Chromium 79.
    .loosen(
        crate::Limits {
            off_pixels: 0.0023,
            mean: 0.15,
        },
        super::clipping::RIM_BLEED,
    ),
    case("media-camera", camera, r#"
    <div style="position: relative; width: 280px; height: 160px">
      <img src="assets/media-frame.png" style="position: absolute; left: 12px; top: 12px; width: 128px; height: 72px; transform: scaleX(-1)">
      <img src="assets/media-frame.png" style="position: absolute; left: 154px; top: 40px; width: 128px; height: 72px; transform: rotate(90deg)">
      <div style="position: absolute; left: 12px; top: 96px; width: 80px; height: 48px; border-radius: 10px; background: rgb(128,128,128)"></div>
    </div>
"#)
    .size(280, 160),
    case("media-playback", playback, "")
        .size(280, 180)
        .prepare(settle)
        .own("a browser draws its own video controls"),
    case("media-code-colors", code, r#"
    <style> .l { height: 20px; line-height: 20px; white-space: pre; font: 13px 'JetBrains Mono'; line-height: 20px }
            .k { color: #c084fc } .s { color: #4ade80 } .c { color: #64748b } .n { color: #fbbf24 } </style>
    <div style="margin: 10px; padding: 8px 12px; width: 260px; background: #0f172a; color: #e2e8f0; border-radius: 10px">
      <div class="l c">// count the words</div>
      <div class="l"><span class="k">fn</span> count(s: &amp;str) -&gt; usize {</div>
      <div class="l">    <span class="k">let</span> sep = <span class="s">" "</span>;</div>
      <div class="l">    s.split(sep).count() + <span class="n">0</span></div>
      <div class="l">}</div>
    </div>
"#)
    .size(280, 140)
    .text(),
    case("media-map", map, r##"
    <div style="margin: 10px; width: 220px; height: 140px; border-radius: 12px; overflow: hidden">
    <svg width="220" height="140" viewBox="0 0 220 140" style="display: block; background: #e8f0d8">
      <path d="M0 100 C50 80 80 130 130 110 C170 95 190 120 220 105 L220 140 L0 140 Z" fill="#93c5fd"/>
      <path d="M0 40 L90 55 L140 20 L220 30" fill="none" stroke="#ffffff" stroke-width="10" stroke-linejoin="round"/>
      <path d="M60 0 L90 55 L120 140" fill="none" stroke="#fcd34d" stroke-width="6" stroke-linejoin="round"/>
      <path d="M150 90 C140 72 134 68 134 58 C134 40 166 40 166 58 C166 68 160 72 150 90 Z" fill="#dc2626"/>
      <circle cx="150" cy="57" r="6" fill="#ffffff"/>
    </svg>
    </div>
"##)
    .scale(1.25),
    case("media-page", page, r#"
    <div style="margin: 14px; width: 200px; height: 200px; padding: 16px; background: white;
                box-shadow: 0 2px 10px rgba(0,0,0,.3)">
      <div style="font-size: 18px; font-weight: 700; line-height: 24px">Area of a disc</div>
      <div style="height: 1px; background: #94a3b8; margin: 6px 0 10px"></div>
      <div style="line-height: 18px; font-size: 12px; width: 168px">The area grows with the square of the radius.</div>
      <div style="position: relative; height: 70px">
        <div style="position: absolute; left: 20px; top: 24px; line-height: 20px; font-size: 16px; font-style: italic">A =</div>
        <div style="position: absolute; left: 62px; top: 12px; width: 60px; text-align: center; line-height: 20px; font-size: 16px">3.14 d²</div>
        <div style="position: absolute; left: 62px; top: 33px; width: 60px; height: 2px; background: black"></div>
        <div style="position: absolute; left: 62px; top: 37px; width: 60px; text-align: center; line-height: 20px; font-size: 16px">4</div>
      </div>
    </div>
"#)
    .size(228, 228)
    .text(),
];

/// A rounded video that has no picture yet.
fn placeholder_corners(_: Scope) -> Element {
    let placeholder = || {
        video(&VideoSource::new())
            .width(120.0)
            .height(72.0)
            .radius(24.0)
            .placeholder(column().grow(1.0).bg(Color::hex(0x334155)))
    };
    row()
        .padding(16.0)
        .gap(16.0)
        .child(placeholder())
        .child(placeholder().border(4.0, Color::hex(0xe11d48)))
}

fn settle(app: &mut TestApp) {
    app.advance(400);
}

const WIDTH: u32 = 128;
const HEIGHT: u32 = 72;

/// The pixels of `assets/media-frame.png`, as a decoder would deliver them.
fn pattern() -> Vec<u8> {
    let mut data = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let mut rgb = [(x * 2) as u8, (y * 3) as u8, 160];
            if (8..40).contains(&x) && (8..24).contains(&y) {
                rgb = [255; 3];
            }
            if y >= 60 && x >= 96 {
                rgb = [0; 3];
            }
            data.extend([rgb[2], rgb[1], rgb[0], 255]);
        }
    }
    data
}

fn source(rotation: VideoRotation) -> VideoSource {
    let source = VideoSource::new();
    let plane = VideoPlane::new(pattern(), WIDTH as usize * 4);
    if let Ok(frame) = VideoFrame::bgra(WIDTH, HEIGHT, plane) {
        source.push(frame.with_rotation(rotation));
    }
    source
}

fn video_frames(_: Scope) -> Element {
    let live = source(VideoRotation::None);
    let tile =
        |w: f32, h: f32, radius: f32| video(&live).width(w).height(h).shrink(0.0).radius(radius);
    row()
        .width(280.0)
        .height(180.0)
        .wrap(true)
        .gap(12.0)
        .padding(12.0)
        .align_content(Justify::Start)
        .bg(Color::hex(0x1e293b))
        .child(tile(128.0, 72.0, 16.0).fit(ImageFit::Fill))
        .child(tile(112.0, 72.0, 36.0).fit(ImageFit::Cover))
        .child(
            tile(80.0, 72.0, 6.0)
                .fit(ImageFit::Contain)
                .bg(Color::hex(0xf59e0b)),
        )
        .child(tile(72.0, 72.0, 36.0).fit(ImageFit::Cover))
}

fn gray() -> VideoSource {
    let source = VideoSource::new();
    let luma = VideoPlane::new(vec![126; 80 * 48], 80);
    let chroma = VideoPlane::new(vec![128; 80 * 24], 80);
    if let Ok(frame) = VideoFrame::nv12(80, 48, luma, chroma) {
        source.push(frame.with_color(VideoColor::default()));
    }
    source
}

fn camera(_: Scope) -> Element {
    let place = |video: Element, x: f32, y: f32, w: f32, h: f32| {
        video.absolute().left(x).top(y).width(w).height(h)
    };
    stack()
        .width(280.0)
        .height(160.0)
        .child(place(
            video(&source(VideoRotation::None)).mirror(true),
            12.0,
            12.0,
            128.0,
            72.0,
        ))
        // A phone camera held upright: the frame says it is turned.
        .child(place(
            video(&source(VideoRotation::Cw90)),
            182.0,
            12.0,
            72.0,
            128.0,
        ))
        .child(place(video(&gray()), 12.0, 96.0, 80.0, 48.0).radius(10.0))
}

fn playback(_: Scope) -> Element {
    let playing = source(VideoRotation::None);
    let waiting = VideoSource::new();
    let white = Color::WHITE;
    let controls = row()
        .absolute()
        .left(0.0)
        .right(0.0)
        .bottom(0.0)
        .height(32.0)
        .padding_x(10.0)
        .gap(8.0)
        .align(Align::Center)
        .color(white)
        .font_size(11.0)
        .bg(linear_gradient(
            180.0,
            [Color::rgba8(0, 0, 0, 0), Color::rgba8(0, 0, 0, 200)],
        ))
        .child(
            svg_path("M3 2 L14 8 L3 14 Z")
                .view_box(0.0, 0.0, 16.0, 16.0)
                .size(12.0),
        )
        .child(text("0:42"))
        .child(
            row()
                .grow(1.0)
                .height(4.0)
                .radius(2.0)
                .bg(Color::rgba8(255, 255, 255, 90))
                .child(row().width(pct(35.0)).radius(2.0).bg(Color::hex(0xef4444))),
        )
        .child(text("2:00"));
    let subtitle = row()
        .absolute()
        .left(0.0)
        .right(0.0)
        .bottom(34.0)
        .justify(Justify::Center)
        .child(
            text("We are live from the harbor.")
                .padding((2.0, 8.0))
                .radius(4.0)
                .color(white)
                .font_size(12.0)
                .bg(Color::rgba8(0, 0, 0, 170)),
        );
    column()
        .width(280.0)
        .height(180.0)
        .padding(10.0)
        .gap(8.0)
        .child(
            stack()
                .width(260.0)
                .height(110.0)
                .radius(12.0)
                .overflow(Overflow::Hidden)
                .child(
                    video(&playing)
                        .fit(ImageFit::Cover)
                        .width(260.0)
                        .height(110.0),
                )
                .child(subtitle)
                .child(controls),
        )
        .child(
            row()
                .gap(10.0)
                .align(Align::Center)
                .child(
                    video(&waiting)
                        .width(72.0)
                        .height(40.0)
                        .radius(6.0)
                        .placeholder(
                            column()
                                .grow(1.0)
                                .center()
                                .radius(6.0)
                                .bg(Color::hex(0x334155))
                                .color(white)
                                .font_size(11.0)
                                .child("cover"),
                        ),
                )
                .child(text("Next: the evening news")),
        )
}

fn code(_: Scope) -> Element {
    let plain = |s: &'static str| span(s);
    let colored = |s: &'static str, c: u32| span(s).color(Color::hex(c));
    let line = |runs: Vec<_>| {
        rich_text(runs)
            .height(20.0)
            .line_height(LineHeight::Px(20.0))
    };
    column().padding(10.0).child(
        column()
            .width(260.0)
            .padding((8.0, 12.0))
            .radius(10.0)
            .bg(Color::hex(0x0f172a))
            .color(Color::hex(0xe2e8f0))
            .font_family("JetBrains Mono")
            .font_size(13.0)
            .child(line(vec![colored("// count the words", 0x64748b)]))
            .child(line(vec![
                colored("fn", 0xc084fc),
                plain(" count(s: &str) -> usize {"),
            ]))
            .child(line(vec![
                plain("    "),
                colored("let", 0xc084fc),
                plain(" sep = "),
                colored("\" \"", 0x4ade80),
                plain(";"),
            ]))
            .child(line(vec![
                plain("    s.split(sep).count() + "),
                colored("0", 0xfbbf24),
            ]))
            .child(line(vec![plain("}")])),
    )
}

fn map(_: Scope) -> Element {
    let shape = |d: &'static str| {
        svg_path(d)
            .view_box(0.0, 0.0, 220.0, 140.0)
            .absolute()
            .left(0.0)
            .top(0.0)
            .width(220.0)
            .height(140.0)
    };
    let road = |d: &'static str, width: f32, color: u32| {
        shape(d)
            .fill(Color::TRANSPARENT)
            .stroke(width, Color::hex(color))
    };
    column().padding(10.0).align(Align::Start).child(
        stack()
            .width(220.0)
            .height(140.0)
            .radius(12.0)
            .overflow(Overflow::Hidden)
            .bg(Color::hex(0xe8f0d8))
            .child(
                shape("M0 100 C50 80 80 130 130 110 C170 95 190 120 220 105 L220 140 L0 140 Z")
                    .fill(Color::hex(0x93c5fd)),
            )
            .child(road("M0 40 L90 55 L140 20 L220 30", 10.0, 0xffffff))
            .child(road("M60 0 L90 55 L120 140", 6.0, 0xfcd34d))
            .child(
                shape(
                    "M150 90 C140 72 134 68 134 58 C134 40 166 40 166 58 C166 68 160 72 150 90 Z",
                )
                .fill(Color::hex(0xdc2626)),
            )
            .child(shape("M144 57 a6 6 0 1 0 12 0 a6 6 0 1 0 -12 0 Z").fill(Color::WHITE)),
    )
}

fn page(_: Scope) -> Element {
    let at = |e: Element, x: f32, y: f32| e.absolute().left(x).top(y);
    let math = |s: &'static str| {
        text(s)
            .width(60.0)
            .text_align(TextAlign::Center)
            .font_size(16.0)
            .line_height(LineHeight::Px(20.0))
    };
    column().padding(14.0).align(Align::Start).child(
        column()
            .width(200.0)
            .height(200.0)
            .padding(16.0)
            .bg(Color::WHITE)
            .shadow(Shadow::new(0.0, 2.0, 10.0, Color::rgba8(0, 0, 0, 77)))
            .child(
                text("Area of a disc")
                    .font_size(18.0)
                    .font_weight(700)
                    .line_height(LineHeight::Px(24.0)),
            )
            .child(
                row()
                    .height(1.0)
                    .shrink(0.0)
                    .margin((6.0, 0.0, 10.0, 0.0))
                    .bg(Color::hex(0x94a3b8)),
            )
            .child(
                text("The area grows with the square of the radius.")
                    .width(168.0)
                    .font_size(12.0)
                    .line_height(LineHeight::Px(18.0)),
            )
            .child(
                stack()
                    .height(70.0)
                    .shrink(0.0)
                    .child(at(
                        text("A =")
                            .font_size(16.0)
                            .italic(true)
                            .line_height(LineHeight::Px(20.0)),
                        20.0,
                        24.0,
                    ))
                    .child(at(math("3.14 d²"), 62.0, 12.0))
                    .child(at(
                        row().width(60.0).height(2.0).bg(Color::BLACK),
                        62.0,
                        33.0,
                    ))
                    .child(at(math("4"), 62.0, 37.0)),
            ),
    )
}
