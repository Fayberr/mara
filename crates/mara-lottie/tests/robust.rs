//! Stickers come from other people: no document may crash, hang or exhaust
//! memory.

use mara_cpu::{CpuRenderer, Damage, Target};
use mara_lottie::Lottie;
use mara_scene::{GlyphBitmap, GlyphKey, GlyphSource, Op, Scene};
use mara_types::{Color, Rect};
use std::time::{Duration, Instant};

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _key: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

const SIZE: u32 = 64;

fn draw(lottie: &Lottie, frame: f32) -> Scene {
    let mut scene = Scene::new((SIZE, SIZE), Color::WHITE);
    let area = Rect::new(0.0, 0.0, SIZE as f32, SIZE as f32);
    lottie.render_frame(frame, area, &mut scene);
    scene
}

fn rasterize(scene: &Scene) {
    let mut pixels = vec![0_u32; (SIZE * SIZE) as usize];
    let mut renderer = CpuRenderer::new();
    let mut target = Target::new(&mut pixels, SIZE, SIZE);
    renderer.render(scene, &Damage::Full, &mut NoGlyphs, &mut target);
}

fn layer(body: &str) -> String {
    format!(r#"{{"w":64,"h":64,"fr":30,"ip":0,"op":30,"layers":[{body}]}}"#)
}

fn shapes(items: &str) -> String {
    layer(&format!(r#"{{"ty":4,"ip":0,"op":30,"shapes":[{items}]}}"#))
}

const RECT: &str = r#"{"ty":"rc","p":{"k":[32,32]},"s":{"k":[40,40]},"r":{"k":6}}"#;
const FILL: &str = r#"{"ty":"fl","c":{"k":[1,0,0]},"o":{"k":100}}"#;

#[test]
fn a_negative_size_draws_without_a_crash() {
    let rect = r#"{"ty":"rc","p":{"k":[32,32]},"s":{"k":[-40,10]},"r":{"k":6}}"#;
    let doc = shapes(&format!("{rect},{FILL}"));
    rasterize(&draw(&Lottie::parse(&doc).expect("parse"), 0.0));
}

#[test]
fn absurd_gradient_stop_counts_draw_without_a_crash() {
    for count in ["4611686018427387904", "1e30", "-1", "3"] {
        let gradient =
            format!(r#"{{"ty":"gf","o":{{"k":100}},"g":{{"p":{count},"k":{{"k":[0,1,0,0]}}}}}}"#);
        let doc = shapes(&format!("{RECT},{gradient}"));
        rasterize(&draw(&Lottie::parse(&doc).expect("parse"), 0.0));
    }
}

#[test]
fn absurd_timing_and_sizes_stay_finite() {
    for value in ["1e39", "1e30", "-1e30", "0", "-5"] {
        let doc = format!(
            r##"{{"w":{value},"h":{value},"fr":{value},"ip":-1e30,"op":{value},"layers":[
                {{"ty":1,"sc":"#ff0000","sw":{value},"sh":{value},"st":{value},"sr":{value}}}]}}"##
        );
        let lottie = Lottie::parse(&doc).expect("parse");
        assert!(lottie.duration() <= Duration::from_secs(60 * 60 * 24 * 365));
        assert!(lottie.size().width.is_finite() && lottie.size().height.is_finite());
        let mut scene = Scene::new((SIZE, SIZE), Color::WHITE);
        lottie.render_at(
            Duration::from_secs(7),
            Rect::new(0.0, 0.0, 64.0, 64.0),
            &mut scene,
        );
        rasterize(&scene);
    }
}

#[test]
fn compositions_that_contain_themselves_end() {
    let into = r#"{"ty":0,"refId":"a","ip":0,"op":30}"#;
    let many = vec![into; 40].join(",");
    let doc = format!(
        r#"{{"w":64,"h":64,"fr":30,"ip":0,"op":30,"layers":[{into}],
            "assets":[{{"id":"a","layers":[{many}]}}]}}"#
    );
    let lottie = Lottie::parse(&doc).expect("parse");
    let start = Instant::now();
    let scene = draw(&lottie, 1.0);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
    assert!(scene.ops().len() < 100_000);
}

#[test]
fn every_path_filled_by_every_fill_is_bounded() {
    let items = [vec![RECT; 3000], vec![FILL; 3000]].concat().join(",");
    let lottie = Lottie::parse(&shapes(&items)).expect("parse");
    let scene = draw(&lottie, 1.0);
    assert!(scene.ops().len() < 100_000, "{} ops", scene.ops().len());
}

#[test]
fn masks_do_not_stack_without_end() {
    let mask = r#"{"mode":"a","pt":{"k":{"c":true,"v":[[0,0],[64,0],[64,64]]}}}"#;
    let masks = vec![mask; 20_000].join(",");
    let doc = layer(&format!(
        r##"{{"ty":1,"sc":"#ff0000","sw":64,"sh":64,"masksProperties":[{masks}]}}"##
    ));
    let scene = draw(&Lottie::parse(&doc).expect("parse"), 1.0);
    let pushes = scene
        .ops()
        .iter()
        .filter(|op| matches!(op, Op::PushLayer(_)))
        .count();
    assert!(pushes <= 100, "{pushes} layers");
    rasterize(&scene);
}

#[test]
fn a_huge_gradient_is_quick() {
    // Thirty thousand color stops with as many alpha stops take a billion
    // comparisons to match up.
    let numbers = vec!["0.5"; 200_000].join(",");
    let gradient =
        format!(r#"{{"ty":"gf","o":{{"k":100}},"g":{{"p":30000,"k":{{"k":[{numbers}]}}}}}}"#);
    let lottie = Lottie::parse(&shapes(&format!("{RECT},{gradient}"))).expect("parse");
    let start = Instant::now();
    rasterize(&draw(&lottie, 1.0));
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_document_past_the_size_limit_is_refused() {
    let doc = format!(r#"{{"layers":[],"x":"{}"}}"#, "a".repeat(9 << 20));
    assert!(Lottie::parse(&doc).is_err());
    let zeros = vec!["0"; 2 << 20].join(",");
    let doc = format!(r#"{{"layers":[],"x":[{zeros}]}}"#);
    assert!(Lottie::parse(&doc).is_err());
}

/// Every number of a sticker that uses most features, replaced in turn by
/// values far out of range.
#[test]
fn damaged_numbers_never_crash() {
    let doc = r##"{"w":64,"h":64,"fr":30,"ip":0,"op":30,"assets":[{"id":"a","layers":[
      {"ty":4,"ind":1,"ip":0,"op":30,"shapes":[
        {"ty":"gr","it":[
          {"ty":"el","p":{"k":[20,20]},"s":{"k":[30,30]}},
          {"ty":"sh","ks":{"k":{"c":true,"v":[[4,4],[60,8],[30,60]],"i":[[0,0],[5,5],[0,0]],"o":[[9,0],[0,0],[0,0]]}}},
          {"ty":"tm","s":{"k":10},"e":{"k":70},"o":{"k":45}},
          {"ty":"st","c":{"k":[0,1,0]},"o":{"k":90},"w":{"k":3},"lc":2,"lj":2,"ml":4},
          {"ty":"gs","t":2,"o":{"k":80},"w":{"k":2},"s":{"k":[0,0]},"e":{"k":[40,40]},"g":{"p":2,"k":{"k":[0,1,0,0,1,0,0,1,0,1,1,0]}}},
          {"ty":"tr","p":{"k":[1,2]},"a":{"k":[3,4]},"s":{"k":[110,90]},"r":{"k":15},"o":{"k":100}}]},
        {"ty":"rc","p":{"k":[32,32]},"s":{"a":1,"k":[{"t":0,"s":[10,10],"e":[40,40],"o":{"x":0.3,"y":0},"i":{"x":0.7,"y":1}},{"t":30,"s":[40,40]}]},"r":{"k":5}},
        {"ty":"gf","o":{"k":100},"r":2,"s":{"k":[0,0]},"e":{"k":[64,0]},"g":{"p":2,"k":{"k":[0,0,0,1,1,1,1,0]}}}]}]}],
      "layers":[{"ty":0,"refId":"a","ind":2,"parent":3,"ip":0,"op":30,"st":0,"sr":1,
        "ks":{"p":{"k":[0,0]},"s":{"k":[100,100]},"r":{"k":0}},
        "masksProperties":[{"mode":"a","o":{"k":90},"pt":{"k":{"c":true,"v":[[0,0],[64,0],[64,64]]}}}]},
        {"ty":3,"ind":3,"parent":2,"ks":{"p":{"k":[1,1]}}}]}"##;
    Lottie::parse(doc).expect("the sample itself parses");
    // Where each number starts and ends.
    let bytes = doc.as_bytes();
    let mut numbers = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if matches!(bytes[at], b':' | b',' | b'[')
            && bytes
                .get(at + 1)
                .is_some_and(|b| b.is_ascii_digit() || *b == b'-')
        {
            let start = at + 1;
            let mut end = start + 1;
            while bytes
                .get(end)
                .is_some_and(|b| b.is_ascii_digit() || *b == b'.')
            {
                end += 1;
            }
            numbers.push((start, end));
            at = end;
        } else {
            at += 1;
        }
    }
    let started = Instant::now();
    for (start, end) in numbers {
        for value in ["-7", "0", "1e9", "-1e38", "1e39", "4611686018427387904"] {
            let bad = format!("{}{value}{}", &doc[..start], &doc[end..]);
            if let Ok(lottie) = Lottie::parse(&bad) {
                let _ = lottie.duration();
                for frame in [0.0, 12.5] {
                    rasterize(&draw(&lottie, frame));
                }
            }
        }
    }
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn scales_that_multiply_past_every_number_draw_nothing_unbounded() {
    let grow = r#"{"ty":"tr","s":{"k":[1e9,1e9]}}"#;
    let mut items = format!("{RECT},{FILL}");
    for _ in 0..8 {
        items = format!(r#"{{"ty":"gr","it":[{items},{grow}]}}"#);
        items = format!("{items},{RECT},{FILL}");
    }
    let lottie = Lottie::parse(&shapes(&items)).expect("parse");
    let scene = draw(&lottie, 1.0);
    for op in scene.ops() {
        if let Op::Path(op) = op {
            assert!(op.transform.0.iter().all(|v| v.abs() <= 1.0e7), "{op:?}");
        }
    }
    rasterize(&scene);
}

#[test]
fn many_layers_reading_many_keyframes_stay_quick() {
    let keys = (0..50_000)
        .map(|t| format!(r#"{{"t":{t},"s":[1]}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let inner = format!(r#"{{"ty":3,"op":60000,"ks":{{"r":{{"a":1,"k":[{keys}]}}}}}}"#);
    let into = r#"{"ty":0,"refId":"a","ip":0,"op":60000}"#;
    let many = vec![into; 4000].join(",");
    let doc = format!(
        r#"{{"w":64,"h":64,"fr":30,"ip":0,"op":30,"layers":[{many}],
            "assets":[{{"id":"a","layers":[{inner}]}}]}}"#
    );
    let lottie = Lottie::parse(&doc).expect("parse");
    let start = Instant::now();
    // Late in the animation, where a search from the front is slowest.
    draw(&lottie, 49_000.0);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
}
