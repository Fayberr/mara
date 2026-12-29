//! Straight-alpha RGBA icon data for tray icons and taskbar overlays.

use mara_types::Color;

/// Uncompressed straight-alpha RGBA8 pixels in row-major top-down order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaIcon {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, `[r, g, b, a]` per pixel.
    pub rgba: Vec<u8>,
}

impl RgbaIcon {
    /// Creates an icon if `rgba.len() == width * height * 4`.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        (rgba.len() == expected).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    /// Creates a rounded-square solid icon with the given color.
    pub fn solid(size: u32, color: Color) -> Self {
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        let r = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        let a = (color.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        let rad = (size as f32 * 0.22).max(1.0);
        let max_c = size as f32 - rad;
        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let dx = if fx < rad {
                    rad - fx
                } else if fx > max_c {
                    fx - max_c
                } else {
                    0.0
                };
                let dy = if fy < rad {
                    rad - fy
                } else if fy > max_c {
                    fy - max_c
                } else {
                    0.0
                };
                if dx * dx + dy * dy <= rad * rad {
                    let i = ((y * size + x) * 4) as usize;
                    rgba[i] = r;
                    rgba[i + 1] = g;
                    rgba[i + 2] = b;
                    rgba[i + 3] = a;
                }
            }
        }
        Self {
            width: size,
            height: size,
            rgba,
        }
    }

    /// Draws a small circular notification dot in the top-right corner.
    pub fn with_dot(&self, color: Color) -> Self {
        let mut out = self.clone();
        if out.width == 0 || out.height == 0 {
            return out;
        }
        let radius = ((out.width.min(out.height) as f32) * 0.26).max(2.0);
        let cx = out.width as f32 - radius - 0.5;
        let cy = radius + 0.5;
        let sr = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let sg = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let sb = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        for y in 0..out.height {
            for x in 0..out.width {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                if dx * dx + dy * dy <= radius * radius {
                    let i = ((y * out.width + x) * 4) as usize;
                    out.rgba[i] = sr;
                    out.rgba[i + 1] = sg;
                    out.rgba[i + 2] = sb;
                    out.rgba[i + 3] = 255;
                }
            }
        }
        out
    }

    /// Converts RGBA8 row-major pixels to ARGB32 big-endian bytes as used by
    /// `org.kde.StatusNotifierItem` `IconPixmap`.
    #[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
    pub(crate) fn to_argb_be(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.rgba.len());
        for px in self.rgba.as_chunks::<4>().0 {
            out.push(px[3]);
            out.push(px[0]);
            out.push(px[1]);
            out.push(px[2]);
        }
        out
    }

    /// Generates a small 16x16 badge icon suitable for a taskbar overlay.
    pub fn badge_circle(size: u32, count: u32, bg: Color) -> Self {
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        let half = size as f32 * 0.5;
        let rad = half - 0.5;
        let br = (bg.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let bgc = (bg.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let bb = (bg.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - half;
                let dy = y as f32 + 0.5 - half;
                if dx * dx + dy * dy <= rad * rad {
                    let i = ((y * size + x) * 4) as usize;
                    rgba[i] = br;
                    rgba[i + 1] = bgc;
                    rgba[i + 2] = bb;
                    rgba[i + 3] = 255;
                }
            }
        }
        let mut icon = Self {
            width: size,
            height: size,
            rgba,
        };
        if size >= 12 {
            // Simple 3x5 bitmap glyphs for 1..=9 or '+' for 10+.
            let pattern: &[u8] = match count {
                0 => &[0; 5],
                1 => &[0b010, 0b110, 0b010, 0b010, 0b111],
                2 => &[0b111, 0b001, 0b111, 0b100, 0b111],
                3 => &[0b111, 0b001, 0b111, 0b001, 0b111],
                4 => &[0b101, 0b101, 0b111, 0b001, 0b001],
                5 => &[0b111, 0b100, 0b111, 0b001, 0b111],
                6 => &[0b111, 0b100, 0b111, 0b101, 0b111],
                7 => &[0b111, 0b001, 0b001, 0b010, 0b010],
                8 => &[0b111, 0b101, 0b111, 0b101, 0b111],
                9 => &[0b111, 0b101, 0b111, 0b001, 0b111],
                _ => &[0b010, 0b010, 0b111, 0b010, 0b010],
            };
            let scale = (size / 8).max(1);
            let gw = 3 * scale;
            let gh = 5 * scale;
            let ox = (size - gw) / 2;
            let oy = (size - gh) / 2;
            for (row, bits) in pattern.iter().enumerate() {
                for col in 0..3u32 {
                    if (bits >> (2 - col)) & 1 == 1 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                let px = ox + col * scale + sx;
                                let py = oy + row as u32 * scale + sy;
                                let i = ((py * size + px) * 4) as usize;
                                icon.rgba[i] = 255;
                                icon.rgba[i + 1] = 255;
                                icon.rgba[i + 2] = 255;
                                icon.rgba[i + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
        icon
    }
}
