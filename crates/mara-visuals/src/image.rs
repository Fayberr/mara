//! Pixel I/O and comparisons in premultiplied BGRA, Mara's render format.

use std::{fs::File, io::BufWriter, path::Path};

use mara_testing::Pixels;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub const AMPLIFICATION: u8 = 8;

#[derive(Debug)]
pub struct Picture {
    pub size: (u32, u32),
    pub pixels: Vec<u32>,
}

impl From<&Pixels> for Picture {
    fn from(pixels: &Pixels) -> Self {
        Self {
            size: (pixels.width, pixels.height),
            pixels: pixels.raw().to_vec(),
        }
    }
}

impl Picture {
    pub fn solid(size: (u32, u32), pixel: u32) -> Self {
        Self {
            size,
            pixels: vec![pixel; size.0 as usize * size.1 as usize],
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let mut decoder = png::Decoder::new(std::io::BufReader::new(File::open(path)?));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info()?;
        let mut bytes = vec![0; reader.output_buffer_size().ok_or("PNG is too large")?];
        let info = reader.next_frame(&mut bytes)?;
        let bytes = &bytes[..info.buffer_size()];
        let pixels = match info.color_type {
            png::ColorType::Rgb => bytes
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&[r, g, b]| pack(r, g, b, 255))
                .collect(),
            png::ColorType::Rgba => bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&[r, g, b, a]| pack(r, g, b, a))
                .collect(),
            png::ColorType::Grayscale => bytes.iter().map(|&g| pack(g, g, g, 255)).collect(),
            png::ColorType::GrayscaleAlpha => bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[g, a]| pack(g, g, g, a))
                .collect(),
            png::ColorType::Indexed => return Err("PNG palette was not expanded".into()),
        };
        Ok(Self {
            size: (info.width, info.height),
            pixels,
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut encoder = png::Encoder::new(
            BufWriter::new(File::create(path)?),
            self.size.0,
            self.size.1,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        let bytes: Vec<_> = self
            .pixels
            .iter()
            .flat_map(|&pixel| {
                let [b, g, r, a] = pixel.to_le_bytes();
                let straight = |c| {
                    if a == 0 {
                        0
                    } else {
                        ((u16::from(c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8
                    }
                };
                [straight(r), straight(g), straight(b), a]
            })
            .collect();
        writer.write_image_data(&bytes)?;
        writer.finish()?;
        Ok(())
    }

    /// Nearest-neighbor copy into a sheet. The caller sizes the canvas for the source.
    pub fn blit(&mut self, src: &Self, x: u32, y: u32, zoom: u32) {
        let stride = self.size.0 as usize;
        let width = src.size.0 as usize;
        let zoom = zoom as usize;
        for (row, pixels) in src.pixels.chunks_exact(width).enumerate() {
            let start = (y as usize + row * zoom) * stride + x as usize;
            for (dst, &pixel) in self.pixels[start..start + width * zoom]
                .chunks_exact_mut(zoom)
                .zip(pixels)
            {
                dst.fill(pixel);
            }
            for repeat in 1..zoom {
                self.pixels
                    .copy_within(start..start + width * zoom, start + repeat * stride);
            }
        }
    }
}

fn pack(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let premul = |c| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    u32::from_le_bytes([premul(b), premul(g), premul(r), a])
}

fn deltas(a: u32, b: u32) -> [u8; 4] {
    let a = a.to_le_bytes();
    let b = b.to_le_bytes();
    std::array::from_fn(|i| a[i].abs_diff(b[i]))
}

#[derive(Debug)]
pub struct Difference {
    pub off_pixels: f32,
    pub mean: f32,
    pub max: u8,
    pub over_two: usize,
}

impl Difference {
    pub fn compare(a: &Picture, b: &Picture) -> Result<Self> {
        if a.size != b.size || a.pixels.len() != b.pixels.len() || a.pixels.is_empty() {
            return Err(format!(
                "Mara image is {}x{}, reference is {}x{}",
                a.size.0, a.size.1, b.size.0, b.size.1
            )
            .into());
        }
        let (mut off, mut total, mut max, mut over_two) = (0, 0u64, 0, 0);
        for (&a, &b) in a.pixels.iter().zip(&b.pixels) {
            let channels = deltas(a, b);
            let peak = channels.into_iter().max().unwrap_or(0);
            off += usize::from(peak > 32);
            total += channels.into_iter().map(u64::from).sum::<u64>();
            max = max.max(peak);
            over_two += usize::from(peak > 2);
        }
        let count = a.pixels.len() as f32;
        Ok(Self {
            off_pixels: off as f32 / count,
            mean: total as f32 / (count * 4.0),
            max,
            over_two,
        })
    }
}

/// Brightness is the largest channel delta amplified 8x. Magenta marks absent pixels.
pub fn difference_image(a: &Picture, b: &Picture) -> Picture {
    let size = (a.size.0.max(b.size.0), a.size.1.max(b.size.1));
    let mut image = Picture::solid(size, 0xff00_0000);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let sample = |p: &Picture| {
                (x < p.size.0 && y < p.size.1).then(|| p.pixels[(y * p.size.0 + x) as usize])
            };
            image.pixels[(y * size.0 + x) as usize] = match (sample(a), sample(b)) {
                (Some(a), Some(b)) => {
                    let level = deltas(a, b)
                        .into_iter()
                        .max()
                        .unwrap_or(0)
                        .saturating_mul(AMPLIFICATION);
                    pack(level, level, level, 255)
                }
                (None, None) => 0xff00_0000,
                _ => 0xffff_00ff,
            };
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_count_pixels_once_and_include_all_channels() -> Result<()> {
        let a = Picture {
            size: (3, 1),
            pixels: vec![0xff00_0000; 3],
        };
        let b = Picture {
            size: (3, 1),
            pixels: vec![0xff20_0000, 0xff21_2100, 0xff00_0000],
        };
        let diff = Difference::compare(&a, &b)?;
        assert_eq!(diff.off_pixels, 1.0 / 3.0);
        assert_eq!(diff.mean, 98.0 / 12.0);
        assert_eq!(diff.max, 33);
        assert_eq!(diff.over_two, 2);
        Ok(())
    }
}
