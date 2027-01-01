use mara_cpu::{CpuRenderer, Damage, Target};
use mara_lottie::Lottie;
use mara_scene::{GlyphBitmap, GlyphKey, GlyphSource, Scene};
use mara_types::{Color, Rect};
use std::time::Duration;

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _key: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

fn render_to_rgba(lottie: &Lottie, frame: f32, w: u32, h: u32) -> Vec<u8> {
    let mut scene = Scene::new((w, h), Color::rgb8(10, 10, 20));
    lottie.render_frame(frame, Rect::new(0.0, 0.0, w as f32, h as f32), &mut scene);
    rasterize(&scene, w, h)
}

fn rasterize(scene: &Scene, w: u32, h: u32) -> Vec<u8> {
    let mut pixels = vec![0u32; (w * h) as usize];
    let mut renderer = CpuRenderer::new();
    let mut target = Target::new(&mut pixels, w, h);
    renderer.render(scene, &Damage::Full, &mut NoGlyphs, &mut target);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in pixels {
        let a = ((px >> 24) & 0xFF) as u8;
        let r = ((px >> 16) & 0xFF) as u8;
        let g = ((px >> 8) & 0xFF) as u8;
        let b = (px & 0xFF) as u8;
        rgba.extend_from_slice(&[r, g, b, a]);
    }
    rgba
}

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[test]
fn eased_moving_circle_matches_reference_positions() {
    let json = r##"{
        "w": 100, "h": 100, "fr": 60, "ip": 0, "op": 60,
        "layers": [{
            "ty": 4, "ind": 1, "ip": 0, "op": 60,
            "ks": {
                "a": {"a": 0, "k": [0, 0]},
                "p": {
                    "a": 1,
                    "k": [
                        {"t": 0, "s": [20, 50], "e": [80, 50], "o": {"x": 0.42, "y": 0.0}, "i": {"x": 0.58, "y": 1.0}},
                        {"t": 60, "s": [80, 50]}
                    ]
                },
                "s": {"a": 0, "k": [100, 100]},
                "r": {"a": 0, "k": 0},
                "o": {"a": 0, "k": 100}
            },
            "shapes": [{
                "ty": "gr",
                "it": [
                    {"ty": "el", "p": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [24, 24]}},
                    {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}, "o": {"a": 0, "k": 100}},
                    {"ty": "tr", "a": {"a": 0, "k": [0, 0]}, "p": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
                ]
            }]
        }]
    }"##;
    let lottie = Lottie::parse(json).unwrap();
    let f0 = render_to_rgba(&lottie, 0.0, 100, 100);
    let f15 = render_to_rgba(&lottie, 15.0, 100, 100);
    let f30 = render_to_rgba(&lottie, 30.0, 100, 100);
    let f59 = render_to_rgba(&lottie, 59.99, 100, 100);
    let f60 = render_to_rgba(&lottie, 60.0, 100, 100);

    // At frame 0 circle is centered at (20, 50).
    assert_eq!(px(&f0, 100, 20, 50), [255, 0, 0, 255]);
    assert_eq!(px(&f0, 100, 80, 50), [10, 10, 20, 255]);

    // At a quarter of the duration the eased center is near x=28; linear would be x=35.
    assert_eq!(px(&f15, 100, 18, 50), [255, 0, 0, 255]);
    assert_eq!(px(&f15, 100, 44, 50), [10, 10, 20, 255]);

    // Symmetric ease-in-out at t=0.5 puts circle exactly at (50, 50).
    assert_eq!(px(&f30, 100, 50, 50), [255, 0, 0, 255]);
    assert_eq!(px(&f30, 100, 20, 50), [10, 10, 20, 255]);

    // Just before exclusive out-point 60, circle is centered at (80, 50).
    assert_eq!(px(&f59, 100, 80, 50), [255, 0, 0, 255]);
    assert_eq!(px(&f59, 100, 20, 50), [10, 10, 20, 255]);

    // At exclusive out-point 60, layer is hidden.
    assert_eq!(px(&f60, 100, 80, 50), [10, 10, 20, 255]);
}

#[test]
fn trim_path_gradient_and_mask_render_expected_pixels() {
    let json = r##"{
        "w": 100, "h": 100, "fr": 60, "ip": 0, "op": 60,
        "layers": [
            {
                "ty": 4, "ind": 1, "ip": 0, "op": 60,
                "ks": {"p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}},
                "shapes": [{
                    "ty": "gr",
                    "it": [
                        {"ty": "sh", "ks": {"a": 0, "k": {"c": false, "v": [[10, 85], [90, 85]], "i": [[0,0],[0,0]], "o": [[0,0],[0,0]]}}},
                        {"ty": "tm", "s": {"a": 0, "k": 0}, "e": {"a": 0, "k": 50}, "o": {"a": 0, "k": 0}},
                        {"ty": "st", "c": {"a": 0, "k": [0, 1, 0, 1]}, "o": {"a": 0, "k": 100}, "w": {"a": 0, "k": 6}},
                        {"ty": "tr", "p": {"a": 0, "k": [0, 0]}}
                    ]
                }]
            },
            {
                "ty": 4, "ind": 2, "ip": 0, "op": 60,
                "masksProperties": [{
                    "mode": "a",
                    "pt": {"a": 0, "k": {"c": true, "v": [[0, 0], [50, 0], [50, 60], [0, 60]], "i": [[0,0],[0,0],[0,0],[0,0]], "o": [[0,0],[0,0],[0,0],[0,0]]}},
                    "o": {"a": 0, "k": 100}
                }],
                "ks": {"p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}},
                "shapes": [{
                    "ty": "gr",
                    "it": [
                        {"ty": "rc", "p": {"a": 0, "k": [50, 30]}, "s": {"a": 0, "k": [80, 40]}, "r": {"a": 0, "k": 0}},
                        {"ty": "gf", "t": 1, "s": {"a": 0, "k": [10, 30]}, "e": {"a": 0, "k": [90, 30]}, "g": {"p": 2, "k": {"a": 0, "k": [0, 1, 0, 0, 1, 0, 0, 1]}}, "o": {"a": 0, "k": 100}},
                        {"ty": "tr", "p": {"a": 0, "k": [0, 0]}}
                    ]
                }]
            }
        ]
    }"##;
    let lottie = Lottie::parse(json).unwrap();
    let img = render_to_rgba(&lottie, 0.0, 100, 100);

    // Trim 0..50% draws left half of line (x=30) and leaves right half (x=70) empty.
    assert_eq!(px(&img, 100, 30, 85), [0, 255, 0, 255]);
    assert_eq!(px(&img, 100, 70, 85), [10, 10, 20, 255]);

    // Masked linear gradient: inside mask (x=15, y=30) is mostly red; outside mask (x=80, y=30) is background.
    let left_grad = px(&img, 100, 15, 30);
    assert!(left_grad[0] > 200 && left_grad[2] < 60, "got {left_grad:?}");
    assert_eq!(px(&img, 100, 80, 30), [10, 10, 20, 255]);
}

#[test]
fn precomp_and_malformed_json_behave_safely() {
    let json = r##"{
        "w": 64, "h": 64, "fr": 30, "ip": 0, "op": 30,
        "assets": [{
            "id": "comp_0",
            "layers": [{
                "ty": 1, "sc": "#0000ff", "sw": 20, "sh": 20, "ip": 0, "op": 30,
                "ks": {"p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
            }]
        }],
        "layers": [{
            "ty": 0, "refId": "comp_0", "ip": 0, "op": 30,
            "ks": {"p": {"a": 0, "k": [20, 20]}, "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
        }]
    }"##;
    let lottie = Lottie::parse(json).unwrap();
    let img = render_to_rgba(&lottie, 0.0, 64, 64);
    assert_eq!(px(&img, 64, 30, 30), [0, 0, 255, 255]);
    assert_eq!(px(&img, 64, 5, 5), [10, 10, 20, 255]);

    assert!(Lottie::parse("").is_err());
    assert!(Lottie::parse("{bad").is_err());
    assert!(Lottie::parse(&"[".repeat(120)).is_err());
}

#[test]
fn parented_radial_gradient_stroke_moves_and_loops() {
    let json = r#"{
        "w": 100, "h": 100, "fr": 20, "ip": 10, "op": 30,
        "layers": [
            {
                "ty": 4, "ind": 2, "parent": 1, "ip": 10, "op": 30,
                "shapes": [{"ty": "gr", "it": [
                    {"ty": "rc", "s": {"k": [32, 16]}, "r": {"k": 3}},
                    {"ty": "gs", "t": 2, "s": {"k": [0, 8]}, "e": {"k": [15, 8]},
                     "w": {"k": 6}, "g": {"p": 2, "k": {"k": [0, 1, 0, 0, 1, 0, 0, 1]}}}
                ]}]
            },
            {
                "ty": 3, "ind": 1, "ip": 10, "op": 30,
                "ks": {"p": {"a": 1, "k": [
                    {"t": 10, "s": [22, 50], "e": [78, 50]},
                    {"t": 30, "s": [78, 50]}
                ]}}
            }
        ]
    }"#;
    let lottie = Lottie::parse(json).unwrap();
    let at = |millis| {
        let mut scene = Scene::new((100, 100), Color::rgb8(10, 10, 20));
        lottie.render_at(
            Duration::from_millis(millis),
            Rect::new(0.0, 0.0, 100.0, 100.0),
            &mut scene,
        );
        rasterize(&scene, 100, 100)
    };
    let start = at(0);
    let half = at(500);
    let background = [10, 10, 20, 255];
    assert_eq!(lottie.duration(), Duration::from_secs(1));
    assert_eq!(at(1000), start);
    assert_eq!(
        px(&start, 100, 22, 50),
        background,
        "stroke leaves the center clear"
    );
    assert_eq!(px(&start, 100, 50, 58), background);
    assert_eq!(px(&half, 100, 22, 58), background);
    for (image, center) in [(&start, 22), (&half, 50)] {
        let red = px(image, 100, center, 58);
        let blue = px(image, 100, center + 13, 58);
        assert!(red[0] > 220 && red[2] < 60, "{red:?}");
        assert!(blue[2] > 180 && blue[0] < 100, "{blue:?}");
    }
}

/// Compares an opaque Chromium screenshot with the CPU render. Rasterizers
/// differ at contour pixels, so measure both the number and size of deviations.
fn compare_vector_frame(lottie: &Lottie, frame: f32, width: u32, png: &[u8]) {
    let height = width * 2 / 3;
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut reference = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut reference).unwrap();
    assert_eq!((info.width, info.height), (width, height));
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);

    let actual = render_to_rgba(lottie, frame, width, height);
    let mut differing = 0;
    let mut error = 0;
    for (got, want) in actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.as_chunks::<3>().0)
    {
        let delta = got
            .iter()
            .zip(want)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or_default();
        differing += usize::from(delta > 12);
        error += usize::from(delta);
    }
    let pixels = (width * height) as usize;
    assert!(
        differing * 100 <= pixels && error <= pixels,
        "frame {frame} at width {width}: {differing} of {pixels} pixels differ by more than 12, total channel error {error}",
    );
}

macro_rules! vector_case {
    ($name:literal; $($frame:literal),+ $(,)?) => {{
        let lottie = Lottie::parse(include_str!(concat!("vector/", $name, ".json"))).unwrap();
        $(
            compare_vector_frame(&lottie, $frame as f32, 96,
                include_bytes!(concat!("vector/", $name, "-", stringify!($frame), "-96.png")));
            compare_vector_frame(&lottie, $frame as f32, 120,
                include_bytes!(concat!("vector/", $name, "-", stringify!($frame), "-120.png")));
        )+
    }};
}

#[test]
fn nested_transform_and_compatible_path_keyframes_match_chromium() {
    vector_case!("transform-morph"; 0, 8, 16);
}

#[test]
fn linear_stroke_and_centered_radial_fill_match_chromium() {
    vector_case!("gradients"; 0);
}

#[test]
fn precomposition_start_stretch_and_visibility_match_chromium() {
    vector_case!("precomp-timing"; 6, 8, 16, 24, 30);
}
