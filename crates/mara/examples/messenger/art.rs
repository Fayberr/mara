//! Pictures made in code, so the example needs no files: photos, stickers,
//! custom emoji and a few animations.

use mara::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// How many different photos there are; attachments share them.
const PHOTOS: u64 = 12;

/// Which kind of picture and which one of them.
type Key = (u8, u64);

/// Encoded pictures, shared with the service thread, which makes them.
static BYTES: LazyLock<Mutex<HashMap<Key, Arc<[u8]>>>> = LazyLock::new(Mutex::default);

thread_local! {
    static IMAGES: RefCell<HashMap<Key, Image>> = RefCell::new(HashMap::new());
}

fn cached_image(key: (u8, u64), make: impl FnOnce() -> Image) -> Image {
    IMAGES.with(|map| map.borrow_mut().entry(key).or_insert_with(make).clone())
}

fn cached_bytes(key: Key, make: impl FnOnce() -> Vec<u8>) -> Arc<[u8]> {
    let found = BYTES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .cloned();
    // Made outside the lock: a picture takes a while.
    found.unwrap_or_else(|| {
        let bytes: Arc<[u8]> = make().into();
        BYTES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_insert(bytes)
            .clone()
    })
}

/// Makes every picture a message can carry, as the service holds them.
pub fn prepare() {
    for id in 0..PHOTOS {
        photo(id, false);
        photo(id, true);
    }
    for id in 0..3 {
        animation(id);
    }
}

/// Coverage of a shape from its signed distance in pixels.
fn cover(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

fn circle(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (x - cx).hypot(y - cy) - r
}

fn segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32), r: f32) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-3)).clamp(0.0, 1.0);
    (x - a.0 - dx * t).hypot(y - a.1 - dy * t) - r
}

fn over(base: Color, top: Color, coverage: f32) -> Color {
    base.mix(top, coverage * top.a)
}

/// A landscape study: sky, sun, three ridges and water, different per seed.
fn landscape(seed: u64, width: u32, height: u32) -> Vec<u32> {
    let pick = |from: &[u32], at: u64| Color::hex(from[at as usize % from.len()]);
    let sky_top = pick(
        &[0x8fb8d8, 0xd9a38f, 0x7f9fc4, 0xc7b3d9, 0x9ecac0, 0xe2bf7f],
        seed,
    );
    let sky_low = pick(
        &[0xf2e3c9, 0xf7d9b0, 0xdfe8ee, 0xf3dbe0, 0xe8f1de, 0xfbeccb],
        seed,
    );
    let ridge = pick(
        &[0x5c7a63, 0x7a6552, 0x536b7f, 0x6d5d78, 0x4f7570, 0x8a7045],
        seed / 3,
    );
    let phase = (seed % 97) as f32 * 0.37;
    let sun = (
        0.2 + (seed % 7) as f32 * 0.09,
        0.24 + (seed % 3) as f32 * 0.06,
    );
    let mut pixels = Vec::with_capacity((width * height) as usize);
    let (w, h) = (width as f32, height as f32);
    for y in 0..height {
        for x in 0..width {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (u, v) = (px / w, py / h);
            let mut color = sky_top.mix(sky_low, (v * 1.6).min(1.0));
            let d = circle(px, py, sun.0 * w, sun.1 * h, h * 0.09);
            color = over(color, Color::hex(0xfff3d6), cover(d));
            for (layer, (base, amp)) in [(0.46, 0.09), (0.58, 0.07), (0.72, 0.05)]
                .iter()
                .enumerate()
            {
                let l = layer as f32;
                let top = (base
                    + amp * (u * (5.0 + 2.0 * l) + phase + l * 2.1).sin()
                    + amp * 0.4 * (u * (13.0 + l) + phase * 3.0).sin())
                    * h;
                let tone = sky_low.mix(ridge, 0.45 + 0.27 * l);
                color = over(color, tone, cover(top - py));
            }
            if v > 0.84 {
                let glint = ((u * 90.0 + v * 400.0 + phase).sin() * 0.5 + 0.5).powi(12);
                color = sky_low
                    .mix(ridge, 0.55)
                    .mix(Color::WHITE, glint * 0.35 * (v - 0.84) * 6.0);
            }
            pixels.push(color.to_premul_bgra8());
        }
    }
    pixels
}

fn encode_png(width: u32, height: u32, pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    let rgb: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    if let Ok(mut writer) = encoder.write_header() {
        // Writing to a Vec cannot fail.
        let _ = writer.write_image_data(&rgb);
    }
    out
}

/// The encoded photo behind an image attachment, as a server would send it.
pub fn photo(id: u64, portrait: bool) -> Arc<[u8]> {
    let variant = id % PHOTOS;
    cached_bytes((u8::from(portrait), variant), || {
        let (w, h) = if portrait { (450, 600) } else { (640, 420) };
        encode_png(w, h, &landscape(variant * 31 + 5, w, h))
    })
}

/// The six custom emoji, in the order of the server's names.
pub fn custom_emoji(name: &str) -> Option<Image> {
    let at = ["alder", "kiln", "wave_boat", "saw", "bee", "spark"]
        .iter()
        .position(|&n| n == name)? as u64;
    Some(cached_image((2, at), || {
        const S: u32 = 64;
        let mut pixels = Vec::with_capacity((S * S) as usize);
        for y in 0..S {
            for x in 0..S {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut color = Color::TRANSPARENT;
                let mut paint = |d: f32, c: u32| {
                    let c = Color::hex(c);
                    let a = cover(d);
                    if a > 0.0 {
                        let keep = color.a * (1.0 - a);
                        let out = a + keep;
                        color = Color {
                            r: (c.r * a + color.r * keep) / out,
                            g: (c.g * a + color.g * keep) / out,
                            b: (c.b * a + color.b * keep) / out,
                            a: out,
                        };
                    }
                };
                match at {
                    0 => {
                        paint(circle(x, y, 32.0, 27.0, 22.0), 0x4e7d4a);
                        paint(segment(x, y, (32.0, 30.0), (32.0, 58.0), 4.0), 0x7a5236);
                        paint(segment(x, y, (32.0, 42.0), (22.0, 30.0), 2.5), 0x7a5236);
                    }
                    1 => {
                        paint(circle(x, y, 32.0, 34.0, 26.0), 0xb45a37);
                        paint(circle(x, y, 32.0, 40.0, 15.0), 0x3a2620);
                        paint(circle(x, y, 32.0, 45.0, 8.0), 0xf2a93b);
                    }
                    2 => {
                        paint(segment(x, y, (10.0, 40.0), (54.0, 40.0), 8.0), 0x2b568f);
                        paint(segment(x, y, (30.0, 10.0), (30.0, 34.0), 2.5), 0x7a5236);
                        paint(segment(x, y, (36.0, 14.0), (46.0, 30.0), 6.0), 0xf0e6d2);
                        paint(segment(x, y, (8.0, 55.0), (56.0, 55.0), 3.0), 0x72cbc4);
                    }
                    3 => {
                        paint(segment(x, y, (12.0, 48.0), (50.0, 16.0), 7.0), 0x8f989d);
                        paint(circle(x, y, 49.0, 17.0, 11.0), 0x9c4526);
                        for i in 0..5 {
                            let t = i as f32 * 8.0;
                            paint(circle(x, y, 16.0 + t, 52.0 - t * 0.84, 3.0), 0x6d767b);
                        }
                    }
                    4 => {
                        paint(circle(x, y, 22.0, 22.0, 11.0), 0xbfd8ee);
                        paint(circle(x, y, 42.0, 22.0, 11.0), 0xbfd8ee);
                        paint(segment(x, y, (24.0, 40.0), (40.0, 40.0), 15.0), 0xf0b429);
                        paint(segment(x, y, (28.0, 27.0), (28.0, 53.0), 3.0), 0x2a2420);
                        paint(segment(x, y, (38.0, 27.0), (38.0, 53.0), 3.0), 0x2a2420);
                    }
                    _ => {
                        for (a, b) in [((32.0, 6.0), (32.0, 58.0)), ((6.0, 32.0), (58.0, 32.0))] {
                            paint(segment(x, y, a, b, 4.5), 0xe0962f);
                        }
                        paint(segment(x, y, (17.0, 17.0), (47.0, 47.0), 3.0), 0xf2bd52);
                        paint(segment(x, y, (47.0, 17.0), (17.0, 47.0), 3.0), 0xf2bd52);
                        paint(circle(x, y, 32.0, 32.0, 9.0), 0xfff1c4);
                    }
                }
                pixels.push(color.to_premul_bgra8());
            }
        }
        Image::new(ImageId(0x4d53_4500 + at), (S, S), 0, pixels)
    }))
}

pub const STICKERS: [&str; 12] = [
    "Thumbs up sun",
    "Kettle time",
    "Well done",
    "On my way",
    "Nice joint",
    "Seedling",
    "Night owl",
    "High tide",
    "Sawdust",
    "Thank you",
    "Question",
    "Party",
];

/// A round badge of a sticker: a ring, a face and a few accents.
pub fn sticker(at: u8) -> Image {
    let at = u64::from(at) % STICKERS.len() as u64;
    cached_image((3, at), || {
        const S: u32 = 256;
        let tones = [
            0xf2b441, 0x5d8a66, 0xc96a4a, 0x4f79a8, 0x8a6a9e, 0x74a860, 0x5b5f8d, 0x3f93a0,
            0xb58a57, 0xd1708a, 0x6b86c2, 0xdd8f3f,
        ];
        let base = Color::hex(tones[at as usize]);
        let ink = Color::hex(0x2b211c);
        let mut pixels = Vec::with_capacity((S * S) as usize);
        for y in 0..S {
            for x in 0..S {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                let outer = circle(x, y, 128.0, 128.0, 112.0);
                let mut color = base.mix(Color::WHITE, ((200.0 - y) / 500.0).max(0.0));
                color = over(color, Color::WHITE, cover((outer + 7.0).abs() - 7.0));
                let ex = 34.0 + (at % 3) as f32 * 5.0;
                let ey = 104.0 + (at % 2) as f32 * 6.0;
                for side in [-1.0, 1.0] {
                    color = over(color, ink, cover(circle(x, y, 128.0 + side * ex, ey, 11.0)));
                    color = over(
                        color,
                        Color::hex(0xf58f7c),
                        cover(circle(x, y, 128.0 + side * (ex + 24.0), ey + 30.0, 13.0)) * 0.6,
                    );
                }
                let open = at % 4 == 3;
                let mouth = if open {
                    circle(x, y, 128.0, 164.0, 20.0)
                } else {
                    let r = circle(x, y, 128.0, 140.0, 40.0).abs() - 5.5;
                    r.max(156.0 - y)
                };
                color = over(color, ink, cover(mouth));
                let turn = at as f32 * 0.6;
                for i in 0..(at % 5 + 2) {
                    let a = turn + i as f32 * 0.55 - 2.3;
                    let (cx, cy) = (128.0 + 82.0 * a.cos(), 128.0 + 82.0 * a.sin());
                    color = over(
                        color,
                        Color::hex(0xfff2c2),
                        cover(circle(x, y, cx, cy, 9.0)),
                    );
                }
                color.a = cover(outer);
                pixels.push(color.to_premul_bgra8());
            }
        }
        Image::new(ImageId(0x5354_4b00 + at), (S, S), 0, pixels)
    })
}

/// A small looping GIF: boats bobbing, a sun turning.
pub fn animation(id: u64) -> Arc<[u8]> {
    let variant = id % 3;
    cached_bytes((4, variant), || {
        const W: u16 = 240;
        const H: u16 = 160;
        const FRAMES: u32 = 20;
        // A fixed 6x7x6 color cube: flat shapes need no smarter palette.
        let palette: Vec<u8> = (0..252u16)
            .flat_map(|i| {
                let (r, g, b) = (i / 42, i / 6 % 7, i % 6);
                [(r * 51) as u8, (g * 255 / 6) as u8, (b * 51) as u8]
            })
            .collect();
        let mut out = Vec::new();
        let Ok(mut encoder) = gif::Encoder::new(&mut out, W, H, &palette) else {
            return out.clone();
        };
        let _ = encoder.set_repeat(gif::Repeat::Infinite);
        for frame in 0..FRAMES {
            let t = frame as f32 / FRAMES as f32 * std::f32::consts::TAU;
            let mut indices = Vec::with_capacity(usize::from(W) * usize::from(H));
            for y in 0..H {
                for x in 0..W {
                    let (x, y) = (f32::from(x) + 0.5, f32::from(y) + 0.5);
                    let mut color = Color::hex([0xcfe3ea, 0xf3dcc4, 0xd9d4ec][variant as usize]);
                    let bob = (t + variant as f32).sin() * 5.0;
                    color = over(
                        color,
                        Color::hex(0xf2b441),
                        cover(circle(x, y, 188.0, 40.0, 18.0 + 2.0 * t.cos())),
                    );
                    color = over(
                        color,
                        Color::hex(0x9c4526),
                        cover(segment(
                            x,
                            y,
                            (88.0, 104.0 + bob),
                            (152.0, 104.0 + bob),
                            12.0,
                        )),
                    );
                    color = over(
                        color,
                        Color::hex(0xfffbf2),
                        cover(segment(
                            x,
                            y,
                            (120.0, 48.0 + bob),
                            (130.0, 80.0 + bob),
                            10.0,
                        )),
                    );
                    color = over(
                        color,
                        Color::hex(0x4a3b30),
                        cover(segment(x, y, (114.0, 36.0 + bob), (114.0, 92.0 + bob), 2.0)),
                    );
                    let wave = 118.0 + (x / 22.0 + t).sin() * 5.0;
                    color = over(color, Color::hex(0x3f7f93), cover(wave - y));
                    let low = 138.0 + (x / 17.0 - t).sin() * 4.0;
                    color = over(color, Color::hex(0x2c5f73), cover(low - y));
                    let step = |v: f32, n: f32| (v.clamp(0.0, 1.0) * n + 0.5) as u16;
                    let at = step(color.r, 5.0) * 42 + step(color.g, 6.0) * 6 + step(color.b, 5.0);
                    indices.push(at as u8);
                }
            }
            let picture = gif::Frame {
                width: W,
                height: H,
                buffer: indices.into(),
                delay: 8,
                ..gif::Frame::default()
            };
            if encoder.write_frame(&picture).is_err() {
                break;
            }
        }
        drop(encoder);
        out
    })
}
