//! Times layout of a 200 word paragraph and rasterization per glyph.
//!
//! `cargo run --release -p mara-text --example measure`

use mara_scene::{GlyphKey, GlyphMode, GlyphSource, Op, Scene};
use mara_text::{Constraints, TextStyle, TextSystem};
use mara_types::{Color, Point, SharedStr};
use std::collections::HashSet;
use std::error::Error;
use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

const WORDS: [&str; 20] = [
    "the",
    "quick",
    "brown",
    "fox",
    "jumps",
    "over",
    "lazy",
    "dog",
    "while",
    "seven",
    "wizards",
    "quietly",
    "examine",
    "their",
    "broken",
    "clockwork",
    "lanterns",
    "beside",
    "an",
    "AVATAR",
];

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn micros(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e6
}

/// A 200 word paragraph; `salt` makes it unique so that no cache can answer.
fn paragraph(salt: usize) -> String {
    let mut text = format!("{salt}");
    for i in 0..200 {
        text.push(' ');
        text.push_str(WORDS[(i * 7 + i / 20 + salt) % WORDS.len()]);
    }
    text
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/test-fonts");
    let mut fonts = Vec::new();
    for name in ["Inter-Regular.ttf", "NotoColorEmoji-COLRv1.ttf"] {
        fonts.push(std::fs::read(dir.join(name))?);
    }
    let cbdt = std::fs::read(dir.join("NotoColorEmoji-CBDT.ttf"))?;
    let mut system = TextSystem::with_fonts_only(fonts);
    let style = TextStyle {
        family: SharedStr::from("Inter"),
        size: 14.0,
        ..TextStyle::default()
    };
    let clamped = TextStyle {
        max_lines: Some(3),
        ellipsis: true,
        ..style.clone()
    };
    let width = Constraints::width(420.0);
    const ROUNDS: usize = 201;

    let mut fresh = Vec::new();
    let mut rewidth = Vec::new();
    let mut cached = Vec::new();
    let mut ellipsized = Vec::new();
    let mut paint = Vec::new();
    for i in 0..ROUNDS {
        let text = paragraph(i).into();
        let start = Instant::now();
        let layout = system.layout(&text, &style, width);
        fresh.push(micros(start));

        let start = Instant::now();
        black_box(system.layout(&text, &style, Constraints::width(300.0)));
        rewidth.push(micros(start));

        let start = Instant::now();
        black_box(system.layout(&text, &style, width));
        cached.push(micros(start));

        let start = Instant::now();
        black_box(system.layout(&text, &clamped, width));
        ellipsized.push(micros(start));

        let mut scene = Scene::new((800, 600), Color::WHITE);
        let start = Instant::now();
        layout.paint(Point::ZERO, &mut scene);
        paint.push(micros(start));
        black_box(scene);
    }
    println!("200 words at 14 px, 420 px wide, median of {ROUNDS}:");
    println!("  first layout         {:8.1} us", median(fresh));
    println!("  same text, new width {:8.1} us", median(rewidth));
    println!("  cached               {:8.2} us", median(cached));
    println!(
        "  clamped to 3 lines   {:8.1} us (text already shaped)",
        median(ellipsized)
    );
    println!("  paint                {:8.2} us", median(paint));

    // Every distinct glyph key of a sample, rasterized from scratch.
    let sample = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,;:!?()&@";
    for (label, mode, px) in [
        ("gray 14 px", GlyphMode::Gray, 14.0),
        ("lcd  14 px", GlyphMode::Lcd, 14.0),
        ("gray 32 px", GlyphMode::Gray, 32.0),
    ] {
        let layout = system.layout(
            &sample.into(),
            &TextStyle {
                size: px,
                ..style.clone()
            },
            Constraints::default(),
        );
        time_glyphs(label, &mut system, &layout, mode);
    }
    let emoji = "\u{1F600}\u{1F308}\u{1F44D}\u{2764}\u{FE0F}";
    for (label, fonts_only) in [("COLRv1 20 px", None), ("CBDT 20 px", Some(cbdt))] {
        let mut own;
        let system = match fonts_only {
            Some(data) => {
                own = TextSystem::with_fonts_only(vec![data]);
                &mut own
            }
            None => &mut system,
        };
        let layout = system.layout(
            &emoji.into(),
            &TextStyle {
                size: 20.0,
                ..style.clone()
            },
            Constraints::default(),
        );
        time_glyphs(label, system, &layout, GlyphMode::Gray);
    }
    Ok(())
}

fn time_glyphs(
    label: &str,
    system: &mut TextSystem,
    layout: &mara_text::TextLayout,
    mode: GlyphMode,
) {
    let mut scene = Scene::new((1, 1), Color::WHITE);
    layout.paint(Point::ZERO, &mut scene);
    let mut keys: HashSet<GlyphKey> = HashSet::new();
    for op in scene.ops() {
        if let Op::Glyphs(run) = op {
            for glyph in run.glyphs.iter() {
                for subpixel in 0..4 {
                    keys.insert(run.glyph_key(glyph.id, run.size.into(), subpixel, mode));
                }
            }
        }
    }
    let mut rounds = Vec::new();
    for _ in 0..21 {
        let start = Instant::now();
        for key in &keys {
            black_box(system.rasterize(key));
        }
        rounds.push(micros(start) / keys.len() as f64);
    }
    println!(
        "rasterize {label:13} {:8.1} us per glyph ({} keys)",
        median(rounds),
        keys.len()
    );
}
