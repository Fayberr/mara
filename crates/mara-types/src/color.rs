/// A straight-alpha color with sRGB-encoded channels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba8(0, 0, 0, 0);
    pub const BLACK: Self = Self::rgb8(0, 0, 0);
    pub const WHITE: Self = Self::rgb8(255, 255, 255);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::rgba8(r, g, b, 255)
    }

    pub const fn rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::new(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        )
    }

    /// Creates an opaque color from 0xRRGGBB.
    pub const fn hex(rgb: u32) -> Self {
        Self::rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// Parses CSS hexadecimal colors with 3, 4, 6 or 8 digits.
    pub fn parse(hex: &str) -> Option<Self> {
        fn digit(byte: u8) -> Option<u8> {
            match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                b'A'..=b'F' => Some(byte - b'A' + 10),
                _ => None,
            }
        }

        let bytes = hex.strip_prefix('#')?.as_bytes();
        match *bytes {
            [r, g, b] => Some(Self::rgba8(
                digit(r)? * 17,
                digit(g)? * 17,
                digit(b)? * 17,
                255,
            )),
            [r, g, b, a] => Some(Self::rgba8(
                digit(r)? * 17,
                digit(g)? * 17,
                digit(b)? * 17,
                digit(a)? * 17,
            )),
            [r0, r1, g0, g1, b0, b1] => Some(Self::rgba8(
                digit(r0)? * 16 + digit(r1)?,
                digit(g0)? * 16 + digit(g1)?,
                digit(b0)? * 16 + digit(b1)?,
                255,
            )),
            [r0, r1, g0, g1, b0, b1, a0, a1] => Some(Self::rgba8(
                digit(r0)? * 16 + digit(r1)?,
                digit(g0)? * 16 + digit(g1)?,
                digit(b0)? * 16 + digit(b1)?,
                digit(a0)? * 16 + digit(a1)?,
            )),
            _ => None,
        }
    }

    /// Converts OKLCH to sRGB. Lightness is in 0..=1 and hue is in degrees.
    /// Extended sRGB channels are preserved until conversion to integer pixels.
    pub fn oklch(lightness: f32, chroma: f32, hue: f32) -> Self {
        let (sin, cos) = f64::from(hue).to_radians().sin_cos();
        let (l, a, b) = (
            f64::from(lightness),
            f64::from(chroma) * cos,
            f64::from(chroma) * sin,
        );
        let ll = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let mm = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let ss = (l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
        Self::new(
            to_srgb(4.0767416621 * ll - 3.3077115913 * mm + 0.2309699292 * ss),
            to_srgb(-1.2684380046 * ll + 2.6097574011 * mm - 0.3413193965 * ss),
            to_srgb(-0.0041960863 * ll - 0.7034186147 * mm + 1.7076147010 * ss),
            1.0,
        )
    }

    /// Returns (lightness, chroma, hue in degrees); alpha is available separately.
    pub fn to_oklch(self) -> (f32, f32, f32) {
        let [r, g, b] = [self.r, self.g, self.b].map(to_linear);
        let ll = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let mm = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let ss = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        let l = 0.2104542553 * ll + 0.7936177850 * mm - 0.0040720468 * ss;
        let a = 1.9779984951 * ll - 2.4285922050 * mm + 0.4505937099 * ss;
        let b = 0.0259040371 * ll + 0.7827717662 * mm - 0.8086757660 * ss;
        let chroma = a.hypot(b);
        if chroma < 0.000001 {
            (l as f32, 0.0, 0.0)
        } else {
            (
                l as f32,
                chroma as f32,
                b.atan2(a).to_degrees().rem_euclid(360.0) as f32,
            )
        }
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Interpolates in premultiplied sRGB and returns straight alpha.
    pub fn mix(self, other: Self, t: f32) -> Self {
        let (left, right, alpha) = self.mix_weights(other, t);
        if alpha == 0.0 {
            return Self::TRANSPARENT;
        }
        Self::new(
            self.r * left + other.r * right,
            self.g * left + other.g * right,
            self.b * left + other.b * right,
            alpha,
        )
    }

    /// Interpolates premultiplied lightness and chroma, with the shorter hue arc.
    pub fn mix_oklch(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 {
            return self;
        }
        if t == 1.0 {
            return other;
        }
        let (left, right, alpha) = self.mix_weights(other, t);
        if alpha == 0.0 {
            return Self::TRANSPARENT;
        }
        let (l0, c0, mut h0) = self.to_oklch();
        let (l1, c1, mut h1) = other.to_oklch();
        if c0 == 0.0 || left == 0.0 {
            h0 = h1;
        }
        if c1 == 0.0 || right == 0.0 {
            h1 = h0;
        }
        let delta = (h1 - h0 + 180.0).rem_euclid(360.0) - 180.0;
        Self::oklch(
            l0 * left + l1 * right,
            c0 * left + c1 * right,
            h0 + delta * t,
        )
        .with_alpha(alpha)
    }

    fn mix_weights(self, other: Self, t: f32) -> (f32, f32, f32) {
        let t = t.clamp(0.0, 1.0);
        let a = self.a * (1.0 - t);
        let b = other.a * t;
        let sum = a + b;
        if sum == 0.0 {
            (0.0, 0.0, 0.0)
        } else {
            (a / sum, b / sum, sum)
        }
    }

    /// Relative sRGB luminance in linear light.
    pub fn luminance(self) -> f32 {
        (0.2126 * to_linear(self.r) + 0.7152 * to_linear(self.g) + 0.0722 * to_linear(self.b))
            as f32
    }

    /// Packs premultiplied BGRA8, represented numerically as 0xAARRGGBB.
    pub fn to_premul_bgra8(self) -> u32 {
        fn byte(value: f32) -> u32 {
            (value * 255.0).round() as u32
        }
        let a = self.a.clamp(0.0, 1.0);
        (byte(a) << 24)
            | (byte(self.r.clamp(0.0, 1.0) * a) << 16)
            | (byte(self.g.clamp(0.0, 1.0) * a) << 8)
            | byte(self.b.clamp(0.0, 1.0) * a)
    }
}

fn to_linear(channel: f32) -> f64 {
    let channel = f64::from(channel);
    let absolute = channel.abs();
    if absolute <= 0.04045 {
        channel / 12.92
    } else {
        ((absolute + 0.055) / 1.055).powf(2.4).copysign(channel)
    }
}

fn to_srgb(channel: f64) -> f32 {
    let absolute = channel.abs();
    if absolute <= 0.0031308 {
        (channel * 12.92) as f32
    } else {
        (1.055 * absolute.powf(1.0 / 2.4) - 0.055).copysign(channel) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_hex_and_bgra_encoding() {
        assert_eq!(Color::parse("#aB3"), Some(Color::hex(0xaabb33)));
        assert_eq!(Color::parse("#f008"), Some(Color::rgba8(255, 0, 0, 136)));
        assert_eq!(Color::parse("#1020fF"), Some(Color::hex(0x1020ff)));
        assert_eq!(
            Color::parse("#FF400080").map(Color::to_premul_bgra8),
            Some(0x80802000)
        );
        for invalid in ["fff", "#éé", "#12", "#12g4", "#1234567", "#123456789"] {
            assert_eq!(Color::parse(invalid), None);
        }
    }

    #[test]
    fn oklch_round_trips_hex_and_extended_colors() {
        for rgb in [0x000000, 0xffffff, 0xff0000, 0x00ff00, 0x0020ff, 0x8e926f] {
            let color = Color::hex(rgb);
            let (l, c, h) = color.to_oklch();
            assert_eq!(Color::oklch(l, c, h).to_premul_bgra8(), 0xff000000 | rgb);
        }
        let (l, c, h) = Color::oklch(0.65, 0.4, 344.0).to_oklch();
        assert!((l - 0.65).abs() < 0.00001);
        assert!((c - 0.4).abs() < 0.00001);
        assert!((h - 344.0).abs() < 0.0001);
    }

    #[test]
    fn mixing_uses_premultiplied_channels_and_short_hue_arc() {
        assert_eq!(
            Color::hex(0xff0000).mix(Color::hex(0x0000ff).with_alpha(0.0), 0.5),
            Color::hex(0xff0000).with_alpha(0.5)
        );
        let (_, _, h) = Color::oklch(0.7, 0.1, 350.0)
            .mix_oklch(Color::oklch(0.7, 0.1, 10.0), 0.5)
            .to_oklch();
        assert!(h.min(360.0 - h) < 0.001);
    }
}
