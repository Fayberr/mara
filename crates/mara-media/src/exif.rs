/// EXIF orientation values (TIFF tag `0x0112`, values 1..=8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Orientation {
    #[default]
    Normal = 1,
    FlipHorizontal = 2,
    Rotate180 = 3,
    FlipVertical = 4,
    Transpose = 5,
    Rotate90 = 6,
    Transverse = 7,
    Rotate270 = 8,
}

impl Orientation {
    /// Converts a raw TIFF orientation integer. Out-of-range values return `None`.
    pub const fn from_u16(value: u16) -> Option<Self> {
        match value {
            1 => Some(Self::Normal),
            2 => Some(Self::FlipHorizontal),
            3 => Some(Self::Rotate180),
            4 => Some(Self::FlipVertical),
            5 => Some(Self::Transpose),
            6 => Some(Self::Rotate90),
            7 => Some(Self::Transverse),
            8 => Some(Self::Rotate270),
            _ => None,
        }
    }

    /// Whether this orientation swaps image width and height.
    pub const fn swaps_dimensions(self) -> bool {
        matches!(
            self,
            Self::Transpose | Self::Rotate90 | Self::Transverse | Self::Rotate270
        )
    }

    /// Parses orientation from an EXIF payload (with or without a leading `Exif\0\0` header).
    /// Returns [`Orientation::Normal`] on any malformed or missing tag.
    pub fn from_exif(data: &[u8]) -> Self {
        let tiff = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
        parse_tiff_orientation(tiff).unwrap_or(Self::Normal)
    }

    /// Applies this orientation transform to a tightly packed top-down pixel buffer.
    pub fn apply(self, pixels: Vec<u32>, width: u32, height: u32) -> (Vec<u32>, u32, u32) {
        if self == Self::Normal || width == 0 || height == 0 {
            return (pixels, width, height);
        }
        let w = width as usize;
        let h = height as usize;
        let expected = match w.checked_mul(h) {
            Some(n) if n == pixels.len() => n,
            _ => return (pixels, width, height),
        };
        let (dst_w, dst_h) = if self.swaps_dimensions() {
            (height, width)
        } else {
            (width, height)
        };
        let dw = dst_w as usize;
        let mut out = vec![0u32; expected];
        for y in 0..h {
            let src_row = y * w;
            for x in 0..w {
                let (dx, dy) = match self {
                    Self::Normal => (x, y),
                    Self::FlipHorizontal => (w - 1 - x, y),
                    Self::Rotate180 => (w - 1 - x, h - 1 - y),
                    Self::FlipVertical => (x, h - 1 - y),
                    Self::Transpose => (y, x),
                    Self::Rotate90 => (h - 1 - y, x),
                    Self::Transverse => (h - 1 - y, w - 1 - x),
                    Self::Rotate270 => (y, w - 1 - x),
                };
                out[dy * dw + dx] = pixels[src_row + x];
            }
        }
        (out, dst_w, dst_h)
    }
}

fn parse_tiff_orientation(tiff: &[u8]) -> Option<Orientation> {
    if tiff.len() < 8 {
        return None;
    }
    let little_endian = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let read_u16 = |offset: usize| -> Option<u16> {
        let bytes = tiff.get(offset..offset + 2)?;
        let arr = [bytes[0], bytes[1]];
        Some(if little_endian {
            u16::from_le_bytes(arr)
        } else {
            u16::from_be_bytes(arr)
        })
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let bytes = tiff.get(offset..offset + 4)?;
        let arr = [bytes[0], bytes[1], bytes[2], bytes[3]];
        Some(if little_endian {
            u32::from_le_bytes(arr)
        } else {
            u32::from_be_bytes(arr)
        })
    };

    if read_u16(2)? != 0x002A {
        return None;
    }
    let ifd_offset = usize::try_from(read_u32(4)?).ok()?;
    let entry_count = usize::from(read_u16(ifd_offset)?).min(512);
    let entries_start = ifd_offset.checked_add(2)?;

    for i in 0..entry_count {
        let entry = entries_start.checked_add(i.checked_mul(12)?)?;
        let tag = read_u16(entry)?;
        if tag == 0x0112 {
            let field_type = read_u16(entry + 2)?;
            let count = read_u32(entry + 4)?;
            // TIFF SHORT = 3, count = 1. Value lives in the first two bytes of value/offset field.
            if field_type == 3 && count == 1 {
                let value = read_u16(entry + 8)?;
                return Orientation::from_u16(value);
            }
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_exif(little_endian: bool, with_prefix: bool, orientation: u16) -> Vec<u8> {
        let mut buf = Vec::new();
        if with_prefix {
            buf.extend_from_slice(b"Exif\0\0");
        }
        let u16_b = |v: u16| {
            if little_endian {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let u32_b = |v: u32| {
            if little_endian {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        buf.extend_from_slice(if little_endian { b"II" } else { b"MM" });
        buf.extend_from_slice(&u16_b(0x002A));
        buf.extend_from_slice(&u32_b(8));
        buf.extend_from_slice(&u16_b(2)); // 2 IFD entries
        // Dummy tag before orientation.
        buf.extend_from_slice(&u16_b(0x010F));
        buf.extend_from_slice(&u16_b(2));
        buf.extend_from_slice(&u32_b(1));
        buf.extend_from_slice(&u32_b(0));
        // Orientation tag 0x0112.
        buf.extend_from_slice(&u16_b(0x0112));
        buf.extend_from_slice(&u16_b(3));
        buf.extend_from_slice(&u32_b(1));
        buf.extend_from_slice(&u16_b(orientation));
        buf.extend_from_slice(&[0, 0]);
        buf
    }

    #[test]
    fn parses_exif_orientation_le_and_be() {
        for v in 1u16..=8 {
            let le = make_exif(true, true, v);
            let be = make_exif(false, false, v);
            assert_eq!(
                Orientation::from_exif(&le),
                Orientation::from_u16(v).unwrap()
            );
            assert_eq!(
                Orientation::from_exif(&be),
                Orientation::from_u16(v).unwrap()
            );
        }
        assert_eq!(Orientation::from_exif(&[]), Orientation::Normal);
        assert_eq!(
            Orientation::from_exif(&make_exif(true, true, 99)),
            Orientation::Normal
        );
        assert_eq!(
            Orientation::from_exif(b"Exif\0\0II*\0\xFF\xFF\xFF\xFF"),
            Orientation::Normal
        );
    }

    #[test]
    fn applies_all_eight_orientations_correctly() {
        // 3x2 grid:
        // [1, 2, 3]
        // [4, 5, 6]
        let src = vec![1, 2, 3, 4, 5, 6];
        assert_eq!(
            Orientation::Normal.apply(src.clone(), 3, 2),
            (vec![1, 2, 3, 4, 5, 6], 3, 2)
        );
        assert_eq!(
            Orientation::FlipHorizontal.apply(src.clone(), 3, 2),
            (vec![3, 2, 1, 6, 5, 4], 3, 2)
        );
        assert_eq!(
            Orientation::Rotate180.apply(src.clone(), 3, 2),
            (vec![6, 5, 4, 3, 2, 1], 3, 2)
        );
        assert_eq!(
            Orientation::FlipVertical.apply(src.clone(), 3, 2),
            (vec![4, 5, 6, 1, 2, 3], 3, 2)
        );
        assert_eq!(
            Orientation::Transpose.apply(src.clone(), 3, 2),
            (vec![1, 4, 2, 5, 3, 6], 2, 3)
        );
        assert_eq!(
            Orientation::Rotate90.apply(src.clone(), 3, 2),
            (vec![4, 1, 5, 2, 6, 3], 2, 3)
        );
        assert_eq!(
            Orientation::Transverse.apply(src.clone(), 3, 2),
            (vec![6, 3, 5, 2, 4, 1], 2, 3)
        );
        assert_eq!(
            Orientation::Rotate270.apply(src, 3, 2),
            (vec![3, 6, 2, 5, 1, 4], 2, 3)
        );
    }
}
