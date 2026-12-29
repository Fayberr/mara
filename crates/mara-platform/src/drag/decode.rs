//! Pixels out of what another program drags in. Every byte and every number
//! here comes from that program.

use mara_types::ClipboardImage;
use std::sync::Arc;

/// Widest and tallest picture taken from a drag.
const MAX_SIDE: u32 = 16_384;
/// Most pixels taken from a drag: 256 MB of them.
const MAX_PIXELS: u64 = 64 * 1024 * 1024;

/// Whether a picture of this size is one to make room for. The sizes are
/// claims of the sender, so this comes before any allocation.
fn fits(width: u32, height: u32) -> bool {
    width <= MAX_SIDE && height <= MAX_SIDE && u64::from(width) * u64::from(height) <= MAX_PIXELS
}

/// A dragged `PNG` as straight-alpha RGBA8, whatever layout it is stored in.
pub(super) fn decode_png(bytes: &[u8]) -> Option<ClipboardImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    // Palettes and small depths expand, sixteen bits narrow to eight.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = reader.info().size();
    if !fits(width, height) {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let src = buf.get(..info.buffer_size())?;
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => src.to_vec(),
        png::ColorType::Rgb => src
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => src
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[v, a]| [v, v, v, a])
            .collect(),
        png::ColorType::Grayscale => src.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some(ClipboardImage {
        width: info.width,
        height: info.height,
        rgba: Arc::from(rgba),
    })
}

/// A dragged 32-bit `CF_DIB` as straight-alpha RGBA8.
pub(super) fn decode_dib(bytes: &[u8]) -> Option<ClipboardImage> {
    /// `BITMAPINFOHEADER`, the shortest header with these fields.
    const INFO_HEADER: usize = 40;
    /// `compression` saying that three channel masks describe the pixels.
    const BI_BITFIELDS: u32 = 3;
    if bytes.len() < INFO_HEADER {
        return None;
    }
    let header_len = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let width = i32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let height = i32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let bpp = u16::from_le_bytes(bytes[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
    if width <= 0 || height == 0 || bpp != 32 || header_len < INFO_HEADER {
        return None;
    }
    if !fits(width.unsigned_abs(), height.unsigned_abs()) {
        return None;
    }
    let top_down = height < 0;
    let h = height.unsigned_abs() as usize;
    let w = width as usize;
    // Longer headers hold the masks themselves, the short one is followed by
    // them.
    let masks = if compression == BI_BITFIELDS && header_len == INFO_HEADER {
        12
    } else {
        0
    };
    let start = header_len.checked_add(masks)?;
    let pixels = bytes.get(start..start.checked_add(w.checked_mul(h)?.checked_mul(4)?)?)?;
    let mut rgba = Vec::with_capacity(pixels.len());
    for row_idx in 0..h {
        let src_row = if top_down { row_idx } else { h - 1 - row_idx };
        let row = &pixels[src_row * w * 4..(src_row + 1) * w * 4];
        for px in row.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    // Without masks the fourth byte is officially unused, and many programs
    // leave it zero, which would make the whole picture invisible.
    if rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    Some(ClipboardImage {
        width: width.unsigned_abs(),
        height: height.unsigned_abs(),
        rgba: Arc::from(rgba),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crc(bytes: &[u8]) -> u32 {
        let mut c = !0u32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
        }
        !c
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let sum = crc(&out[start..]);
        out.extend_from_slice(&sum.to_be_bytes());
    }

    /// A few dozen bytes which claim to be a picture of this size.
    fn png_claiming(width: u32, height: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &header);
        chunk(&mut out, b"IDAT", &[0x78, 0x9c]);
        chunk(&mut out, b"IEND", &[]);
        out
    }

    fn png_of(color: png::ColorType, depth: png::BitDepth, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 2, 1);
        encoder.set_color(color);
        encoder.set_depth(depth);
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(data).expect("pixels");
        writer.finish().expect("end");
        out
    }

    fn pixels(image: Option<ClipboardImage>) -> Vec<u8> {
        image.expect("an image").rgba.to_vec()
    }

    #[test]
    fn a_small_png_claiming_a_huge_size_is_refused() {
        // Where memory is promised freely these fail for lack of data either
        // way; the Windows allocator would have ended the process instead.
        assert!(decode_png(&png_claiming(100_000, 100_000)).is_none());
        assert!(decode_png(&png_claiming(u32::MAX >> 1, u32::MAX >> 1)).is_none());
    }

    #[test]
    fn a_picture_past_the_size_limit_is_refused_although_it_is_complete() {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, MAX_SIDE + 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("header");
        let row = vec![0u8; (MAX_SIDE as usize + 1) * 4];
        writer.write_image_data(&row).expect("pixels");
        writer.finish().expect("end");
        assert!(decode_png(&bytes).is_none());

        let wide = MAX_SIDE as i32 + 1;
        assert!(decode_dib(&dib(wide, 1, 0, &row)).is_none());
        assert!(
            !fits(MAX_SIDE, MAX_SIDE),
            "the pixel count has its own limit"
        );
        assert!(fits(8000, 8000));
    }

    #[test]
    fn every_png_layout_arrives_as_eight_bit_rgba() {
        let deep = png_of(
            png::ColorType::Rgba,
            png::BitDepth::Sixteen,
            &[10, 1, 20, 2, 30, 3, 40, 4, 50, 5, 60, 6, 70, 7, 80, 8],
        );
        assert_eq!(pixels(decode_png(&deep)), [10, 20, 30, 40, 50, 60, 70, 80]);
        let deep = png_of(
            png::ColorType::Rgb,
            png::BitDepth::Sixteen,
            &[10, 1, 20, 2, 30, 3, 50, 5, 60, 6, 70, 7],
        );
        assert_eq!(
            pixels(decode_png(&deep)),
            [10, 20, 30, 255, 50, 60, 70, 255]
        );
        let gray = png_of(png::ColorType::Grayscale, png::BitDepth::Eight, &[9, 200]);
        assert_eq!(
            pixels(decode_png(&gray)),
            [9, 9, 9, 255, 200, 200, 200, 255]
        );
        let faded = png_of(
            png::ColorType::GrayscaleAlpha,
            png::BitDepth::Eight,
            &[9, 1, 200, 2],
        );
        assert_eq!(pixels(decode_png(&faded)), [9, 9, 9, 1, 200, 200, 200, 2]);
    }

    fn dib(width: i32, height: i32, compression: u32, rest: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 40];
        out[..4].copy_from_slice(&40u32.to_le_bytes());
        out[4..8].copy_from_slice(&width.to_le_bytes());
        out[8..12].copy_from_slice(&height.to_le_bytes());
        out[12..14].copy_from_slice(&1u16.to_le_bytes());
        out[14..16].copy_from_slice(&32u16.to_le_bytes());
        out[16..20].copy_from_slice(&compression.to_le_bytes());
        out.extend_from_slice(rest);
        out
    }

    #[test]
    fn a_dib_with_channel_masks_starts_its_pixels_after_them() {
        let mut rest = Vec::new();
        for mask in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF] {
            rest.extend_from_slice(&mask.to_le_bytes());
        }
        rest.extend_from_slice(&[3, 2, 1, 255, 6, 5, 4, 255]);
        assert_eq!(
            pixels(decode_dib(&dib(2, 1, 3, &rest))),
            [1, 2, 3, 255, 4, 5, 6, 255]
        );
    }

    #[test]
    fn a_dib_that_leaves_the_fourth_byte_empty_is_opaque() {
        let image = decode_dib(&dib(2, 1, 0, &[3, 2, 1, 0, 6, 5, 4, 0]));
        assert_eq!(pixels(image), [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn dib_headers_with_impossible_numbers_are_refused() {
        for (w, h) in [
            (i32::MAX, i32::MAX),
            (i32::MAX, i32::MIN),
            (1, i32::MIN),
            (-1, 1),
        ] {
            assert!(decode_dib(&dib(w, h, 0, &[0; 64])).is_none(), "{w}x{h}");
        }
        let mut header_past_end = dib(1, 1, 0, &[0; 4]);
        header_past_end[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_dib(&header_past_end).is_none());
    }
}
