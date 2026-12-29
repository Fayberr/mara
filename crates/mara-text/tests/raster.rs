//! Glyph bitmaps, checked pixel by pixel.

mod common;

use common::*;
use mara_scene::{
    FixedSize, FontId, GlyphBitmap, GlyphFormat, GlyphKey, GlyphMode, GlyphRun, GlyphSource,
};
use mara_text::{Constraints, TextStyle, TextSystem};
use mara_types::SharedStr;

fn run(system: &mut TextSystem, text: &'static str, style: &TextStyle, scale: f32) -> GlyphRun {
    let c = Constraints::default().scaled(scale);
    let layout = system.layout(&text.into(), style, c);
    runs(&layout).remove(0)
}

fn key(run: &GlyphRun, subpixel: u8, mode: GlyphMode) -> GlyphKey {
    run.glyph_key(run.glyphs[0].id, run.size.into(), subpixel, mode)
}

fn raster(system: &mut TextSystem, run: &GlyphRun, subpixel: u8, mode: GlyphMode) -> GlyphBitmap {
    let bitmap = system
        .rasterize(&key(run, subpixel, mode))
        .expect("a bitmap");
    let bytes = match bitmap.format {
        GlyphFormat::A8 => 1,
        GlyphFormat::Lcd => 3,
        GlyphFormat::Bgra => 4,
    };
    assert_eq!(
        bitmap.data.len(),
        (bitmap.width * bitmap.height) as usize * bytes
    );
    bitmap
}

fn rows(bitmap: &GlyphBitmap) -> impl Iterator<Item = &[u8]> {
    bitmap.data.chunks(bitmap.width as usize)
}

fn ink(bitmap: &GlyphBitmap) -> f32 {
    bitmap.data.iter().map(|&v| f32::from(v) / 255.0).sum()
}

/// The horizontal center of mass of rows in `range`, in pixels from the glyph origin.
fn center(bitmap: &GlyphBitmap, range: std::ops::Range<usize>) -> f32 {
    let (mut sum, mut weight) = (0.0, 0.0);
    for row in rows(bitmap).skip(range.start).take(range.len()) {
        for (x, &v) in row.iter().enumerate() {
            sum += (x as f32 + 0.5) * f32::from(v);
            weight += f32::from(v);
        }
    }
    bitmap.left as f32 + sum / weight
}

#[test]
fn horizontal_stems_are_crisp_at_every_scale() {
    let mut s = system();
    for family in ["Inter", "JetBrains Mono"] {
        let style = TextStyle {
            family: SharedStr::from(family),
            ..style(14.0)
        };
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let e = run(&mut s, "E", &style, scale);
            for subpixel in 0..4 {
                let bitmap = raster(&mut s, &e, subpixel, GlyphMode::Gray);
                assert_eq!(bitmap.format, GlyphFormat::A8);
                // The arms of the E: rows that are fully covered across most of its width.
                let solid = |row: &&[u8]| row.iter().filter(|&&v| v == 255).count();
                let need = bitmap.width as usize - 4;
                let stems = rows(&bitmap).filter(|r| solid(r) >= need.max(2)).count();
                assert!(stems >= 1, "{family} x{scale} +{subpixel}: blurry E");
                // Hinting puts the top and bottom edges on whole pixels.
                for edge in [rows(&bitmap).next(), rows(&bitmap).last()] {
                    let edge = edge.expect("rows");
                    assert!(
                        edge.contains(&255),
                        "{family} x{scale}: soft edge row {edge:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn quarter_pixel_positions_shift_the_coverage() {
    let mut s = system();
    let l = run(&mut s, "l", &style(20.0), 1.0);
    let centers: Vec<f32> = (0..4)
        .map(|sub| {
            let bitmap = raster(&mut s, &l, sub, GlyphMode::Gray);
            center(&bitmap, 0..bitmap.height as usize)
        })
        .collect();
    // A center of mass of whole pixels is only good to an eighth of a pixel.
    assert!(centers.windows(2).all(|w| w[1] - w[0] > 0.1), "{centers:?}");
    let total = centers[3] - centers[0];
    assert!((total - 0.75).abs() < 0.13, "{centers:?}");
}

#[test]
fn lcd_has_three_filtered_channels_with_room_for_the_filter() {
    let mut s = system();
    let e = run(&mut s, "E", &style(14.0), 1.0);
    let gray = raster(&mut s, &e, 0, GlyphMode::Gray);
    let lcd = raster(&mut s, &e, 0, GlyphMode::Lcd);
    assert_eq!(lcd.format, GlyphFormat::Lcd);
    assert_eq!(lcd.height, gray.height);
    assert!(
        lcd.width > gray.width,
        "padding {} {}",
        lcd.width,
        gray.width
    );
    let pixels: Vec<&[u8]> = lcd.data.chunks(3).collect();
    assert!(
        pixels.iter().any(|p| p[0].abs_diff(p[2]) > 60),
        "color fringes at vertical edges"
    );
    // The filter tails fade out instead of being cut off at the bitmap's edge.
    let width = lcd.width as usize;
    for row in pixels.chunks(width) {
        assert!(row[0][0] < 40, "{:?}", row[0]);
        assert!(row[width - 1][2] < 40, "{:?}", row[width - 1]);
    }
}

#[test]
fn synthetic_bold_and_skew_change_the_shape() {
    let mut s = system();
    let regular = run(&mut s, "H", &style(32.0), 1.0);
    let bold = GlyphRun {
        embolden: true,
        ..regular.clone()
    };
    let slanted = GlyphRun {
        skew: 0.25,
        ..regular.clone()
    };
    let a = raster(&mut s, &regular, 0, GlyphMode::Gray);
    let b = raster(&mut s, &bold, 0, GlyphMode::Gray);
    let c = raster(&mut s, &slanted, 0, GlyphMode::Gray);
    assert!(ink(&b) > ink(&a) * 1.15, "{} {}", ink(&a), ink(&b));
    assert_eq!(a.height, b.height, "hinted heights are kept");
    let lean = |g: &GlyphBitmap| {
        let h = g.height as usize;
        center(g, 0..h / 4) - center(g, h - h / 4..h)
    };
    assert!(lean(&a).abs() < 0.3, "{}", lean(&a));
    assert!((3.0..7.0).contains(&lean(&c)), "{}", lean(&c));
}

#[test]
fn variable_coordinates_change_the_weight() {
    let mut s = TextSystem::with_fonts_only(vec![font("InterVariable.ttf")]);
    let weighted = |s: &mut TextSystem, weight| {
        let style = TextStyle {
            family: SharedStr::from("Inter Variable"),
            weight,
            ..style(32.0)
        };
        let run = run(s, "H", &style, 1.0);
        ink(&raster(s, &run, 0, GlyphMode::Gray))
    };
    let thin = weighted(&mut s, 200);
    let black = weighted(&mut s, 900);
    let regular = weighted(&mut s, 400);
    assert!(
        black > regular * 1.3 && regular > thin * 1.3,
        "{thin} {regular} {black}"
    );
    // Going back to the default after another instance must reset the face.
    assert_eq!(weighted(&mut s, 400), regular);
}

/// Premultiplied BGRA, sized like text of `px`, with strong color somewhere.
fn check_color(bitmap: &GlyphBitmap, px: f32) {
    assert_eq!(bitmap.format, GlyphFormat::Bgra);
    let pixels: Vec<&[u8]> = bitmap.data.chunks(4).collect();
    assert!(pixels.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
    let solid = pixels.iter().filter(|p| p[3] == 255).count();
    assert!(solid as f32 > px * px * 0.3, "{solid} solid pixels at {px}");
    // A yellow face: red and green high, blue low.
    let yellow = pixels
        .iter()
        .filter(|p| p[2] > 200 && p[1] > 150 && p[0] < 100)
        .count();
    assert!(
        yellow as f32 > px * px * 0.2,
        "{yellow} yellow pixels at {px}"
    );
    let side = bitmap.width.max(bitmap.height) as f32;
    assert!((px * 0.8..px * 1.4).contains(&side), "{side} at {px}");
    assert!(bitmap.top as f32 > px * 0.6, "above the baseline");
}

#[test]
fn color_emoji_from_colr_and_cbdt() {
    for file in ["NotoColorEmoji-COLRv1.ttf", "NotoColorEmoji-CBDT.ttf"] {
        let mut s = TextSystem::with_fonts_only(vec![font(file)]);
        for px in [16.0, 32.0, 96.0] {
            let face = run(&mut s, "\u{1F600}", &style(px), 1.0);
            let bitmap = raster(&mut s, &face, 0, GlyphMode::Gray);
            check_color(&bitmap, px);
            // Color glyphs look the same in LCD mode.
            assert_eq!(raster(&mut s, &face, 0, GlyphMode::Lcd), bitmap, "{file}");
        }
    }
}

#[test]
fn both_emoji_formats_agree_on_size_and_place() {
    let measure = |file| {
        let mut s = TextSystem::with_fonts_only(vec![font(file)]);
        let face = run(&mut s, "\u{2764}\u{FE0F}", &style(64.0), 1.0);
        let b = raster(&mut s, &face, 0, GlyphMode::Gray);
        let red = b
            .data
            .chunks(4)
            .filter(|p| p[2] > 180 && p[1] < 100 && p[3] == 255)
            .count();
        (b.left, b.top, b.width as i32, b.height as i32, red)
    };
    let colr = measure("NotoColorEmoji-COLRv1.ttf");
    let cbdt = measure("NotoColorEmoji-CBDT.ttf");
    assert!(colr.4 > 1200 && cbdt.4 > 1200, "{colr:?} {cbdt:?}");
    let center = |m: (i32, i32, i32, i32, usize)| (m.0 + m.2 / 2, m.1 - m.3 / 2);
    let (a, b) = (center(colr), center(cbdt));
    assert!(
        (a.0 - b.0).abs() <= 8 && (a.1 - b.1).abs() <= 8,
        "{colr:?} {cbdt:?}"
    );
}

#[test]
fn sbix_strikes_are_placed_and_scaled() {
    let mut s = TextSystem::with_fonts_only(vec![font("MaraSbixTest.ttf")]);
    // A 48 px red square in a 64 px strike whose bottom is 8 px below the baseline.
    let square = run(&mut s, "\u{E000}", &style(32.0), 1.0);
    let b = raster(&mut s, &square, 0, GlyphMode::Gray);
    assert_eq!((b.left, b.top, b.width, b.height), (0, 28, 32, 32));
    let pixel = |x: u32, y: u32| &b.data[((y * b.width + x) * 4) as usize..][..4];
    assert_eq!(pixel(16, 16), [40, 20, 220, 255]);
    assert_eq!(pixel(1, 1), [0, 0, 0, 0]);
    let coverage: f32 = b.data.chunks(4).map(|p| f32::from(p[3]) / 255.0).sum();
    assert!((coverage - 24.0 * 24.0).abs() < 2.0, "{coverage}");
    // Half a pixel to the right spreads the edges over one more column.
    let shifted = raster(&mut s, &square, 2, GlyphMode::Gray);
    assert_eq!(shifted.width, 33);
}

#[test]
fn glyphs_without_ink_and_nonsense_keys() {
    let mut s = system();
    let space = run(&mut s, " ", &style(20.0), 1.0);
    let blank = raster(&mut s, &space, 0, GlyphMode::Gray);
    assert_eq!((blank.width, blank.height), (0, 0));
    let good = key(&run(&mut s, "a", &style(20.0), 1.0), 0, GlyphMode::Gray);
    assert!(s.rasterize(&good).is_some());
    for bad in [
        GlyphKey {
            font: FontId(u32::MAX),
            ..good.clone()
        },
        GlyphKey {
            glyph: u32::MAX,
            ..good.clone()
        },
        GlyphKey {
            size: FixedSize(0),
            ..good.clone()
        },
        GlyphKey {
            size: FixedSize(u32::MAX),
            ..good.clone()
        },
    ] {
        assert!(s.rasterize(&bad).is_none(), "{bad:?}");
    }
}

#[test]
fn every_glyph_of_the_test_texts_rasterizes() {
    let mut s = system();
    let text = "The quick brown fox! \u{5E9}\u{5DC}\u{5D5}\u{5DD} \
                \u{627}\u{644}\u{633}\u{644}\u{627}\u{645} \u{1F308}\u{1F44D}\u{1F3FD}";
    for px in [9.0, 13.5, 40.0] {
        let layout = s.layout(&text.into(), &style(px), Constraints::default());
        for run in runs(&layout) {
            for glyph in run.glyphs.iter() {
                let key = run.glyph_key(glyph.id, run.size.into(), 1, GlyphMode::Lcd);
                assert!(s.rasterize(&key).is_some(), "{key:?}");
            }
        }
    }
}
