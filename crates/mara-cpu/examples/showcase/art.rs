use mara_scene::*;
use mara_types::{Color, Corners, Point, Rect};
use std::sync::Arc;

pub const INK: Color = Color::hex(0xe9ebf2);
pub const MUTED: Color = Color::hex(0xa6aec4);
pub const DARK: Color = Color::hex(0x161b2a);
pub const JADE: Color = Color::hex(0x87ddd3);

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}

pub fn round(x: f32, y: f32, w: f32, h: f32, r: f32) -> Shape {
    Shape::rounded(rect(x, y, w, h), r)
}

pub fn squircle(r: Rect, radius: f32) -> Shape {
    Shape::new(r, Corners::from(radius), 0.65)
}

pub fn fill(s: &mut Scene, shape: impl Into<Shape>, brush: impl Into<Brush>) {
    s.push(Op::Rect(RectOp::new(shape, brush)));
}

pub fn stroke(s: &mut Scene, shape: impl Into<Shape>, width: f32, brush: impl Into<Brush>) {
    s.push(Op::Border(BorderOp::new(shape, width, brush)));
}

pub fn gradient(start: Point, end: Point, colors: [Color; 2]) -> Brush {
    Brush::Linear(Arc::new(LinearGradient::new(
        start,
        end,
        [
            GradientStop::new(0.0, colors[0]),
            GradientStop::new(1.0, colors[1]),
        ],
    )))
}

pub fn vertical(r: Rect, top: Color, bottom: Color) -> Brush {
    gradient(r.origin(), Point::new(r.x, r.bottom()), [top, bottom])
}

pub fn label(s: &mut Scene, x: f32, y: f32, size: f32, word: &str, brush: impl Into<Brush>) {
    let glyphs: Arc<[Glyph]> = word
        .chars()
        .enumerate()
        .filter(|(_, c)| *c != ' ')
        .map(|(i, c)| Glyph::new(c as u32, x + size * 0.79 * i as f32, y))
        .collect::<Vec<_>>()
        .into();
    s.push(Op::Glyphs(GlyphRun::new(FontId(1), size, brush, glyphs)));
}

pub fn heading(s: &mut Scene, title: &str) {
    fill(s, round(30.0, 29.0, 6.0, 23.0, 3.0), JADE);
    label(s, 49.0, 50.0, 22.0, title, INK);
}

pub fn shadow(s: &mut Scene, shape: Shape, alpha: f32, blur: f32, y: f32) {
    s.push(Op::Shadow(ShadowOp::new(
        shape,
        Color::hex(0x030611).with_alpha(alpha),
        Point::new(0.0, y),
        blur,
    )));
}

pub fn wallpaper(size: (u32, u32)) -> Image {
    let (w, h) = size;
    let mut pixels = Vec::with_capacity(w as usize * h as usize);
    let colors = [
        Color::hex(0x101324),
        Color::hex(0x30345a),
        Color::hex(0x536d8f),
        Color::hex(0x427581),
        Color::hex(0x8dc5af),
        Color::hex(0xb78d9b),
    ];
    for j in 0..h {
        let y = j as f32 / h as f32;
        for i in 0..w {
            let x = i as f32 / w as f32;
            let sweep = |phase: f32, curve: f32| {
                (y - phase - (x * 4.2 + curve).sin() * 0.19 - (x * 8.0 + phase * 7.0).sin() * 0.045)
                    * 100.0
            };
            let mut c = colors[0].mix(colors[1], (y * 0.65 + x * 0.3).clamp(0.0, 1.0));
            for (k, offset) in [0.83, 0.72, 0.60, 0.43].into_iter().enumerate() {
                let edge = sweep(offset, k as f32 * 0.24);
                let shade = (0.62 - (edge / 27.0).abs()).max(0.1);
                let layer = colors[k + 2].mix(colors[k + 1], shade);
                c = c.mix(
                    layer,
                    (0.5 - edge).clamp(0.0, 1.0) * (0.42 + 0.12 * k as f32),
                );
            }
            let horizon = (x - 0.22).powi(2) + (y - 0.87).powi(2);
            c = c.mix(Color::hex(0x3d6471), (0.34 - horizon * 0.57).max(0.0));
            let grain = ((i.wrapping_mul(826_537) ^ j.wrapping_mul(2_761_527))
                .wrapping_mul(118_178_349)
                >> 25) as f32;
            let grain = (grain / 127.0 - 0.5) * 0.017;
            pixels.push(Color::new(c.r + grain, c.g + grain, c.b + grain, 1.0).to_premul_bgra8());
        }
    }
    Image::new(ImageId(0x100), size, 1, pixels).with_opaque(true)
}

pub fn put_image(s: &mut Scene, image: Image, shape: impl Into<Shape>) {
    s.push(Op::Image(ImageOp::new(image, shape)));
}

pub struct DemoFont;

impl GlyphSource for DemoFont {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap> {
        let h = key.size.to_px().round().max(3.0) as u32;
        let width = ((h as f32 * 5.0 / 7.0).ceil() as u32) + 2;
        let letter = char::from_u32(key.glyph)?;
        if letter == '◆' {
            let mut data = Vec::new();
            for y in 0..h {
                for x in 0..width {
                    let u = (x as f32 + 0.5) / width as f32 - 0.5;
                    let v = (y as f32 + 0.5) / h as f32 - 0.5;
                    let a = ((0.53 - u.abs() - v.abs()) * h as f32).clamp(0.0, 1.0);
                    let c = Color::hex(0xffc48a)
                        .mix(Color::hex(0xe96999), (u + v + 0.5).clamp(0.0, 1.0));
                    data.extend_from_slice(&c.with_alpha(a).to_premul_bgra8().to_le_bytes());
                }
            }
            return Some(GlyphBitmap {
                left: 0,
                top: h as i32,
                width,
                height: h,
                format: GlyphFormat::Bgra,
                data,
            });
        }
        let rows = glyph_rows(letter)?;
        let lcd = key.mode == GlyphMode::Lcd;
        let mut data = Vec::with_capacity(width as usize * h as usize * if lcd { 3 } else { 1 });
        let unit = h as f32 / 7.0;
        let center = 0.25 * f32::from(key.subpixel_x);
        let sample = |x: f32, y: f32| {
            let mut ink = 0.0_f32;
            for sy in [-0.375, -0.125, 0.125, 0.375] {
                for sx in [-0.375, -0.125, 0.125, 0.375] {
                    let px = (x + sx - center) / unit;
                    let py = (y + sy) / unit;
                    let (i, j) = (px.floor() as i32, py.floor() as i32);
                    if (0..5).contains(&i)
                        && (0..7).contains(&j)
                        && rows[j as usize] & (16 >> i) != 0
                    {
                        ink += 1.0 / 16.0;
                    }
                }
            }
            (ink * 255.0 + 0.5) as u8
        };
        for y in 0..h {
            for x in 0..width {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                if lcd {
                    data.extend([-0.25, 0.0, 0.25].map(|shift| sample(x + shift, y)));
                } else {
                    data.push(sample(x, y));
                }
            }
        }
        Some(GlyphBitmap {
            left: 0,
            top: h as i32,
            width,
            height: h,
            format: if lcd {
                GlyphFormat::Lcd
            } else {
                GlyphFormat::A8
            },
            data,
        })
    }
}

fn glyph_rows(c: char) -> Option<[u8; 7]> {
    Some(match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [15, 16, 16, 16, 16, 16, 15],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 16, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [31, 4, 4, 4, 4, 4, 31],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 17, 25, 21, 19, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 6, 8, 16, 31],
        '3' => [31, 2, 4, 2, 1, 17, 14],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        _ => return None,
    })
}
