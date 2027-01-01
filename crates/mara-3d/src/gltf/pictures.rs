//! The pictures of a file, brought into the three a draw can have: color, relief and lamps. What
//! the channels of the last two mean is described in `shaders/rich.wgsl`.
//!
//! The renderer reads all pictures as sRGB and averages them as light. So numbers that are no
//! colors are stored as the sRGB values of themselves, and filtering treats them right.

use super::buffers::Source;
use super::error::{Result, broken, too_large, unsupported};
use super::json::Value;
use mara_media::{DecodeLimits, DecodeOptions, MediaError, decode_bytes};
use mara_scene::{Image, ImageId};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::LazyLock;

/// Of all pictures of one model together, a gigabyte of color.
const MAX_PIXELS: u64 = 256 << 20;

/// What a byte of the relief holds where nothing tilts; 188 as light.
const LEVEL: f32 = 0.502_886_5;

/// A decoded picture whose colors are not multiplied with alpha: data may hide beside it.
struct Raw {
    size: (u32, u32),
    pixels: Vec<[u8; 4]>,
}

impl Raw {
    /// The pixel over place `(x, y)` of a picture of `size`, blended if the sizes differ.
    fn at(&self, x: u32, y: u32, size: (u32, u32)) -> [u8; 4] {
        if size == self.size {
            return self.pixels[y as usize * size.0 as usize + x as usize];
        }
        let along = |at: u32, of: u32, mine: u32| {
            let place = (at as f32 + 0.5) * mine as f32 / of as f32 - 0.5;
            let low = place.floor();
            // Pictures repeat, so the neighbor over the edge is on the other side.
            let wrap = |v: i64| v.rem_euclid(i64::from(mine)) as usize;
            (wrap(low as i64), wrap(low as i64 + 1), place - low)
        };
        let (left, right, fx) = along(x, size.0, self.size.0);
        let (top, bottom, fy) = along(y, size.1, self.size.1);
        let wide = self.size.0 as usize;
        std::array::from_fn(|i| {
            let pick = |x: usize, y: usize| f32::from(self.pixels[y * wide + x][i]);
            let upper = pick(left, top) * (1.0 - fx) + pick(right, top) * fx;
            let lower = pick(left, bottom) * (1.0 - fx) + pick(right, bottom) * fx;
            (upper * (1.0 - fy) + lower * fy).round() as u8
        })
    }
}

/// The sRGB byte whose light is `i / 4095`.
static STORED: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let store = |i: u32| {
        let v = i as f32 / 4095.0;
        let v = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    };
    (0..4096).map(store).collect()
});

/// A number from 0 to 1 as the byte that reads as it.
fn stored(v: f32) -> u8 {
    STORED[(v.clamp(0.0, 1.0) * 4095.0).round() as usize]
}

fn pixel([r, g, b]: [u8; 3], alpha: u8) -> u32 {
    let of = |v: u8| ((u32::from(v) * u32::from(alpha) + 127) / 255) as u8;
    u32::from_le_bytes([of(b), of(g), of(r), alpha])
}

/// Which pictures a material has besides its color, by their number in the file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Maps {
    pub normal: Option<(usize, f32)>,
    /// Roughness in green and metal in blue.
    pub surface: Option<usize>,
    pub occlusion: Option<(usize, f32)>,
    pub glow: Option<usize>,
}

pub(super) struct Pictures<'a> {
    source: &'a Source,
    left: u64,
    colors: HashMap<(usize, bool), Image>,
    made: Vec<(Maps, Option<Image>, Option<Image>)>,
}

impl<'a> Pictures<'a> {
    pub fn new(source: &'a Source) -> Self {
        Self {
            source,
            left: MAX_PIXELS,
            colors: HashMap::new(),
            made: Vec::new(),
        }
    }

    /// The number of the picture a texture shows.
    pub fn of_texture(&self, texture: usize) -> Result<usize> {
        let textures = self.source.json.list("textures");
        let texture = textures
            .get(texture)
            .ok_or_else(|| broken(format!("there is no texture {texture}")))?;
        let extension = |name| texture.get("extensions").and_then(|e| e.get(name));
        let image = match extension("EXT_texture_webp") {
            Some(webp) => webp.index("source")?,
            None => texture.index("source")?,
        };
        image.ok_or_else(|| match extension("KHR_texture_basisu") {
            Some(_) => unsupported("KTX pictures; export it with PNG or JPEG"),
            None => broken("a texture has no picture"),
        })
    }

    fn charge(&mut self, width: u32, height: u32) -> Result<()> {
        let left = self
            .left
            .checked_sub(u64::from(width) * u64::from(height))
            .ok_or_else(|| too_large("its pictures have over 268 million pixels"))?;
        self.left = left;
        Ok(())
    }

    fn decode(&mut self, index: usize) -> Result<Raw> {
        let image: &Value = self
            .source
            .json
            .list("images")
            .get(index)
            .ok_or_else(|| broken(format!("there is no picture {index}")))?;
        let owned;
        let bytes: &[u8] = match (image.text("uri"), image.index("bufferView")?) {
            (Some(uri), _) => {
                owned = self.source.named(uri)?;
                &owned
            }
            (None, Some(view)) => self.source.view_bytes(view)?,
            (None, None) => return Err(broken(format!("picture {index} has no content"))),
        };
        if bytes.starts_with(b"\xabKTX") {
            return Err(unsupported("KTX pictures; export it with PNG or JPEG"));
        }
        let wrong = |e: MediaError| match e {
            MediaError::LimitExceeded { .. } => too_large(format!("picture {index}: {e}")),
            _ => broken(format!("picture {index}: {e}")),
        };
        let limits = DecodeLimits::default();
        let (width, height) = mara_media::probe_size(bytes, &limits).ok_or_else(|| {
            unsupported(format!(
                "picture {index}, which is no PNG or JPEG of up to 64 megapixels"
            ))
        })?;
        limits.check_dimensions(width, height).map_err(wrong)?;
        self.charge(width, height)?;
        if bytes.starts_with(b"\x89PNG") {
            return png(bytes, &limits).map_err(|e| broken(format!("picture {index}: {e}")));
        }
        let decoded = decode_bytes(bytes, &DecodeOptions::new().with_limits(limits));
        let image = decoded.map_err(wrong)?.image;
        let straight = |p: &u32| {
            let [b, g, r, a] = p.to_le_bytes();
            let of = |v: u8| (u32::from(v) * 255 / u32::from(a.max(1))).min(255) as u8;
            [of(r), of(g), of(b), a]
        };
        Ok(Raw {
            size: image.size,
            pixels: image.pixels.iter().map(straight).collect(),
        })
    }

    /// The picture of a color, without its alpha if the surface is `solid`.
    pub fn color(&mut self, index: usize, solid: bool) -> Result<Image> {
        if let Some(known) = self.colors.get(&(index, solid)) {
            return Ok(known.clone());
        }
        let raw = self.decode(index)?;
        let opaque = solid || raw.pixels.iter().all(|p| p[3] == 255);
        let pixels = raw.pixels.iter().map(|&[r, g, b, a]| {
            let alpha = if opaque { 255 } else { a };
            pixel([r, g, b], alpha)
        });
        let image = Image::new(ImageId::unique(), raw.size, 1, pixels.collect::<Vec<_>>())
            .with_opaque(opaque);
        self.colors.insert((index, solid), image.clone());
        Ok(image)
    }

    /// The relief and the lamps of a material.
    pub fn others(&mut self, maps: Maps) -> Result<(Option<Image>, Option<Image>)> {
        if let Some((_, relief, lamps)) = self.made.iter().find(|m| m.0 == maps) {
            return Ok((relief.clone(), lamps.clone()));
        }
        let mut raws: HashMap<usize, Raw> = HashMap::new();
        let named = [
            maps.normal.map(|n| n.0),
            maps.surface,
            maps.occlusion.map(|o| o.0),
            maps.glow,
        ];
        for index in named.into_iter().flatten() {
            if let Entry::Vacant(free) = raws.entry(index) {
                free.insert(self.decode(index)?);
            }
        }
        let raw = |index: Option<usize>| index.and_then(|i| raws.get(&i));
        let (normal, surface) = (raw(named[0]), raw(named[1]));
        let (occlusion, glow) = (raw(named[2]), raw(named[3]));
        // Metal that is the same everywhere needs no picture; the usual case is none or all.
        let metal = surface.filter(|s| s.pixels.iter().any(|p| p[2] != 255));

        let relief = self.lay(&[normal, surface, occlusion], |at| {
            let tilt = normal.map_or([LEVEL; 2], |n| {
                tilt(at(n), maps.normal.map_or(1.0, |n| n.1))
            });
            let rough = surface.map_or(1.0, |s| f32::from(at(s)[1]) / 255.0);
            let strength = maps.occlusion.map_or(0.0, |o| o.1).clamp(0.0, 1.0);
            let light = occlusion.map_or(1.0, |o| f32::from(at(o)[0]) / 255.0);
            (
                [stored(tilt[0]), stored(tilt[1]), stored(rough)],
                half(1.0 + strength * (light - 1.0)),
            )
        })?;
        let lamps = self.lay(&[glow, metal], |at| {
            let glow = glow.map_or([255; 3], |g| {
                let [r, g, b, _] = at(g);
                [r, g, b]
            });
            (
                glow,
                metal.map_or(255, |m| half(f32::from(at(m)[2]) / 255.0)),
            )
        })?;
        self.made.push((maps, relief.clone(), lamps.clone()));
        Ok((relief, lamps))
    }

    /// A picture as large as the largest of `from`, or none if there are none.
    fn lay(
        &mut self,
        from: &[Option<&Raw>],
        make: impl Fn(&dyn Fn(&Raw) -> [u8; 4]) -> ([u8; 3], u8),
    ) -> Result<Option<Image>> {
        let sizes = from.iter().flatten().map(|r| r.size);
        let Some(size) = sizes.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1))) else {
            return Ok(None);
        };
        self.charge(size.0, size.1)?;
        let mut pixels = Vec::with_capacity(size.0 as usize * size.1 as usize);
        for y in 0..size.1 {
            for x in 0..size.0 {
                let (color, alpha) = make(&|raw: &Raw| raw.at(x, y, size));
                pixels.push(pixel(color, alpha));
            }
        }
        let opaque = pixels.iter().all(|p| p >> 24 == 255);
        let image = Image::new(ImageId::unique(), size, 1, pixels).with_opaque(opaque);
        Ok(Some(image))
    }
}

/// From 0 to 1 in the upper half of alpha, so that the color beside it survives.
fn half(v: f32) -> u8 {
    (127.5 + v.clamp(0.0, 1.0) * 127.5).round() as u8
}

/// The stored tilt to the right and up of a pixel of a normal map.
fn tilt([r, g, b, _]: [u8; 4], strength: f32) -> [f32; 2] {
    // 128 is meant to be level, though it is a little more.
    let of = |v: u8| (f32::from(v) - 128.0) / 127.0;
    let (x, y, z) = (of(r) * strength, of(g) * strength, of(b).max(0.0));
    let length = (x * x + y * y + z * z).sqrt().max(1e-6);
    [x, y].map(|v| v / length * 0.5 + LEVEL)
}

fn png(bytes: &[u8], limits: &DecodeLimits) -> Result<Raw, png::DecodingError> {
    let memory = png::Limits {
        bytes: usize::try_from(limits.max_memory_bytes).unwrap_or(usize::MAX),
    };
    let mut decoder = png::Decoder::new_with_limits(std::io::Cursor::new(bytes), memory);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let too_large = || png::DecodingError::LimitsExceeded;
    let length = reader.output_buffer_size().ok_or_else(too_large)?;
    if length as u64 > limits.max_memory_bytes {
        return Err(too_large());
    }
    let mut data = vec![0; length];
    let info = reader.next_frame(&mut data)?;
    data.truncate(info.buffer_size());
    let wide = info.color_type.samples();
    let pixels = data.chunks_exact(wide).map(|p| match *p {
        [v] => [v, v, v, 255],
        [v, a] => [v, v, v, a],
        [r, g, b] => [r, g, b, 255],
        [r, g, b, a] => [r, g, b, a],
        _ => [0; 4],
    });
    let mut pixels: Vec<[u8; 4]> = pixels.collect();
    pixels.resize(info.width as usize * info.height as usize, [0; 4]);
    Ok(Raw {
        size: (info.width, info.height),
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(byte: u8) -> f32 {
        ((f32::from(byte) / 255.0 + 0.055) / 1.055).powf(2.4)
    }

    #[test]
    fn what_is_stored_reads_as_what_was_meant() {
        assert_eq!(tilt([128, 128, 255, 255], 1.0), [LEVEL; 2]);
        assert_eq!(stored(LEVEL), 188);
        assert!((light(188) - LEVEL).abs() < 1e-6);
        for (byte, want) in [(255, 1.0), (1, -1.0), (192, 0.504)] {
            let read = (light(stored(tilt([byte, 128, 128, 255], 1.0)[0])) - LEVEL) * 2.0;
            // Of a normal map without depth all tilts are to the side.
            assert!((read - f32::signum(want)).abs() < 0.02, "{read}");
            let z = (1.0 - want * want).max(0.0).sqrt();
            let blue = (128.0 + z * 127.0).round() as u8;
            let read = (light(stored(tilt([byte, 128, blue, 255], 1.0)[0])) - LEVEL) * 2.0;
            assert!((read - want).abs() < 0.02, "{read} {want}");
        }
    }

    #[test]
    fn a_picture_of_another_size_is_blended_around_its_edges() {
        let raw = Raw {
            size: (2, 1),
            pixels: vec![[0; 4], [200; 4]],
        };
        let row: Vec<u8> = (0..4).map(|x| raw.at(x, 0, (4, 1))[0]).collect();
        assert_eq!(row, [50, 50, 150, 150]);
        assert_eq!(raw.at(1, 0, (2, 1)), [200; 4]);
    }
}
