//! Filmstrip stitching, frame sampling, and crisp software pointer/key overlays.

use crate::HeadlessError;
use mara_testing::Pixels;
use mara_types::{Color, IntRect, Point};
use std::path::Path;

/// Collects sampled frames and stitches them horizontally into a filmstrip PNG.
#[derive(Clone, Debug)]
pub struct StripCollector {
    every: usize,
    seen: usize,
    gap: u32,
    bg: Color,
    frames: Vec<Pixels>,
}

impl StripCollector {
    pub fn new(every: usize) -> Self {
        Self {
            every: every.max(1),
            seen: 0,
            gap: 8,
            bg: Color::hex(0x18181b),
            frames: Vec::new(),
        }
    }

    pub fn with_style(mut self, gap: u32, bg: Color) -> Self {
        self.gap = gap;
        self.bg = bg;
        self
    }

    pub fn push(&mut self, pixels: &Pixels) {
        let take = self.seen.is_multiple_of(self.every);
        self.seen += 1;
        if take && pixels.width > 0 && pixels.height > 0 {
            self.frames.push(pixels.clone());
        }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn build(&self) -> Pixels {
        let refs: Vec<&Pixels> = self.frames.iter().collect();
        Pixels::stack_horizontal(&refs, self.gap, self.bg)
    }

    pub fn save(&self, path: &Path) -> Result<(), HeadlessError> {
        let strip = self.build();
        if strip.width == 0 || strip.height == 0 {
            return Err(HeadlessError::Io(
                "cannot write empty filmstrip (no frames captured)".into(),
            ));
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                HeadlessError::Io(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        strip.save(path).map_err(HeadlessError::Io)
    }
}

/// Applies optional pointer cursor and keystroke badge overlays onto `pixels`.
pub fn apply_overlays(
    pixels: &Pixels,
    crop_rect: Option<IntRect>,
    pointer: Point,
    key_badge: Option<&str>,
    scale: f32,
    draw_pointer: bool,
    draw_keys: bool,
) -> Pixels {
    let mut out = pixels.clone();
    if draw_pointer {
        let ox = crop_rect.map_or(0, |r| r.x);
        let oy = crop_rect.map_or(0, |r| r.y);
        let px = (pointer.x * scale - ox as f32).round() as i32;
        let py = (pointer.y * scale - oy as f32).round() as i32;
        paint_pointer(&mut out, px, py, scale.max(1.0));
    }
    if draw_keys
        && let Some(label) = key_badge
        && !label.is_empty()
    {
        paint_key_badge(&mut out, label, scale.max(1.0));
    }
    out
}

/// Draws a crisp arrow cursor (white outline, dark fill) with its hotspot at `(x, y)`.
pub fn paint_pointer(pixels: &mut Pixels, x: i32, y: i32, scale: f32) {
    // Classic 12x18 pointer silhouette: 'W' = white outline, 'B' = dark fill.
    const CURSOR: &[&[u8]] = &[
        b"W           ",
        b"WW          ",
        b"WBW         ",
        b"WBBW        ",
        b"WBBBW       ",
        b"WBBBBW      ",
        b"WBBBBBW     ",
        b"WBBBBBBW    ",
        b"WBBBBBBBW   ",
        b"WBBBBBBBBW  ",
        b"WBBBBBBBBBW ",
        b"WBBBBWWWWWW ",
        b"WBBWBBW     ",
        b"WBW WBBW    ",
        b"WW  WBBW    ",
        b"W    WBBW   ",
        b"     WBBW   ",
        b"      WW    ",
    ];
    let s = scale.round().clamp(1.0, 4.0) as i32;
    let white = pack_bgra(255, 255, 255, 255);
    let dark = pack_bgra(17, 24, 39, 255);
    for (row_idx, row) in CURSOR.iter().enumerate() {
        for (col_idx, &ch) in row.iter().enumerate() {
            let color = match ch {
                b'W' => white,
                b'B' => dark,
                _ => continue,
            };
            for dy in 0..s {
                for dx in 0..s {
                    set_px(
                        pixels,
                        x + col_idx as i32 * s + dx,
                        y + row_idx as i32 * s + dy,
                        color,
                    );
                }
            }
        }
    }
}

/// Draws a high-contrast keystroke badge in the bottom-right corner using a compact 5x7 bitmap font.
pub fn paint_key_badge(pixels: &mut Pixels, label: &str, scale: f32) {
    let s = scale.round().clamp(1.0, 3.0) as i32;
    let chars: Vec<char> = label.chars().take(24).collect();
    if chars.is_empty() || pixels.width < 20 || pixels.height < 16 {
        return;
    }
    let char_w = 5 * s;
    let char_h = 7 * s;
    let char_gap = s;
    let pad_x = 6 * s;
    let pad_y = 4 * s;
    let text_w = chars.len() as i32 * char_w + (chars.len() as i32 - 1) * char_gap;
    let box_w = text_w + pad_x * 2;
    let box_h = char_h + pad_y * 2;
    let margin = 10 * s;
    let bx = pixels.width as i32 - box_w - margin;
    let by = pixels.height as i32 - box_h - margin;
    if bx < 0 || by < 0 {
        return;
    }

    // Translucent dark pill background + subtle border.
    for dy in 0..box_h {
        for dx in 0..box_w {
            let border = dx == 0 || dy == 0 || dx == box_w - 1 || dy == box_h - 1;
            if border {
                blend_px(pixels, bx + dx, by + dy, 255, 255, 255, 96);
            } else {
                blend_px(pixels, bx + dx, by + dy, 15, 23, 42, 220);
            }
        }
    }

    let white = pack_bgra(248, 250, 252, 255);
    for (i, ch) in chars.iter().enumerate() {
        let glyph = glyph_5x7(*ch);
        let gx = bx + pad_x + i as i32 * (char_w + char_gap);
        let gy = by + pad_y;
        for (ry, &bits) in glyph.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    for sy in 0..s {
                        for sx in 0..s {
                            set_px(pixels, gx + rx * s + sx, gy + ry as i32 * s + sy, white);
                        }
                    }
                }
            }
        }
    }
}

fn pack_bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    u32::from_le_bytes([b, g, r, a])
}

fn set_px(pixels: &mut Pixels, x: i32, y: i32, color: u32) {
    if x < 0 || y < 0 || x >= pixels.width as i32 || y >= pixels.height as i32 {
        return;
    }
    let idx = (y as u32 * pixels.width + x as u32) as usize;
    pixels.raw_mut()[idx] = color;
}

fn blend_px(pixels: &mut Pixels, x: i32, y: i32, sr: u8, sg: u8, sb: u8, sa: u8) {
    if x < 0 || y < 0 || x >= pixels.width as i32 || y >= pixels.height as i32 {
        return;
    }
    let idx = (y as u32 * pixels.width + x as u32) as usize;
    let dst = pixels.raw()[idx];
    let [db, dg, dr, da] = dst.to_le_bytes();
    let inv = 255 - u32::from(sa);
    let a = u32::from(sa);
    let mix = |s: u8, d: u8| ((u32::from(s) * a + u32::from(d) * inv + 127) / 255).min(255) as u8;
    let oa = (a + (u32::from(da) * inv + 127) / 255).min(255) as u8;
    pixels.raw_mut()[idx] = pack_bgra(mix(sr, dr), mix(sg, dg), mix(sb, db), oa);
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        '+' => [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100,
        ],
        ':' => [
            0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000,
        ],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        ' ' => [0; 7],
        _ => [
            0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_samples_every_nth_frame() {
        let mut s = StripCollector::new(2).with_style(4, Color::BLACK);
        let f1 = Pixels::from_raw(2, 2, vec![pack_bgra(255, 0, 0, 255); 4]);
        let f2 = Pixels::from_raw(2, 2, vec![pack_bgra(0, 255, 0, 255); 4]);
        let f3 = Pixels::from_raw(2, 2, vec![pack_bgra(0, 0, 255, 255); 4]);
        s.push(&f1);
        s.push(&f2);
        s.push(&f3);
        assert_eq!(s.len(), 2);
        let out = s.build();
        assert_eq!((out.width, out.height), (8, 2)); // 2 + 4 gap + 2
        assert_eq!(out.rgba_at(0, 0), [255, 0, 0, 255]);
        assert_eq!(out.rgba_at(6, 0), [0, 0, 255, 255]);
    }

    #[test]
    fn overlays_draw_visible_pixels() {
        let base = Pixels::from_raw(120, 60, vec![pack_bgra(255, 255, 255, 255); 120 * 60]);
        let overlaid = apply_overlays(
            &base,
            None,
            Point::new(10.0, 10.0),
            Some("CTRL+S"),
            1.0,
            true,
            true,
        );
        assert_ne!(overlaid, base);
        assert_ne!(overlaid.rgba_at(10, 10), [0, 0, 0, 0]);
        // Bottom-right corner should hold part of the dark key badge.
        assert_ne!(overlaid.rgba_at(100, 44), [255, 255, 255, 255]);
    }
}
