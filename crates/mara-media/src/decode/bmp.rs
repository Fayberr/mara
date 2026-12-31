//! Windows DIBs, either in a BMP file or as an ICO entry.

use super::{DecodeOptions, DecodedImage, finalize_pixels};
use crate::exif::Orientation;
use crate::pixel::{fit_within, pack_premul_bgra8, premul_u8};
use crate::{ImageFormat, MediaError};

const RGB: u32 = 0;
const RLE8: u32 = 1;
const RLE4: u32 = 2;
const BITFIELDS: u32 = 3;
const ALPHA_BITFIELDS: u32 = 6;

pub(super) fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..)?.first_chunk().copied()?))
}

pub(super) fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..)?.first_chunk().copied()?))
}

pub(super) fn malformed(format: ImageFormat, message: &str) -> MediaError {
    MediaError::Decode {
        format: Some(format),
        message: message.into(),
    }
}

struct Dib<'a> {
    size: (u32, u32),
    top_down: bool,
    depth: usize,
    compression: u32,
    compressed_size: usize,
    masks: [u32; 4],
    palette: &'a [u8],
    palette_stride: usize,
    data: &'a [u8],
}

impl<'a> Dib<'a> {
    fn parse(bytes: &'a [u8], pixel_offset: Option<usize>) -> Option<Self> {
        let header = le32(bytes, 0)? as usize;
        if !matches!(header, 12 | 40 | 52 | 56 | 108 | 124) || header > bytes.len() {
            return None;
        }
        let core = header == 12;
        let (width, height, planes_at) = if core {
            (i32::from(le16(bytes, 4)?), i32::from(le16(bytes, 6)?), 8)
        } else {
            (le32(bytes, 4)? as i32, le32(bytes, 8)? as i32, 12)
        };
        let width = u32::try_from(width).ok().filter(|&w| w != 0)?;
        let mut rows = height.unsigned_abs();
        let icon = pixel_offset.is_none();
        if icon {
            // The DIB height includes both the color bitmap and the AND mask.
            if !rows.is_multiple_of(2) {
                return None;
            }
            rows /= 2;
        }
        let depth = usize::from(le16(bytes, planes_at + 2)?);
        if rows == 0 || le16(bytes, planes_at)? != 1 || !matches!(depth, 1 | 4 | 8 | 16 | 24 | 32) {
            return None;
        }
        let compression = if core { RGB } else { le32(bytes, 16)? };
        let fields = matches!(compression, BITFIELDS | ALPHA_BITFIELDS);
        match (compression, depth) {
            (RGB, _) | (BITFIELDS | ALPHA_BITFIELDS, 16 | 32) => {}
            (RLE4, 4) | (RLE8, 8) if height > 0 => {}
            _ => return None,
        }
        let (masks, palette_start) = if fields {
            let has_alpha = header >= 56 || compression == ALPHA_BITFIELDS;
            if header == 52 && has_alpha {
                return None;
            }
            let masks = [
                le32(bytes, 40)?,
                le32(bytes, 44)?,
                le32(bytes, 48)?,
                if has_alpha { le32(bytes, 52)? } else { 0 },
            ];
            if (compression == ALPHA_BITFIELDS && masks[3] == 0) || !valid_masks(masks, depth) {
                return None;
            }
            (masks, header.max(if has_alpha { 56 } else { 52 }))
        } else {
            let masks = if depth == 16 {
                [0x7c00, 0x03e0, 0x001f, 0]
            } else {
                [0xff0000, 0x00ff00, 0x0000ff, 0]
            };
            (masks, header)
        };

        let used = if core { 0 } else { le32(bytes, 32)? as usize };
        let colors = if depth <= 8 && used == 0 {
            1 << depth
        } else {
            used
        };
        if depth <= 8 && colors > 1 << depth {
            return None;
        }
        let palette_stride = if core { 3 } else { 4 };
        let palette_end = palette_start.checked_add(colors.checked_mul(palette_stride)?)?;
        let pixel_start = pixel_offset.unwrap_or(palette_end);
        if pixel_start < palette_end {
            return None;
        }
        Some(Self {
            size: (width, rows),
            top_down: height < 0,
            depth,
            compression,
            compressed_size: if core { 0 } else { le32(bytes, 20)? as usize },
            masks,
            palette: bytes.get(palette_start..palette_end)?,
            palette_stride,
            data: bytes.get(pixel_start..)?,
        })
    }

    fn color(&self, index: usize) -> Option<u32> {
        let at = index * self.palette_stride;
        let &[b, g, r] = self.palette.get(at..)?.first_chunk()?;
        Some(pack_premul_bgra8(r, g, b, 255))
    }

    fn rows(&self, pixels: &mut [u32], icon: bool) -> Option<()> {
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        let stride = stride(width, self.depth)?;
        let end = stride.checked_mul(height)?;
        let color = self.data.get(..end)?;
        // 32-bit BI_RGB BMP uses a reserved byte. An ICO with any nonzero
        // alpha byte uses it for the entire image, including its zeroes.
        let implicit_alpha = icon
            && self.depth == 32
            && self.compression == RGB
            && color.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0);
        let masks = if implicit_alpha {
            [self.masks[0], self.masks[1], self.masks[2], 0xff000000]
        } else {
            self.masks
        };
        for (y, src) in color.chunks_exact(stride).enumerate() {
            let dst = self.row(pixels, y);
            for (x, pixel) in dst.iter_mut().enumerate() {
                *pixel = match self.depth {
                    1 | 4 | 8 => self.color(index_at(src, self.depth, x))?,
                    16 => masked_pixel(u32::from(le16(src, x * 2)?), masks),
                    24 => {
                        let at = x * 3;
                        pack_premul_bgra8(src[at + 2], src[at + 1], src[at], 255)
                    }
                    32 => masked_pixel(le32(src, x * 4)?, masks),
                    _ => return None,
                };
            }
        }
        if icon && masks[3] == 0 {
            self.apply_and_mask(pixels, end)?;
        }
        Some(())
    }

    fn row<'p>(&self, pixels: &'p mut [u32], stored_y: usize) -> &'p mut [u32] {
        let y = if self.top_down {
            stored_y
        } else {
            self.size.1 as usize - 1 - stored_y
        };
        let width = self.size.0 as usize;
        &mut pixels[y * width..][..width]
    }

    fn apply_and_mask(&self, pixels: &mut [u32], start: usize) -> Option<()> {
        let stride = stride(self.size.0 as usize, 1)?;
        let length = stride.checked_mul(self.size.1 as usize)?;
        let mask = self.data.get(start..)?.get(..length)?;
        for (y, src) in mask.chunks_exact(stride).enumerate() {
            for (x, pixel) in self.row(pixels, y).iter_mut().enumerate() {
                if index_at(src, 1, x) != 0 {
                    *pixel = 0;
                }
            }
        }
        Some(())
    }

    fn rle(&self, pixels: &mut [u32]) -> Option<usize> {
        let mut stream = if self.compressed_size == 0 {
            self.data
        } else {
            self.data.get(..self.compressed_size)?
        };
        let stream_len = stream.len();
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        // Pixels skipped by EOL or delta are index zero.
        pixels.fill(self.color(0)?);
        let (mut x, mut y) = (0, 0);
        loop {
            let (&[count, value], rest) = stream.split_first_chunk()?;
            stream = rest;
            match (count, value) {
                (0, 0) if y < height => {
                    x = 0;
                    y += 1;
                }
                (0, 0) => return None,
                (0, 1) => {
                    return Some(if self.compressed_size == 0 {
                        stream_len - stream.len()
                    } else {
                        self.compressed_size
                    });
                }
                (0, 2) => {
                    let (&[dx, dy], rest) = stream.split_first_chunk()?;
                    stream = rest;
                    x += usize::from(dx);
                    y += usize::from(dy);
                    if x >= width || y >= height {
                        return None;
                    }
                }
                _ => {
                    let length = usize::from(if count == 0 { value } else { count });
                    if y >= height || x + length > width {
                        return None;
                    }
                    let dst = &mut self.row(pixels, y)[x..][..length];
                    if count == 0 {
                        let packed = (length * self.depth).div_ceil(8);
                        let (literal, rest) =
                            stream.split_at_checked(packed.next_multiple_of(2))?;
                        stream = rest;
                        for (i, pixel) in dst.iter_mut().enumerate() {
                            *pixel = self.color(index_at(literal, self.depth, i))?;
                        }
                    } else {
                        let pattern = [value];
                        for (i, pixel) in dst.iter_mut().enumerate() {
                            *pixel =
                                self.color(index_at(&pattern, self.depth, i % (8 / self.depth)))?;
                        }
                    }
                    x += length;
                }
            }
        }
    }

    fn decode(
        &self,
        format: ImageFormat,
        options: &DecodeOptions,
    ) -> Result<DecodedImage, MediaError> {
        let (width, height) = self.size;
        options.limits.check_dimensions(width, height)?;
        if !matches!(self.compression, RLE4 | RLE8)
            && stride(width as usize, self.depth)
                .and_then(|row| row.checked_mul(height as usize))
                .is_none_or(|length| length > self.data.len())
        {
            return Err(malformed(format, "truncated bitmap rows"));
        }
        let count = u64::from(width) * u64::from(height);
        let extra = options.target.map_or(0, |(tw, th)| {
            let (w, h) = fit_within(width, height, tw, th);
            if (w, h) == (width, height) {
                0
            } else {
                u64::from(w) * u64::from(h) * 4
            }
        });
        options
            .limits
            .check_alloc((count * 4).saturating_add(extra), "bitmap pixels")?;
        let allocation_error = || MediaError::LimitExceeded {
            message: "bitmap pixel allocation failed".into(),
        };
        let count = usize::try_from(count).map_err(|_| allocation_error())?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count)
            .map_err(|_| allocation_error())?;
        pixels.resize(count, 0);
        let icon = format == ImageFormat::Ico;
        let valid = if matches!(self.compression, RLE4 | RLE8) {
            self.rle(&mut pixels).and_then(|end| {
                if icon {
                    self.apply_and_mask(&mut pixels, end)
                } else {
                    Some(())
                }
            })
        } else {
            self.rows(&mut pixels, icon)
        };
        valid.ok_or_else(|| malformed(format, "invalid or truncated bitmap pixels"))?;
        let opaque = pixels.iter().all(|pixel| pixel >> 24 == 255);
        Ok(finalize_pixels(
            pixels,
            width,
            height,
            Orientation::Normal,
            opaque,
            format,
            options,
        ))
    }
}

fn valid_masks(masks: [u32; 4], depth: usize) -> bool {
    let mut used = 0;
    for (i, mask) in masks.into_iter().enumerate() {
        if mask == 0 && i == 3 {
            continue;
        }
        if mask == 0 || mask & used != 0 || (depth == 16 && mask > 0xffff) {
            return false;
        }
        let shifted = mask >> mask.trailing_zeros();
        if shifted & shifted.wrapping_add(1) != 0 {
            return false;
        }
        used |= mask;
    }
    true
}

fn masked_pixel(value: u32, masks: [u32; 4]) -> u32 {
    let sample = |mask: u32| {
        if mask == 0 {
            return 255;
        }
        let shift = mask.trailing_zeros();
        let raw = u64::from((value & mask) >> shift);
        let max = u64::from(mask >> shift);
        ((raw * 255 + max / 2) / max) as u8
    };
    let [r, g, b, a] = masks.map(sample);
    pack_premul_bgra8(premul_u8(r, a), premul_u8(g, a), premul_u8(b, a), a)
}

fn stride(width: usize, depth: usize) -> Option<usize> {
    width.checked_mul(depth)?.div_ceil(32).checked_mul(4)
}

fn index_at(row: &[u8], depth: usize, x: usize) -> usize {
    let bit = x * depth;
    usize::from(row[bit / 8] >> (8 - depth - bit % 8)) & ((1 << depth) - 1)
}

fn file_dib(bytes: &[u8]) -> Option<Dib<'_>> {
    let offset = (le32(bytes, 10)? as usize).checked_sub(14)?;
    Dib::parse(bytes.get(14..)?, Some(offset))
}

pub(crate) fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    Some(file_dib(bytes)?.size)
}

pub(crate) fn decode(bytes: &[u8], options: &DecodeOptions) -> Result<DecodedImage, MediaError> {
    let format = ImageFormat::Bmp;
    let declared_size =
        le32(bytes, 2).ok_or_else(|| malformed(format, "truncated bitmap file header"))? as usize;
    let bytes = if declared_size == 0 {
        bytes
    } else {
        bytes
            .get(..declared_size)
            .ok_or_else(|| malformed(format, "truncated bitmap file"))?
    };
    let dib = file_dib(bytes).ok_or_else(|| malformed(format, "invalid bitmap header"))?;
    dib.decode(format, options)
}

pub(super) fn icon_size(bytes: &[u8]) -> Option<(u32, u32)> {
    Some(Dib::parse(bytes, None)?.size)
}

pub(super) fn decode_icon(
    bytes: &[u8],
    size: (u32, u32),
    options: &DecodeOptions,
) -> Result<DecodedImage, MediaError> {
    let format = ImageFormat::Ico;
    let dib = Dib::parse(bytes, None)
        .filter(|dib| dib.size == size)
        .ok_or_else(|| malformed(format, "invalid icon bitmap header or dimensions"))?;
    dib.decode(format, options)
}
