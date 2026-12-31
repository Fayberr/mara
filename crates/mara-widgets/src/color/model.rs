//! The picker's own view of a color: hue, saturation and brightness, which
//! keep what red, green and blue forget in gray and black.

use mara_types::Color;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Hsv {
    /// Degrees, 0 to 360.
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl Hsv {
    /// Reads `color`, keeping the hue of `before` where it has none and its
    /// saturation where black has none either.
    pub fn from(color: Color, before: Hsv) -> Hsv {
        let [r, g, b] = [color.r, color.g, color.b].map(unit);
        let v = r.max(g).max(b);
        let span = v - r.min(g).min(b);
        if v <= 0.0 {
            return Hsv { v: 0.0, ..before };
        }
        if span <= 0.0 {
            return Hsv {
                h: before.h,
                s: 0.0,
                v,
            };
        }
        let h = 60.0
            * if v == r {
                ((g - b) / span).rem_euclid(6.0)
            } else if v == g {
                (b - r) / span + 2.0
            } else {
                (r - g) / span + 4.0
            };
        // Red is at both ends of the slider; stay at the end it was at.
        let h = if h == 0.0 && before.h >= 359.5 {
            360.0
        } else {
            h
        };
        Hsv { h, s: span / v, v }
    }

    pub fn color(self, alpha: f32) -> Color {
        let channel = |n: f32| {
            let k = (n + self.h / 60.0).rem_euclid(6.0);
            self.v - self.v * self.s * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        Color::new(channel(5.0), channel(3.0), channel(1.0), alpha)
    }

    /// The hue alone, as bright and full as it gets.
    pub fn pure(self) -> Color {
        Hsv {
            h: self.h,
            s: 1.0,
            v: 1.0,
        }
        .color(1.0)
    }
}

pub(super) fn byte(channel: f32) -> u8 {
    (unit(channel) * 255.0).round() as u8
}

/// `#RRGGBB`, with two more digits where the color lets something through.
pub(super) fn hex(color: Color, alpha: bool) -> String {
    let [r, g, b, a] = [color.r, color.g, color.b, color.a].map(byte);
    if alpha && a < 255 {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}

/// Reads 3, 4, 6 or 8 hex digits, with or without `#`. Without digits for
/// alpha, or where alpha is not edited, `alpha` stays.
pub(super) fn read_hex(text: &str, alpha: f32, edits_alpha: bool) -> Option<Color> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    let color = Color::parse(&format!("#{digits}"))?;
    let own = edits_alpha && matches!(digits.len(), 4 | 8);
    Some(if own { color } else { color.with_alpha(alpha) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(color: Color) -> Hsv {
        Hsv::from(color, Hsv::default())
    }

    #[test]
    fn every_eight_bit_color_of_a_sample_survives_the_way_there_and_back() {
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let color = Color::rgb8(r, g, b);
                    let back = read(color).color(1.0);
                    assert_eq!([back.r, back.g, back.b].map(byte), [r, g, b]);
                }
            }
        }
    }

    #[test]
    fn gray_keeps_the_hue_and_black_the_saturation_too() {
        let blue = read(Color::hex(0x3465d9));
        let gray = Hsv::from(Color::hex(0x808080), blue);
        assert_eq!((gray.h, gray.s), (blue.h, 0.0));
        let black = Hsv::from(Color::BLACK, blue);
        assert_eq!((black.h, black.s, black.v), (blue.h, blue.s, 0.0));
        let red = Hsv::from(Color::hex(0xff0000), Hsv { h: 360.0, ..blue });
        assert_eq!(red.h, 360.0);
    }

    #[test]
    fn hex_is_written_and_read() {
        let half = Color::hex(0x3465d9).with_alpha(128.0 / 255.0);
        assert_eq!(hex(half, true), "#3465D980");
        assert_eq!(hex(half, false), "#3465D9");
        assert_eq!(read_hex("3465d980", 1.0, true), Some(half));
        assert_eq!(
            read_hex("#3465d9", 0.5, true),
            Some(Color::hex(0x3465d9).with_alpha(0.5))
        );
        assert_eq!(
            read_hex("#f00f", 0.5, false),
            Some(Color::hex(0xff0000).with_alpha(0.5))
        );
        for wrong in ["", "#", "12", "12345", "#gg0000", "##000000", "#1234567"] {
            assert_eq!(read_hex(wrong, 1.0, true), None, "{wrong}");
        }
    }
}
