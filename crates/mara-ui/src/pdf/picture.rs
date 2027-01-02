//! Pictures in the file: pixels without loss, or the bytes of a JPEG file as they are.

use super::Error;
use super::file::{File, Ref};
use crate::export;
use mara_scene::Image;
use mara_types::Affine;

/// A picture in the file, drawn into the unit square from the bottom left corner up.
#[derive(Clone, Copy)]
pub(super) struct Placed {
    pub id: Ref,
    /// From the unit square of the file to one with y down, as a screen has it.
    pub turn: Affine,
}

/// The unit square of the file has y up.
const UPRIGHT: Affine = Affine::new(1.0, 0.0, 0.0, -1.0, 0.0, 1.0);

/// Writes the pixels of an image, with its transparency as a second picture.
pub(super) fn pixels(file: &mut File<'_>, image: &Image, smooth: bool) -> Result<Placed, Error> {
    let straight = export::rgba8(image).map_err(Error::Picture)?;
    let (pixels, _) = straight.as_chunks::<4>();
    let smooth = if smooth { "/Interpolate true" } else { "" };
    let (width, height) = image.size;
    let mut mask = String::new();
    if !image.opaque && pixels.iter().any(|p| p[3] != 255) {
        let alpha: Vec<u8> = pixels.iter().map(|p| p[3]).collect();
        let id = file.reserve();
        let entries = entries(width, height, "/DeviceGray") + smooth;
        compressed(file, id, &entries, image.size, &alpha, 1)?;
        mask = format!("/SMask {id}");
    }
    let color: Vec<u8> = pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let id = file.reserve();
    let entries = entries(width, height, "/DeviceRGB") + smooth + &mask;
    compressed(file, id, &entries, image.size, &color, 3)?;
    Ok(Placed { id, turn: UPRIGHT })
}

fn entries(width: u32, height: u32, space: &str) -> String {
    format!(
        "/Type/XObject/Subtype/Image/Width {width}/Height {height}/BitsPerComponent 8/ColorSpace{space}"
    )
}

/// The compressed rows of a PNG file are also what a PDF file can hold.
fn compressed(
    file: &mut File<'_>,
    id: Ref,
    entries: &str,
    (width, height): (u32, u32),
    data: &[u8],
    channels: usize,
) -> Result<(), Error> {
    let failed = |error| Error::Picture(export::Error::Png(error));
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(if channels == 1 {
        png::ColorType::Grayscale
    } else {
        png::ColorType::Rgb
    });
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(data).map_err(failed)?;
    writer.finish().map_err(failed)?;
    let mut rows = Vec::with_capacity(bytes.len());
    // After the signature: length, name, data and checksum of each part.
    let mut rest = bytes.get(8..).unwrap_or_default();
    while let Some((head, tail)) = rest.split_first_chunk::<8>() {
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let Some(data) = tail.get(..length) else {
            break;
        };
        if &head[4..] == b"IDAT" {
            rows.extend_from_slice(data);
        }
        rest = tail.get(length + 4..).unwrap_or_default();
    }
    let entries = format!(
        "{entries}/Filter/FlateDecode/DecodeParms<</Predictor 15/Colors {channels}/Columns {width}>>"
    );
    file.raw_stream(id, &entries, &rows)
}

/// What the start of a JPEG file says about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Jpeg {
    size: (u32, u32),
    gray: bool,
    /// 1 to 8, as cameras note how they were held.
    orientation: u16,
}

impl Jpeg {
    /// Reads the header of a JPEG file that a PDF file can hold unchanged and that shows the
    /// same colors there: 8 bits, gray or with three channels.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(&[0xFF, 0xD8])?;
        let mut orientation = 1;
        loop {
            // Parts may be preceded by any number of fill bytes.
            while let [0xFF, 0xFF, ..] = rest {
                rest = &rest[1..];
            }
            let (&[0xFF, marker, high, low], _) = rest.split_first_chunk::<4>()? else {
                return None;
            };
            let length = usize::from(u16::from_be_bytes([high, low]));
            let part = rest.get(4..2 + length)?;
            match marker {
                // Baseline, extended and progressive frames.
                0xC0..=0xC2 => {
                    let &[8, h1, h2, w1, w2, channels, ..] = part else {
                        return None;
                    };
                    let size = |a, b| u32::from(u16::from_be_bytes([a, b]));
                    let size = (size(w1, w2), size(h1, h2));
                    let known = matches!(channels, 1 | 3) && size.0 > 0 && size.1 > 0;
                    return known.then_some(Self {
                        size,
                        gray: channels == 1,
                        orientation,
                    });
                }
                0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xD9 | 0xDA => return None,
                0xE1 => {
                    if let Some(tiff) = part.strip_prefix(b"Exif\0\0") {
                        orientation = tiff_orientation(tiff).unwrap_or(1);
                    }
                }
                _ => {}
            }
            rest = rest.get(2 + length..)?;
        }
    }

    /// The size as it is meant to be seen.
    pub fn shown_size(&self) -> (u32, u32) {
        match self.orientation {
            5..=8 => (self.size.1, self.size.0),
            _ => self.size,
        }
    }

    /// From the stored picture to the shown one, both in the unit square with y down.
    fn turn(&self) -> Affine {
        let [a, b, c, d, e, f] = match self.orientation {
            2 => [-1, 0, 0, 1, 1, 0],
            3 => [-1, 0, 0, -1, 1, 1],
            4 => [1, 0, 0, -1, 0, 1],
            5 => [0, 1, 1, 0, 0, 0],
            6 => [0, 1, -1, 0, 1, 0],
            7 => [0, -1, -1, 0, 1, 1],
            8 => [0, -1, 1, 0, 0, 1],
            _ => [1, 0, 0, 1, 0, 0],
        }
        .map(|v| v as f32);
        Affine::new(a, b, c, d, e, f)
    }

    pub fn write(&self, file: &mut File<'_>, bytes: &[u8]) -> Result<Placed, Error> {
        let space = if self.gray {
            "/DeviceGray"
        } else {
            "/DeviceRGB"
        };
        let entries = format!(
            "{}/Interpolate true/Filter/DCTDecode",
            entries(self.size.0, self.size.1, space)
        );
        let id = file.reserve();
        file.raw_stream(id, &entries, bytes)?;
        Ok(Placed {
            id,
            turn: self.turn() * UPRIGHT,
        })
    }
}

/// Finds the orientation in the notes of a camera, which are laid out as a TIFF file.
fn tiff_orientation(tiff: &[u8]) -> Option<u16> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let b = tiff.get(at..at.checked_add(2)?)?.first_chunk::<2>()?;
        Some(if little {
            u16::from_le_bytes(*b)
        } else {
            u16::from_be_bytes(*b)
        })
    };
    let long = |at: usize| {
        let b = tiff.get(at..at.checked_add(4)?)?.first_chunk::<4>()?;
        Some(if little {
            u32::from_le_bytes(*b)
        } else {
            u32::from_be_bytes(*b)
        })
    };
    let list = long(4)? as usize;
    let count = usize::from(short(list)?);
    (0..count)
        .map(|n| list + 2 + n * 12)
        .find(|&entry| short(entry) == Some(0x0112))
        .and_then(|entry| short(entry + 8))
        .filter(|o| (1..=8).contains(o))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::Point;

    fn jpeg(orientation: Option<u16>, channels: u8) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        if let Some(o) = orientation {
            let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
            exif.extend(o.to_be_bytes());
            exif.extend([0, 0]);
            out.extend([0xFF, 0xE1]);
            out.extend((exif.len() as u16 + 2).to_be_bytes());
            out.extend(exif);
        }
        out.extend([
            0xFF,
            0xC0,
            0,
            11 + 3 * (channels - 1),
            8,
            0,
            20,
            0,
            30,
            channels,
        ]);
        out.extend(vec![0; usize::from(channels) * 3]);
        out
    }

    #[test]
    fn headers_tell_size_channels_and_orientation() {
        let plain = Jpeg::read(&jpeg(None, 3)).expect("color");
        assert_eq!((plain.shown_size(), plain.gray), ((30, 20), false));
        let turned = Jpeg::read(&jpeg(Some(6), 1)).expect("gray");
        assert_eq!((turned.shown_size(), turned.gray), ((20, 30), true));
        assert_eq!(Jpeg::read(&jpeg(None, 4)), None);
        let whole = jpeg(Some(8), 3);
        for end in 0..whole.len() - 10 {
            assert_eq!(Jpeg::read(&whole[..end]), None, "{end}");
        }
    }

    #[test]
    fn a_turned_picture_has_its_first_corner_where_it_belongs() {
        // Where the top left and the top right corner of the stored picture are shown.
        let corners = [
            [(0, 0), (1, 0)],
            [(1, 0), (0, 0)],
            [(1, 1), (0, 1)],
            [(0, 1), (1, 1)],
            [(0, 0), (0, 1)],
            [(1, 0), (1, 1)],
            [(1, 1), (1, 0)],
            [(0, 1), (0, 0)],
        ];
        for (n, corners) in corners.into_iter().enumerate() {
            let jpeg = Jpeg {
                size: (3, 2),
                gray: false,
                orientation: n as u16 + 1,
            };
            for (from, to) in [(0.0, 0.0), (1.0, 0.0)].into_iter().zip(corners) {
                let shown = jpeg.turn().transform_point(Point::new(from.0, from.1));
                assert_eq!((shown.x as i32, shown.y as i32), to, "{n}");
            }
        }
    }
}
