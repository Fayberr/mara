use crate::{Case, Limits, case};
use mara_picture::prelude::*;
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use std::time::{Duration, Instant};

const PNG: &[u8] = include_bytes!("../../assets/images-tile.png");
const JPG: &[u8] = include_bytes!("../../assets/images-tile.jpg");
const WEBP: &[u8] = include_bytes!("../../assets/images-tile.webp");
const GIF: &[u8] = include_bytes!("../../assets/images-tile.gif");
const MOTION: &[u8] = include_bytes!("../../assets/images-motion.gif");
const EXIF: &[u8] = include_bytes!("../../assets/images-turned.jpg");
const SHRINK: &[u8] = include_bytes!("../../assets/images-downscale.png");
const LOW_DENSITY: &[u8] = include_bytes!("../../assets/images-density-1x.png");
const HIGH_DENSITY: &[u8] = include_bytes!("../../assets/images-density-2x.png");

const EXPORT: &str = r#"
<style>
  .tile { position:absolute; left:12px; top:12px; width:104px; height:72px; background:#24354a }
  .tile b { position:absolute; left:12px; top:12px; width:56px; height:40px;
            border-radius:8px; background:#69d2b380 }
  .tile i { position:absolute; left:52px; top:32px; width:36px; height:24px;
            border-radius:4px; background:#edb979 }
</style>
<div class="tile"><b></b><i></i></div>
"#;

const SYMBOLS: &str = r##"
<img style="display:block;width:220px;height:88px;margin:8px;background:#edf0e9" src="assets/images-symbols.svg" alt="">
"##;

const CURVE: (Limits, &str) = (
    Limits {
        off_pixels: 0.0019,
        mean: 0.36,
    },
    "only the edge of the curved line: against its area computed from the curve, Chromium is up to 54 levels off and Mara 7",
);

const TILES: (Limits, &str) = (
    Limits {
        off_pixels: 0.006,
        mean: 0.6,
    },
    "Chromium draws one tile as a picture and scales and turns that, which blurs its edges; Mara repeats the outlines. Nothing is displaced",
);

const PATTERNS: &str = r##"
<img style="display:block;width:220px;height:64px;margin:8px;background:#edf0e9" src="assets/images-patterns.svg" alt="">
"##;

pub const CASES: &[Case] = &[
    case("images-export", |_| exported(1.0), EXPORT).size(128, 96),
    case("images-export-125", |_| exported(1.25), EXPORT).size(128, 96).scale(1.25),
    case("images-four-formats", formats, r##"
<style>
  .formats { margin:12px; display:grid; grid-template-columns:repeat(2,80px); gap:8px }
  .formats img { width:80px; height:48px; background:#f4e3ba }
</style>
<div class="formats">
  <img src="assets/images-tile.png" alt="PNG"><img src="assets/images-tile.jpg" alt="JPEG">
  <img src="assets/images-tile.webp" alt="WebP"><img src="assets/images-tile.gif" alt="GIF">
</div>
"##).prepare(|app| wait_for(app, &[(16, 16), (104, 16), (16, 72), (104, 72)])),
    case("images-animated-gif", motion, "")
        .own("The reference shows the GIF's second frame paused after a deterministic 180 ms of playback.")
        .prepare(sample_gif),
    case("images-heavy-minification", minification, r##"
<div style="margin:12px;padding:8px;width:100px;height:64px;background:#f4e3ba">
  <img src="assets/images-downscale.png" style="width:52px;height:36px" alt="">
</div>
"##).prepare(|app| wait_for(app, &[(22, 23)])),
    case("images-rounded-crop", round_crop, r##"
<div style="margin:12px;padding:8px;width:108px;height:72px;background:#202632">
  <img src="assets/images-tile.png" style="display:block;width:80px;height:48px;border-radius:20px 4px 12px 0;background:#f4e3ba" alt="">
</div>
"##).prepare(|app| wait_for(app, &[(55, 22)])),
    case("images-exif-turn", exif, r##"
<div style="margin:12px;display:flex;gap:8px;align-items:start">
  <img src="assets/images-tile.jpg" style="width:80px;height:48px" alt="">
  <img src="assets/images-turned.jpg" style="width:48px;height:80px;image-orientation:from-image" alt="">
</div>
"##).prepare(|app| wait_for(app, &[(16, 16), (104, 16)])),
    case("images-placeholder-fade", fade, "")
        .own("The frame is taken during Mara's decode-driven fade from its loading placeholder.")
        .animation().prepare(sample_fade),
    case("images-live-pixels", live_pixels, r##"
<div style="margin:12px;width:104px;height:72px;padding:8px;background:#f4e3ba">
  <svg width="80" height="48" viewBox="0 0 80 48">
    <path d="M0 0h80v48H0Z" fill="#2f6091"/>
    <path d="M8 24h24v16H8Zm44-16h20v12H52Z" fill="#e7b44b"/>
  </svg>
</div>
"##).prepare(|app| app.click(test_id("update-colors"))),
    case("images-standard-density", |_| density(1.0), DENSITY_HTML)
        .prepare(|app| wait_for(app, &[(24, 24)])),
    case("images-higher-density", |_| density(HIGH_SCALE), DENSITY_HTML)
        .scale(HIGH_SCALE)
        .loosen(Limits { off_pixels: 0.0045, mean: 0.36 },
            "The 2x file is resampled to 1.25x. The area filter and Chromium weight the one-texel vertical stripes differently, with matching stripe positions and flat regions.")
        .prepare(|app| wait_for(app, &[(30, 30)])),
    case("images-native-size", native_size, r#"
<img src="assets/images-tile.png" alt="" style="display:block;margin:12px;width:96px;height:64px;
      object-fit:none;object-position:100% 100%;background:#f4e3ba">
"#).size(128, 96).prepare(|app| wait_for(app, &[(32, 32)])),
    case("images-svg-icon", icon_file, r##"
<div style="display:flex;gap:8px;margin:12px">
  <img style="width:96px;height:64px;background:#f4e3ba" src="assets/images-icon.svg" alt="">
  <img style="width:96px;height:64px;background:#f4e3ba" src="assets/images-opacity.svg" alt="">
</div>
"##),
    case("images-svg-symbols", symbol_file, SYMBOLS).loosen(CURVE.0, CURVE.1),
    case("images-svg-symbols-125", symbol_file, SYMBOLS).scale(1.25).loosen(CURVE.0, CURVE.1),
    case("images-svg-patterns", pattern_file, PATTERNS).loosen(TILES.0, TILES.1),
    case("images-svg-patterns-125", pattern_file, PATTERNS).scale(1.25).loosen(TILES.0, TILES.1),
    case("images-fit-position", fits, r##"
<style>
  .fits { margin:12px; display:grid; grid-template-columns:repeat(2,96px); gap:8px }
  .fits img { width:96px; height:48px; background:#f4e3ba }
</style>
<div class="fits">
  <img src="assets/images-tile.png" style="width:60px;object-fit:cover;object-position:100% 50%" alt="">
  <img src="assets/images-tile.png" style="height:60px;object-fit:contain;object-position:50% 100%" alt="">
  <img src="assets/images-tile.png" style="object-fit:fill" alt="">
  <img src="assets/images-tile.png" style="height:56px;object-fit:none;object-position:100% 0" alt="">
</div>
"##).prepare(|app| wait_for(app, &[(15, 15), (124, 20), (16, 88), (136, 88)])),
    case("images-part-and-sharp", part_and_sharp, r##"
<style>.part { position:absolute; overflow:hidden } .part img { position:absolute; display:block }</style>
<img src="assets/vector-tile.png" style="position:absolute;left:12px;top:12px;width:64px;height:64px;image-rendering:pixelated" alt="">
<img src="assets/vector-tile.png" style="position:absolute;left:88px;top:12px;width:64px;height:64px" alt="">
<div class="part" style="left:164px;top:12px;width:64px;height:64px">
  <img src="assets/vector-tile.png" style="left:-32px;top:-32px;width:128px;height:128px;image-rendering:pixelated" alt=""></div>
<div class="part" style="left:12px;top:88px;width:96px;height:64px;border-radius:20px;opacity:.6">
  <img src="assets/vector-tile.png" style="left:-32px;top:0;width:128px;height:128px;image-rendering:pixelated" alt=""></div>
<div class="part" style="left:120px;top:88px;width:64px;height:64px">
  <img src="assets/vector-tile.png" style="left:-32px;top:-32px;width:128px;height:128px" alt=""></div>
"##).scale(1.25),
];

// Used by the flaw-sheet registry when the case groups are combined.
#[allow(dead_code)]
pub const FLAWS: &[Case] = &[];

fn raster(source: &'static [u8], w: f32, h: f32) -> Element {
    picture(source)
        .fade_in(Duration::ZERO)
        .width(w)
        .height(h)
        .bg(Color::hex(0xf4e3ba))
        .into_element()
}

fn formats(_: Scope) -> Element {
    column()
        .padding(12.0)
        .gap(8.0)
        .align(Align::Start)
        .child(
            row()
                .gap(8.0)
                .children([PNG, JPG].map(|s| raster(s, 80.0, 48.0))),
        )
        .child(
            row()
                .gap(8.0)
                .children([WEBP, GIF].map(|s| raster(s, 80.0, 48.0))),
        )
}

fn wait_for(app: &mut TestApp, points: &[(u32, u32)]) {
    wait_until(app, |app| {
        points
            .iter()
            .all(|&(x, y)| !matches!(app.pixels().rgb_at(x, y), [244, 227, 186] | [255, 255, 255]))
    });
}

fn wait_until(app: &mut TestApp, ready: impl Fn(&TestApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready(app) {
        assert!(
            Instant::now() < deadline,
            "picture load timed out\n{}",
            app.tree()
        );
        std::thread::sleep(Duration::from_millis(2));
        app.advance(1);
    }
}

fn icon_file(_: Scope) -> Element {
    let icon = |source| {
        svg_icon(source)
            .width(96.0)
            .height(64.0)
            .bg(Color::hex(0xf4e3ba))
    };
    row()
        .padding(12.0)
        .gap(8.0)
        .align(Align::Start)
        .child(icon(include_str!("../../assets/images-icon.svg")))
        .child(icon(include_str!("../../assets/images-opacity.svg")))
}

fn symbol_file(_: Scope) -> Element {
    drawing_file(include_str!("../../assets/images-symbols.svg"), 88.0)
}

fn pattern_file(_: Scope) -> Element {
    drawing_file(include_str!("../../assets/images-patterns.svg"), 64.0)
}

fn drawing_file(source: &str, height: f32) -> Element {
    let icon = svg_icon(source).width(220.0).height(height);
    column()
        .padding(8.0)
        .align(Align::Start)
        .child(icon.bg(Color::hex(0xedf0e9)))
}

fn motion(cx: Scope) -> Element {
    let playing = cx.signal(true);
    column()
        .padding(12.0)
        .gap(8.0)
        .child(
            animated_picture(MOTION)
                .playing(playing)
                .width(80.0)
                .height(48.0)
                .placeholder_color(Color::hex(0xf4e3ba)),
        )
        .child(
            row()
                .size(16.0)
                .test_id("pause")
                .on_click(move || playing.set(false)),
        )
}

fn sample_gif(app: &mut TestApp) {
    wait_until(app, |app| app.pixels().rgb_at(18, 19) == [183, 69, 70]);
    app.advance(180);
    app.click(test_id("pause"));
}

fn fits(_: Scope) -> Element {
    let tile = |w, h, fit, pos| {
        picture(PNG)
            .fade_in(Duration::ZERO)
            .fit(fit)
            .position(pos)
            .width(w)
            .height(h)
            .bg(Color::hex(0xf4e3ba))
    };
    column()
        .padding(12.0)
        .gap(8.0)
        .align(Align::Start)
        .child(
            row()
                .align(Align::Start)
                .gap(8.0)
                .child(row().width(96.0).child(tile(
                    60.0,
                    48.0,
                    ObjectFit::Cover,
                    ObjectPosition::RIGHT,
                )))
                .child(tile(96.0, 60.0, ObjectFit::Contain, ObjectPosition::BOTTOM)),
        )
        .child(
            row()
                .align(Align::Start)
                .gap(8.0)
                .child(tile(96.0, 48.0, ObjectFit::Fill, ObjectPosition::CENTER))
                .child(tile(96.0, 56.0, ObjectFit::None, ObjectPosition::TOP_RIGHT)),
        )
}

fn native_size(_: Scope) -> Element {
    column().padding(12.0).child(
        picture(PNG)
            .width(96.0)
            .height(64.0)
            .fit(ObjectFit::None)
            .position(ObjectPosition::BOTTOM_RIGHT)
            .fade_in(Duration::ZERO)
            .bg(Color::hex(0xf4e3ba)),
    )
}

fn minification(_: Scope) -> Element {
    column().padding(12.0).child(
        column()
            .width(100.0)
            .height(64.0)
            .padding(8.0)
            .bg(Color::hex(0xf4e3ba))
            .child(raster(SHRINK, 52.0, 36.0)),
    )
}

fn round_crop(_: Scope) -> Element {
    column().padding(12.0).child(
        column()
            .width(108.0)
            .height(72.0)
            .padding(8.0)
            .bg(Color::hex(0x202632))
            .child(
                raster(PNG, 80.0, 48.0)
                    .radius(Corners::new(20.0, 4.0, 12.0, 0.0))
                    .overflow(Overflow::Hidden),
            ),
    )
}

fn exif(_: Scope) -> Element {
    row()
        .padding(12.0)
        .gap(8.0)
        .align(Align::Start)
        .child(raster(JPG, 80.0, 48.0))
        .child(raster(EXIF, 48.0, 80.0))
}

fn fade(_: Scope) -> Element {
    column().padding(12.0).child(
        picture(WEBP)
            .context(MediaContext::new())
            .width(80.0)
            .height(48.0)
            .fade_in(ms(400))
            .placeholder_color(Color::hex(0xf4e3ba)),
    )
}

fn sample_fade(app: &mut TestApp) {
    wait_until(app, |app| {
        (48..244).contains(&app.pixels().rgb_at(16, 16)[0])
    });
    app.advance(64);
}

fn live_pixels(cx: Scope) -> Element {
    let updated = cx.signal(false);
    let source = cx.memo(move || {
        let revised = updated.get();
        let pixels = (0..48)
            .flat_map(|y| {
                (0..80).map(move |x| {
                    let yellow = ((8..32).contains(&x) && (24..40).contains(&y))
                        || ((52..72).contains(&x) && (8..20).contains(&y));
                    if yellow {
                        0xffe7_b44b
                    } else if revised {
                        0xff2f_6091
                    } else {
                        0xff55_834d
                    }
                })
            })
            .collect::<Vec<_>>();
        Image::new(ImageId(17), (80, 48), if revised { 2 } else { 1 }, pixels).with_opaque(true)
    });
    column().padding(12.0).child(
        column()
            .width(104.0)
            .height(72.0)
            .padding(8.0)
            .bg(Color::hex(0xf4e3ba))
            .test_id("update-colors")
            .on_click(move || updated.set(true))
            .child(picture(source).width(80.0).height(48.0)),
    )
}

const HIGH_SCALE: f32 = 1.25;

const DENSITY_HTML: &str = r##"
<div style="margin:12px;padding:8px;width:100px;height:64px;background:#f4e3ba">
  <img width="60" height="40" src="assets/images-density-1x.png"
       srcset="assets/images-density-1x.png 1x, assets/images-density-2x.png 2x" alt="">
</div>
"##;

fn density(scale: f32) -> Element {
    // The host normally supplies this scale to the app's source-selection policy.
    let selected = if scale > 1.0 {
        HIGH_DENSITY
    } else {
        LOW_DENSITY
    };
    column().padding(12.0).child(
        column()
            .width(100.0)
            .height(64.0)
            .padding(8.0)
            .bg(Color::hex(0xf4e3ba))
            .child(raster(selected, 60.0, 40.0)),
    )
}

fn part_and_sharp(_: Scope) -> Element {
    canvas(|p, _| {
        let tile = super::vector::tile();
        let mut show = |x, y, w, look| {
            p.image_with(tile.clone(), Rect::new(x, y, w, 64.0), look);
        };
        let middle = Rect::new(4.0, 4.0, 8.0, 8.0);
        show(12.0, 12.0, 64.0, DrawImage::new().sharp());
        show(88.0, 12.0, 64.0, DrawImage::new());
        show(164.0, 12.0, 64.0, DrawImage::new().part(middle).sharp());
        let wide = DrawImage::new().part(Rect::new(4.0, 0.0, 12.0, 8.0));
        show(12.0, 88.0, 96.0, wide.sharp().radius(20.0).opacity(0.6));
        show(120.0, 88.0, 64.0, DrawImage::new().part(middle));
    })
    .width(240.0)
    .height(160.0)
}

fn exported(scale: f32) -> Element {
    let exported = mara_ui::export::element(
        |_| {
            stack()
                .child(
                    row()
                        .absolute()
                        .left(12.0)
                        .top(12.0)
                        .width(56.0)
                        .height(40.0)
                        .radius(8.0)
                        .bg(Color::rgba8(105, 210, 179, 128)),
                )
                .child(
                    row()
                        .absolute()
                        .left(52.0)
                        .top(32.0)
                        .width(36.0)
                        .height(24.0)
                        .radius(4.0)
                        .bg(Color::hex(0xedb979)),
                )
        },
        mara_ui::UiConfig {
            size: Size::new(104.0, 72.0),
            clear: Color::TRANSPARENT,
            system_fonts: false,
            scale,
            ..Default::default()
        },
    )
    .expect("view exports");
    column().padding(12.0).child(
        image(exported)
            .width(104.0)
            .height(72.0)
            .bg(Color::hex(0x24354a)),
    )
}
