//! Writes a PNG of text at 12 to 32 px, dark on light and light on dark, gray and LCD.
//!
//! `cargo run --release -p mara-text --example specimen -- specimen.png [scale]`
//!
//! The blend is deliberately plain (linear in sRGB, no gamma or contrast correction), so it shows
//! the coverage the rasterizer produced rather than what a renderer makes of it.

use mara_scene::{Brush, GlyphBitmap, GlyphFormat, GlyphMode, GlyphSource, Op, Scene};
use mara_text::{Constraints, RichText, SpanStyle, TextStyle, TextSystem};
use mara_types::{Color, Point, Rect, SharedStr};
use std::error::Error;
use std::path::Path;

struct Canvas {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl Canvas {
    fn fill(&mut self, rect: Rect, color: Color) {
        let r = rect.round_out();
        for y in r.y.max(0)..r.bottom().min(self.height as i32) {
            for x in r.x.max(0)..r.right().min(self.width as i32) {
                self.blend(x, y, color, [color.a; 3]);
            }
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: Color, coverage: [f32; 3]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let at = (y as usize * self.width as usize + x as usize) * 3;
        for (i, source) in [color.r, color.g, color.b].into_iter().enumerate() {
            let below = f32::from(self.rgb[at + i]);
            let mixed = below + (source * 255.0 - below) * coverage[i];
            self.rgb[at + i] = mixed.round().clamp(0.0, 255.0) as u8;
        }
    }

    fn glyph(&mut self, bitmap: &GlyphBitmap, x: i32, y: i32, color: Color) {
        let (left, top) = (x + bitmap.left, y - bitmap.top);
        for row in 0..bitmap.height {
            for column in 0..bitmap.width {
                let i = (row * bitmap.width + column) as usize;
                let (px, py) = (left + column as i32, top + row as i32);
                match bitmap.format {
                    GlyphFormat::A8 => {
                        let a = f32::from(bitmap.data[i]) / 255.0 * color.a;
                        self.blend(px, py, color, [a; 3]);
                    }
                    GlyphFormat::Lcd => {
                        let c = &bitmap.data[i * 3..i * 3 + 3];
                        let a = [c[0], c[1], c[2]].map(|v| f32::from(v) / 255.0 * color.a);
                        self.blend(px, py, color, a);
                    }
                    GlyphFormat::Bgra => {
                        let p = &bitmap.data[i * 4..i * 4 + 4];
                        let a = f32::from(p[3]) / 255.0;
                        if a > 0.0 {
                            let straight = |v: u8| (f32::from(v) / 255.0 / a).min(1.0);
                            let color =
                                Color::new(straight(p[2]), straight(p[1]), straight(p[0]), 1.0);
                            self.blend(px, py, color, [a; 3]);
                        }
                    }
                }
            }
        }
    }

    fn scene(&mut self, scene: &Scene, glyphs: &mut dyn GlyphSource, mode: GlyphMode) {
        for op in scene.ops() {
            match op {
                Op::Rect(r) => {
                    if let Brush::Solid(color) = r.brush {
                        self.fill(r.shape.rect, color);
                    }
                }
                Op::Glyphs(run) => {
                    let Brush::Solid(color) = run.brush else {
                        continue;
                    };
                    for glyph in run.glyphs.iter() {
                        let quarters = (glyph.x * 4.0).round() as i32;
                        let key = run.glyph_key(
                            glyph.id,
                            run.size.into(),
                            quarters.rem_euclid(4) as u8,
                            mode,
                        );
                        if let Some(bitmap) = glyphs.rasterize(&key) {
                            let y = glyph.y.round() as i32;
                            self.glyph(&bitmap, quarters.div_euclid(4), y, color);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn fonts() -> std::io::Result<Vec<Vec<u8>>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/test-fonts");
    [
        "Inter-Regular.ttf",
        "InterVariable.ttf",
        "JetBrainsMono-Regular.ttf",
        "NotoSansArabic-Regular.ttf",
        "NotoSansHebrew-Regular.ttf",
        "NotoColorEmoji-COLRv1.ttf",
    ]
    .iter()
    .map(|name| std::fs::read(dir.join(name)))
    .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let output = args.next().unwrap_or_else(|| "specimen.png".into());
    let scale: f32 = args.next().map_or(Ok(1.0), |s| s.parse())?;
    let mut system = TextSystem::with_fonts_only(fonts()?);

    let (column, height) = (520.0, 640.0);
    let mut canvas = Canvas {
        width: (column * 4.0 * scale) as u32,
        height: (height * scale) as u32,
        rgb: vec![0; (column * 4.0 * scale) as usize * (height * scale) as usize * 3],
    };
    let panels = [
        (Color::hex(0x1a1a1a), Color::WHITE, GlyphMode::Gray),
        (Color::hex(0x1a1a1a), Color::WHITE, GlyphMode::Lcd),
        (Color::hex(0xe8e8e8), Color::hex(0x16181c), GlyphMode::Gray),
        (Color::hex(0xe8e8e8), Color::hex(0x16181c), GlyphMode::Lcd),
    ];
    for (panel, (ink, paper, mode)) in panels.into_iter().enumerate() {
        let left = panel as f32 * column * scale;
        canvas.fill(Rect::new(left, 0.0, column * scale, height * scale), paper);
        let mut y = 12.0;
        let constraints = Constraints::width(column - 24.0).scaled(scale);
        let base = |size: f32| TextStyle {
            family: SharedStr::from("Inter, sans-serif"),
            size,
            color: ink,
            ..TextStyle::default()
        };
        let mut block = |text: &RichText, style: &TextStyle, canvas: &mut Canvas| {
            let layout = system.layout(text, style, constraints);
            let origin = Point::new((left + 12.0 * scale).round(), (y * scale).round());
            let mut scene = Scene::new((canvas.width, canvas.height), paper);
            layout.paint(origin, &mut scene);
            for placed in layout.boxes() {
                let r = placed.rect;
                canvas.fill(
                    Rect::new(
                        origin.x + r.x * scale,
                        origin.y + r.y * scale,
                        r.width * scale,
                        r.height * scale,
                    ),
                    Color::hex(0x3b82f6),
                );
            }
            canvas.scene(&scene, &mut system, mode);
            y += layout.size().height + 6.0;
        };
        let label = format!(
            "{mode:?} coverage, {ink_name}",
            ink_name = if panel < 2 {
                "dark on light"
            } else {
                "light on dark"
            }
        );
        block(&label.into(), &base(13.0), &mut canvas);
        for size in [12.0, 14.0, 16.0, 20.0, 24.0, 32.0] {
            let text = format!("{size} Sphinx of black quartz, judge my vow. 0123 AVAToffee");
            block(
                &text.into(),
                &TextStyle {
                    ellipsis: true,
                    max_lines: Some(1),
                    ..base(size)
                },
                &mut canvas,
            );
        }
        block(
            &"EFHIL Tiimm illness minimum: the quick brown fox jumps over the lazy dog.".into(),
            &base(14.0),
            &mut canvas,
        );
        block(
            &"fn main() { let x != y => a -> b; // 0O1lI }".into(),
            &TextStyle {
                family: SharedStr::from("JetBrains Mono"),
                ..base(14.0)
            },
            &mut canvas,
        );
        let mixed = RichText::new("Bold italic under struck Blue  box.")
            .with_span(
                0..4,
                SpanStyle {
                    family: Some(SharedStr::from("Inter Variable")),
                    weight: Some(700),
                    ..SpanStyle::default()
                },
            )
            .with_span(
                5..11,
                SpanStyle {
                    italic: Some(true),
                    ..SpanStyle::default()
                },
            )
            .with_span(
                12..17,
                SpanStyle {
                    underline: Some(true),
                    ..SpanStyle::default()
                },
            )
            .with_span(
                18..24,
                SpanStyle {
                    strikethrough: Some(true),
                    ..SpanStyle::default()
                },
            )
            .with_span(
                25..29,
                SpanStyle {
                    color: Some(Color::hex(0x2563eb)),
                    size: Some(22.0),
                    underline: Some(true),
                    ..SpanStyle::default()
                },
            )
            .with_box(30, 1, 28.0, 14.0);
        block(&mixed, &base(16.0), &mut canvas);
        block(
            &"Synthetic bold (static Inter) and Latin glyphs".into(),
            &TextStyle {
                weight: 800,
                ..base(16.0)
            },
            &mut canvas,
        );
        block(
            &"English, עברית and العربية mixed.".into(),
            &base(18.0),
            &mut canvas,
        );
        block(&"السلام عليكم ورحمة الله".into(), &base(22.0), &mut canvas);
        block(
            &"Emoji 😀👨‍👩‍👧🇩🇪👍🏽❤️🌈 inline".into(),
            &base(20.0),
            &mut canvas,
        );
        block(
            &"A paragraph that is clamped to two lines, so that the second one ends in an \
              ellipsis which keeps the style of the text before it, however long it runs on and on past the end."
                .into(),
            &TextStyle {
                max_lines: Some(2),
                ellipsis: true,
                ..base(14.0)
            },
            &mut canvas,
        );
    }

    let file = std::io::BufWriter::new(std::fs::File::create(&output)?);
    let mut encoder = png::Encoder::new(file, canvas.width, canvas.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&canvas.rgb)?;
    println!("wrote {output}");
    Ok(())
}
