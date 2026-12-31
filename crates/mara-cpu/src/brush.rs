mod rows;
mod spans;

use crate::pixel::{Pixel, channels, lerp};
use crate::storage::Cache;
use mara_scene::{Brush, ColorSpace, ExtendMode, GradientStop, Image, ImageId, Sampling};
use mara_types::{Affine, Color, IntRect, Point, Rect};
pub(crate) use rows::{RowBuffer, Rows};
use std::f32::consts::TAU;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ImageKey(ImageId, u64, (u32, u32), IntRect);

#[derive(Debug)]
pub(crate) struct Mips {
    crop: IntRect,
    levels: Vec<Mip>,
}

#[derive(Debug)]
struct Mip {
    size: (u32, u32),
    pixels: Vec<Pixel>,
}

pub(crate) type ImageCache = Cache<ImageKey, Arc<Mips>>;

#[derive(Clone)]
pub(crate) struct ImageSampler<'a> {
    image: &'a Image,
    /// From device pixels, measured from `anchor`, to image pixels.
    map: Affine,
    /// A whole pixel near the picture. Sampling relative to it gives the same
    /// pixels wherever the picture moves by whole pixels.
    anchor: Point,
    source: Rect,
    extend: [ExtendMode; 2],
    quality: Sampling,
    mips: Option<Arc<Mips>>,
    /// The one or two mip levels read, worked out once for all pixels.
    planes: [Plane; 2],
    /// How far from the first plane to the second, 0 to 1.
    fraction: f32,
}

/// One mip level and where the source lies in it.
#[derive(Clone, Copy, Default)]
struct Plane {
    level: usize,
    width: usize,
    /// The crop's corner and `2^-level`, which take source coordinates to this level.
    origin: (f32, f32),
    unit: f32,
    x: Span,
    y: Span,
}

/// The texels of one axis that may be read.
#[derive(Clone, Copy, Default)]
struct Span {
    lo: i32,
    hi: i32,
}

impl Span {
    fn new(lo: f32, hi: f32, len: u32) -> Self {
        let lo = lo.floor().max(0.0) as i32;
        let hi = ((hi.ceil() as i32).min(len as i32) - 1).max(lo);
        Self { lo, hi }
    }

    #[inline]
    fn texel(self, i: i32, extend: ExtendMode) -> usize {
        let Self { lo, hi } = self;
        let count = hi - lo + 1;
        match extend {
            ExtendMode::Pad => i.clamp(lo, hi) as usize,
            ExtendMode::Repeat => {
                ((i64::from(i) - i64::from(lo)).rem_euclid(i64::from(count)) + i64::from(lo))
                    as usize
            }
            ExtendMode::Reflect => {
                let k = (i64::from(i) - i64::from(lo)).rem_euclid(2 * i64::from(count));
                (i64::from(lo) + k.min(2 * i64::from(count) - k - 1)) as usize
            }
        }
    }
}

impl<'a> ImageSampler<'a> {
    pub fn placed(
        op: &'a mara_scene::ImageOp,
        inverse: Affine,
        cache: &mut ImageCache,
    ) -> Option<Self> {
        let r = op.dest.rect;
        let source = op.src.unwrap_or_else(|| full_image(&op.image));
        if source.is_empty() || r.is_empty() {
            return None;
        }
        let scale = Affine::scale(source.width / r.width, source.height / r.height);
        let [a, b, c, d, e, f] = inverse.0;
        let (anchor, place) = if [a, b, c, d] == [1.0, 0.0, 0.0, 1.0] {
            let anchor = Point::new((r.x - e).floor(), (r.y - f).floor());
            let place = Affine::translate(anchor.x + e - r.x, anchor.y + f - r.y);
            (anchor, place)
        } else {
            (Point::ZERO, Affine::translate(-r.x, -r.y) * inverse)
        };
        let map = Affine::translate(source.x, source.y) * scale * place;
        let mut sampler = Self::new(
            &op.image,
            map,
            source,
            [ExtendMode::Pad; 2],
            op.quality,
            cache,
        )?;
        sampler.anchor = anchor;
        Some(sampler)
    }

    pub fn new(
        image: &'a Image,
        map: Affine,
        source: Rect,
        extend: [ExtendMode; 2],
        quality: Sampling,
        cache: &mut ImageCache,
    ) -> Option<Self> {
        if image.size.0 == 0 || image.size.1 == 0 || !image.has_valid_pixel_count() {
            return None;
        }
        let source = source.intersect(Rect::new(
            0.0,
            0.0,
            image.size.0 as f32,
            image.size.1 as f32,
        ))?;
        let [a, b, c, d, _, _] = map.0;
        // Largest singular value of the device-to-source Jacobian.
        let (xx, yy, xy) = (a * a + b * b, c * c + d * d, a * c + b * d);
        let footprint = ((xx + yy + ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt()) * 0.5).sqrt();
        let lod = if quality == Sampling::Linear {
            footprint.log2().max(0.0)
        } else {
            0.0
        };
        let crop = source.round_out();
        let mips = (lod > 0.001 && (crop.width > 1 || crop.height > 1))
            .then(|| mipmaps(cache, image, crop));
        let plane = |level: usize| {
            let chain = mips.as_ref();
            let mip = chain.and_then(|m| m.levels.get(level.checked_sub(1)?));
            let (size, source, origin, level) = match (mip, chain) {
                (Some(mip), Some(chain)) => {
                    let scale = (1_u64 << level) as f32;
                    let (x0, y0) = (chain.crop.x as f32, chain.crop.y as f32);
                    let source = Rect::new(
                        (source.x - x0) / scale,
                        (source.y - y0) / scale,
                        source.width / scale,
                        source.height / scale,
                    );
                    (mip.size, source, (x0, y0), level)
                }
                _ => (image.size, source, (0.0, 0.0), 0),
            };
            Plane {
                level,
                width: size.0 as usize,
                origin,
                unit: 1.0 / (1_u64 << level) as f32,
                x: Span::new(source.x, source.right(), size.0),
                y: Span::new(source.y, source.bottom(), size.1),
            }
        };
        let (planes, fraction) = match &mips {
            Some(chain) => {
                let level = lod.min(chain.levels.len() as f32);
                let low = level as usize;
                let fraction = level - low as f32;
                ([plane(low), plane(low + 1)], fraction)
            }
            None => ([plane(0), Plane::default()], 0.0),
        };
        Some(Self {
            image,
            map,
            anchor: Point::ZERO,
            source,
            extend,
            quality,
            mips,
            planes,
            fraction,
        })
    }

    /// Where `device` reads from, in image pixels.
    #[inline]
    fn map_point(&self, device: Point) -> Point {
        self.map.transform_point(Point::new(
            device.x - self.anchor.x,
            device.y - self.anchor.y,
        ))
    }

    /// Where the middle of a device pixel reads from.
    fn position(&self, x: i32, y: i32) -> Point {
        self.map_point(Point::new(x as f32 + 0.5, y as f32 + 0.5))
    }

    /// The pixels of the mip level `plane` reads.
    fn level(&self, plane: &Plane) -> &[Pixel] {
        match (&self.mips, plane.level) {
            (Some(chain), level @ 1..) => &chain.levels[level - 1].pixels,
            _ => &self.image.pixels[..],
        }
    }

    #[inline]
    pub fn sample(&self, device: Point) -> Pixel {
        let p = self.map_point(device);
        let first = &self.planes[0];
        if self.quality == Sampling::Nearest {
            return self.fetch(
                first,
                &self.image.pixels,
                p.x.floor() as i32,
                p.y.floor() as i32,
            );
        }
        let a = self.sample_plane(p, first);
        if self.fraction == 0.0 {
            rounded(a)
        } else {
            let b = self.sample_plane(p, &self.planes[1]);
            rounded(between_levels(a, b, weight(self.fraction)))
        }
    }

    /// Bilinear in integers: a fraction of the cost of four float channels and
    /// the same picture. In `1 << 24`ths of a level.
    #[inline]
    fn sample_plane(&self, p: Point, plane: &Plane) -> Lanes {
        let data = self.level(plane);
        // Each axis is looked up once for the four texels.
        let x = (p.x - plane.origin.0) * plane.unit - 0.5;
        let y = (p.y - plane.origin.1) * plane.unit - 0.5;
        let (i, j) = (x.floor() as i32, y.floor() as i32);
        let (u, v) = (weight(x - i as f32), weight(y - j as f32));
        let left = plane.x.texel(i, self.extend[0]);
        let right = plane.x.texel(i.saturating_add(1), self.extend[0]);
        let top = plane.y.texel(j, self.extend[1]) * plane.width;
        let bottom = plane.y.texel(j.saturating_add(1), self.extend[1]) * plane.width;
        blend(
            blend(lanes(data[top + left]), lanes(data[top + right]), u),
            blend(lanes(data[bottom + left]), lanes(data[bottom + right]), u),
            v,
        )
    }

    #[inline]
    fn fetch(&self, plane: &Plane, data: &[Pixel], x: i32, y: i32) -> Pixel {
        let x = plane.x.texel(x, self.extend[0]);
        let y = plane.y.texel(y, self.extend[1]);
        data[y * plane.width + x]
    }

    pub fn direct_offset(&self) -> Option<(i32, i32)> {
        let [a, b, c, d, x, y] = self.map.0;
        let (x, y) = (x - self.anchor.x, y - self.anchor.y);
        (a == 1.0
            && d == 1.0
            && b == 0.0
            && c == 0.0
            && x.fract() == 0.0
            && y.fract() == 0.0
            && self.source == full_image(self.image))
        .then_some((x as i32, y as i32))
    }
}

/// Bits of a filter weight. Twelve keep the sum of the four texels within a
/// thirtieth of a level of exact and still fit a 32 bit lane.
const WEIGHT_BITS: u32 = 12;

/// A fraction from 0 to 1 as a weight out of `1 << WEIGHT_BITS`.
#[inline]
fn weight(fraction: f32) -> u32 {
    (fraction * (1 << WEIGHT_BITS) as f32 + 0.5) as u32
}

/// A pixel as two words with a 32 bit lane for each channel: blue and red,
/// then green and alpha.
type Lanes = [u64; 2];

#[inline]
fn lanes(p: Pixel) -> Lanes {
    let p = u64::from(p);
    [
        (p & 0xff) | ((p & 0x00ff_0000) << 16),
        ((p >> 8) & 0xff) | ((p & 0xff00_0000) << 8),
    ]
}

/// `a` towards `b`, not scaled back: the result is `1 << WEIGHT_BITS` times as large.
#[inline]
fn blend(a: Lanes, b: Lanes, weight: u32) -> Lanes {
    let (rest, weight) = (u64::from((1 << WEIGHT_BITS) - weight), u64::from(weight));
    [a[0] * rest + b[0] * weight, a[1] * rest + b[1] * weight]
}

/// One mip level towards the next, both as [`blend`]ed twice. The levels first
/// give up the bits the third blend needs.
#[inline]
fn between_levels(a: Lanes, b: Lanes, weight: u32) -> Lanes {
    let cut = |v: Lanes| v.map(|x| (x >> WEIGHT_BITS) & 0x000f_ffff_000f_ffff);
    blend(cut(a), cut(b), weight)
}

/// The pixel from lanes blended twice. Every channel is rounded the same
/// monotonic way, so premultiplied colors stay premultiplied.
#[inline]
fn rounded([br, ga]: Lanes) -> Pixel {
    const HALF: u64 = 0x0080_0000_0080_0000;
    let (br, ga) = ((br + HALF) >> 24, (ga + HALF) >> 24);
    ((br & 0xff) | ((br >> 16) & 0x00ff_0000) | ((ga & 0xff) << 8) | ((ga >> 8) & 0xff00_0000))
        as u32
}

pub(crate) fn full_image(image: &Image) -> Rect {
    Rect::new(0.0, 0.0, image.size.0 as f32, image.size.1 as f32)
}

fn mipmaps(cache: &mut ImageCache, image: &Image, crop: IntRect) -> Arc<Mips> {
    let key = ImageKey(image.id, image.revision, image.size, crop);
    if let Some(chain) = cache.get(&key) {
        return Arc::clone(chain);
    }
    let mut mips: Vec<Mip> = Vec::new();
    let mut bytes = 0;
    loop {
        // A crop has its own pyramid so a minified cover image cannot pick
        // up colors from texels on the other side of a cropped edge.
        let (w, h, stride, pixels) = if let Some(level) = mips.last() {
            (
                level.size.0 as usize,
                level.size.1 as usize,
                level.size.0 as usize,
                level.pixels.as_slice(),
            )
        } else {
            let stride = image.size.0 as usize;
            let start = crop.y as usize * stride + crop.x as usize;
            (
                crop.width as usize,
                crop.height as usize,
                stride,
                &image.pixels[start..],
            )
        };
        if (w, h) == (1, 1) {
            break;
        }
        let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
        let mut next = Vec::with_capacity(nw * nh);
        for y in 0..nh {
            for x in 0..nw {
                let (x0, y0) = (x * 2, y * 2);
                let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                let a = pixels[y0 * stride + x0].to_le_bytes();
                let b = pixels[y0 * stride + x1].to_le_bytes();
                let c = pixels[y1 * stride + x0].to_le_bytes();
                let d = pixels[y1 * stride + x1].to_le_bytes();
                next.push(u32::from_le_bytes(std::array::from_fn(|i| {
                    ((u16::from(a[i]) + u16::from(b[i]) + u16::from(c[i]) + u16::from(d[i]) + 2)
                        / 4) as u8
                })));
            }
        }
        bytes += next.capacity() * size_of::<Pixel>();
        mips.push(Mip {
            size: (nw as u32, nh as u32),
            pixels: next,
        });
    }
    bytes += mips.capacity() * size_of::<Mip>();
    Arc::clone(cache.insert(key, Arc::new(Mips { crop, levels: mips }), bytes))
}

pub(crate) struct VerticalPad<'a> {
    stops: &'a [GradientStop],
    space: ColorSpace,
    y0: i32,
    t0: f32,
    dt_y: f32,
}

impl VerticalPad<'_> {
    #[inline]
    pub(crate) fn row(&self, x: i32, y: i32) -> [Pixel; 8] {
        let t = self.t0 + (y - self.y0) as f32 * self.dt_y;
        let sample = gradient_value_pad(t, self.stops, self.space);
        std::array::from_fn(|i| sample.quantize(x + i as i32, y))
    }
}

pub(crate) struct Paint<'a> {
    brush: &'a Brush,
    image: Option<ImageSampler<'a>>,
    inverse: Affine,
}

impl<'a> Paint<'a> {
    pub fn new(brush: &'a Brush, inverse: Affine, cache: &mut ImageCache) -> Self {
        let image = match brush {
            Brush::Image(pattern) => pattern.transform.inverse().and_then(|map| {
                ImageSampler::new(
                    &pattern.image,
                    map * inverse,
                    full_image(&pattern.image),
                    [pattern.extend_x, pattern.extend_y],
                    pattern.quality,
                    cache,
                )
            }),
            _ => None,
        };
        Self {
            brush,
            image,
            inverse,
        }
    }

    #[inline(always)]
    pub fn sample(&self, device: Point, x: i32, y: i32) -> Pixel {
        let p = self.inverse.transform_point(device);
        match self.brush {
            Brush::Solid(color) => color.to_premul_bgra8(),
            Brush::Linear(g) if g.extend == ExtendMode::Pad => {
                let (dx, dy) = (g.end.x - g.start.x, g.end.y - g.start.y);
                let length2 = dx * dx + dy * dy;
                let t = if length2 > 0.0 {
                    ((p.x - g.start.x) * dx + (p.y - g.start.y) * dy) / length2
                } else {
                    1.0
                };
                gradient_pad(t, &g.stops, g.space, x, y)
            }
            Brush::Radial(g)
                if g.extend == ExtendMode::Pad && g.aspect == 1.0 && g.focus.is_none() =>
            {
                let t = if g.radius > 0.0 {
                    let (dx, dy) = (p.x - g.center.x, p.y - g.center.y);
                    (dx * dx + dy * dy).sqrt() / g.radius
                } else {
                    1.0
                };
                gradient_pad(t, &g.stops, g.space, x, y)
            }
            Brush::Conic(g) if g.extend == ExtendMode::Pad => {
                let t = ((p.y - g.center.y).atan2(p.x - g.center.x) - g.start_angle)
                    .rem_euclid(TAU)
                    / TAU;
                gradient_pad(t, &g.stops, g.space, x, y)
            }
            _ => self.sample_slow(device, p, x, y),
        }
    }

    #[inline(never)]
    fn sample_slow(&self, device: Point, p: Point, x: i32, y: i32) -> Pixel {
        match self.brush {
            Brush::Solid(color) => color.to_premul_bgra8(),
            Brush::Linear(g) => {
                let (dx, dy) = (g.end.x - g.start.x, g.end.y - g.start.y);
                let length2 = dx * dx + dy * dy;
                let t = if length2 > 0.0 {
                    ((p.x - g.start.x) * dx + (p.y - g.start.y) * dy) / length2
                } else {
                    1.0
                };
                let [a, b, c, d, _, _] = self.inverse.0;
                let (dt_dx, dt_dy) = if length2 > 0.0 {
                    ((dx * a + dy * b) / length2, (dx * c + dy * d) / length2)
                } else {
                    (0.0, 0.0)
                };
                gradient_aa(t, dt_dx, dt_dy, &g.stops, g.space, g.extend, x, y)
            }
            Brush::Radial(g) if g.focus.is_some() => {
                let Some((t, slope)) = g.between_circles(p) else {
                    return 0;
                };
                if g.extend == ExtendMode::Pad {
                    return gradient_pad(t, &g.stops, g.space, x, y);
                }
                let [a, b, c, d, _, _] = self.inverse.0;
                let (dt_dx, dt_dy) = (slope.x * a + slope.y * b, slope.x * c + slope.y * d);
                gradient_aa(t, dt_dx, dt_dy, &g.stops, g.space, g.extend, x, y)
            }
            Brush::Radial(g) => {
                let rx = g.radius;
                let ry = rx * g.aspect;
                let valid = rx > 0.0 && ry > 0.0 && rx.is_finite() && ry.is_finite();
                let (dx, dy) = (p.x - g.center.x, p.y - g.center.y);
                let t = if valid {
                    if g.aspect == 1.0 {
                        (dx * dx + dy * dy).sqrt() / rx
                    } else {
                        let (ux, uy) = (dx / rx, dy / ry);
                        (ux * ux + uy * uy).sqrt()
                    }
                } else {
                    1.0
                };
                if g.extend == ExtendMode::Pad {
                    return gradient_pad(t, &g.stops, g.space, x, y);
                }
                let [a, b, c, d, _, _] = self.inverse.0;
                let (dt_dx, dt_dy) = if valid && t > 0.0 && t.is_finite() {
                    let (ux, uy) = (dx / rx, dy / ry);
                    let (gx, gy) = ((ux / t) / rx, (uy / t) / ry);
                    (gx * a + gy * b, gx * c + gy * d)
                } else {
                    (0.0, 0.0)
                };
                gradient_aa(t, dt_dx, dt_dy, &g.stops, g.space, g.extend, x, y)
            }
            Brush::Conic(g) => {
                let (dx, dy) = (p.x - g.center.x, p.y - g.center.y);
                let angle = if dx == 0.0 && dy == 0.0 {
                    0.0
                } else {
                    dy.atan2(dx)
                };
                let t = (angle - g.start_angle).rem_euclid(TAU) / TAU;
                let [a, b, c, d, _, _] = self.inverse.0;
                let len2 = dx * dx + dy * dy;
                let (dt_dx, dt_dy) = if len2 > 0.0 && len2.is_finite() {
                    let scale = 1.0 / (TAU * len2);
                    let (gx, gy) = (-dy * scale, dx * scale);
                    (gx * a + gy * b, gx * c + gy * d)
                } else {
                    (0.0, 0.0)
                };
                gradient_aa(t, dt_dx, dt_dy, &g.stops, g.space, g.extend, x, y)
            }
            Brush::Image(_) => self
                .image
                .as_ref()
                .map_or(0, |sampler| sampler.sample(device)),
        }
    }

    pub fn vertical_pad_span(&self, rect: IntRect) -> Option<VerticalPad<'_>> {
        let Brush::Linear(g) = self.brush else {
            return None;
        };
        if g.extend != ExtendMode::Pad {
            return None;
        }
        let [a, b, c, d, e, f] = self.inverse.0;
        if a * (g.end.x - g.start.x) != 0.0 || b * (g.end.y - g.start.y) != 0.0 {
            return None;
        }
        let (dx, dy) = (g.end.x - g.start.x, g.end.y - g.start.y);
        let length2 = dx * dx + dy * dy;
        let _ = (rect, c, d, e, f);
        let (t0, dt_y) = if length2 > 0.0 {
            let py0 = d * (rect.y as f32 + 0.5) + f;
            let px0 = c * (rect.y as f32 + 0.5) + e;
            let t0 = ((px0 - g.start.x) * dx + (py0 - g.start.y) * dy) / length2;
            let dt_y = (c * dx + d * dy) / length2;
            (t0, dt_y)
        } else {
            (1.0, 0.0)
        };
        Some(VerticalPad {
            stops: &g.stops,
            space: g.space,
            y0: rect.y,
            t0,
            dt_y,
        })
    }

    pub fn vertical_row(&self, device: Point, x: i32, y: i32) -> [Pixel; 8] {
        let Brush::Linear(g) = self.brush else {
            return [0; 8];
        };
        let p = self.inverse.transform_point(device);
        let (dx, dy) = (g.end.x - g.start.x, g.end.y - g.start.y);
        let length2 = dx * dx + dy * dy;
        let t = if length2 > 0.0 {
            ((p.x - g.start.x) * dx + (p.y - g.start.y) * dy) / length2
        } else {
            1.0
        };
        if g.extend != ExtendMode::Pad {
            return self.vertical_row_aa(g, t, dx, dy, length2, x, y);
        }
        let sample = gradient_value_pad(t, &g.stops, g.space);
        std::array::from_fn(|i| sample.quantize(x + i as i32, y))
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn vertical_row_aa(
        &self,
        g: &mara_scene::LinearGradient,
        t: f32,
        dx: f32,
        dy: f32,
        length2: f32,
        x: i32,
        y: i32,
    ) -> [Pixel; 8] {
        let [_, _, c, d, _, _] = self.inverse.0;
        let dt_dy = if length2 > 0.0 {
            (dx * c + dy * d) / length2
        } else {
            0.0
        };
        std::array::from_fn(|i| {
            gradient_aa(t, 0.0, dt_dy, &g.stops, g.space, g.extend, x + i as i32, y)
        })
    }

    pub fn is_vertical_gradient(&self) -> bool {
        if let Brush::Linear(g) = self.brush {
            let [a, b, _, _, _, _] = self.inverse.0;
            // Each term must vanish on its own. A cancellation between
            // nonzero terms could vary with device x at floating point precision.
            a * (g.end.x - g.start.x) == 0.0 && b * (g.end.y - g.start.y) == 0.0
        } else {
            false
        }
    }

    pub fn solid(&self) -> Option<Pixel> {
        match self.brush {
            Brush::Solid(c) => Some(c.to_premul_bgra8()),
            _ => None,
        }
    }
}

fn gradient(
    t: f32,
    stops: &[GradientStop],
    space: ColorSpace,
    extend: ExtendMode,
    x: i32,
    y: i32,
) -> Pixel {
    gradient_value(t, stops, space, extend).quantize(x, y)
}

enum GradientValue {
    Exact(Pixel),
    Dither([f32; 4]),
}

fn gradient_value(
    t: f32,
    stops: &[GradientStop],
    space: ColorSpace,
    extend: ExtendMode,
) -> GradientValue {
    let Some((first, last)) = stops.first().zip(stops.last()) else {
        return GradientValue::Exact(0);
    };
    if !t.is_finite() {
        return GradientValue::Exact(last.color.to_premul_bgra8());
    }
    let period = last.offset - first.offset;
    let t = match extend {
        ExtendMode::Pad => t,
        _ if period <= 0.0 || !period.is_finite() => {
            return GradientValue::Exact(last.color.to_premul_bgra8());
        }
        ExtendMode::Repeat => first.offset + euclid(t - first.offset, period),
        ExtendMode::Reflect => {
            let phase = euclid(t - first.offset, 2.0 * period);
            first.offset + phase.min(2.0 * period - phase)
        }
    };
    let hi = stops.partition_point(|stop| stop.offset <= t);
    if hi == 0 {
        return GradientValue::Exact(first.color.to_premul_bgra8());
    }
    if hi == stops.len() {
        return GradientValue::Exact(last.color.to_premul_bgra8());
    }
    let (a, b) = (stops[hi - 1], stops[hi]);
    let delta = b.offset - a.offset;
    if delta <= 0.0 || delta.is_nan() {
        return GradientValue::Exact(a.color.to_premul_bgra8());
    }
    let u = (t - a.offset) / delta;
    if u == 0.0 || a.color == b.color {
        return GradientValue::Exact(a.color.to_premul_bgra8());
    }
    GradientValue::Dither(match space {
        ColorSpace::Srgb => lerp(premul(a.color), premul(b.color), u),
        ColorSpace::Oklch => oklch_ramp(a.color, b.color, u),
    })
}

const RAMP: usize = 1024;

/// A finished Oklch mix of two colors: their premultiplied values at even steps.
type Ramp = (Color, Color, Box<[[f32; 4]]>);

thread_local! {
    static RAMPS: std::cell::RefCell<Vec<Ramp>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// [`Color::mix_oklch`], premultiplied. Its powers and roots are far too slow to run for every
/// pixel, so the last few pairs of colors are tabulated and read with linear interpolation,
/// which stays well below one step of a byte.
fn oklch_ramp(a: Color, b: Color, u: f32) -> [f32; 4] {
    with_ramp(a, b, |steps| {
        let at = u.clamp(0.0, 1.0) * RAMP as f32;
        let low = (at as usize).min(RAMP - 1);
        lerp(steps[low], steps[low + 1], at - low as f32)
    })
}

/// Hands the table for a pair of colors to `read`.
fn with_ramp<R>(a: Color, b: Color, read: impl FnOnce(&[[f32; 4]]) -> R) -> R {
    RAMPS.with_borrow_mut(|ramps| {
        let found = ramps.iter().position(|r| r.0 == a && r.1 == b);
        let index = found.unwrap_or_else(|| {
            if ramps.len() == 8 {
                ramps.remove(0);
            }
            let steps = (0..=RAMP)
                .map(|i| premul(a.mix_oklch(b, i as f32 / RAMP as f32)))
                .collect();
            ramps.push((a, b, steps));
            ramps.len() - 1
        });
        read(&ramps[index].2)
    })
}

#[inline]
fn euclid(v: f32, m: f32) -> f32 {
    if m <= 0.0 || !m.is_finite() || !v.is_finite() {
        return 0.0;
    }
    let q = (v / m).floor();
    if !q.is_finite() {
        return 0.0;
    }
    let r = v - m * q;
    if r >= m || r < 0.0 { 0.0 } else { r }
}

fn half_plane(distance: f32, x: f32, y: f32) -> f32 {
    let a = x.max(y);
    let b = x.min(y);
    let t = (a + b) * 0.5 - distance.abs();
    let tail = if a == 0.0 || t <= 0.0 {
        0.0
    } else if t < b {
        t * t / (2.0 * a * b)
    } else {
        (t - b * 0.5) / a
    };
    if distance <= 0.0 { 1.0 - tail } else { tail }
}

#[inline(always)]
fn gradient_pad(t: f32, stops: &[GradientStop], space: ColorSpace, x: i32, y: i32) -> Pixel {
    gradient_value_pad(t, stops, space).quantize(x, y)
}

#[inline(always)]
fn gradient_value_pad(t: f32, stops: &[GradientStop], space: ColorSpace) -> GradientValue {
    let Some((first, last)) = stops.first().zip(stops.last()) else {
        return GradientValue::Exact(0);
    };
    let hi = stops.partition_point(|stop| stop.offset <= t);
    if hi == 0 {
        return GradientValue::Exact(first.color.to_premul_bgra8());
    }
    if hi == stops.len() {
        return GradientValue::Exact(last.color.to_premul_bgra8());
    }
    let (a, b) = (stops[hi - 1], stops[hi]);
    let u = (t - a.offset) / (b.offset - a.offset);
    if u == 0.0 || a.color == b.color {
        return GradientValue::Exact(a.color.to_premul_bgra8());
    }
    GradientValue::Dither(match space {
        ColorSpace::Srgb => lerp(premul(a.color), premul(b.color), u),
        ColorSpace::Oklch => oklch_ramp(a.color, b.color, u),
    })
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn gradient_aa(
    t: f32,
    dt_dx: f32,
    dt_dy: f32,
    stops: &[GradientStop],
    space: ColorSpace,
    extend: ExtendMode,
    x: i32,
    y: i32,
) -> Pixel {
    let Some((first, last)) = stops.first().zip(stops.last()) else {
        return 0;
    };
    let period = last.offset - first.offset;
    if period <= 0.0 || !period.is_finite() || !t.is_finite() {
        return last.color.to_premul_bgra8();
    }
    let dx = dt_dx.abs();
    let dy = dt_dy.abs();
    let span = 0.5 * (dx + dy);
    if !span.is_finite() {
        return last.color.to_premul_bgra8();
    }
    if period <= dx + dy {
        let mut sum = [0.0f32; 4];
        for pair in stops.windows(2) {
            let dt = (pair[1].offset - pair[0].offset).max(0.0);
            if dt > 0.0 && dt.is_finite() {
                let pa = premul(pair[0].color);
                let pb = premul(pair[1].color);
                for c in 0..4 {
                    sum[c] += 0.5 * (pa[c] + pb[c]) * dt;
                }
            }
        }
        for c in &mut sum {
            *c /= period;
        }
        return pack_premul(sum);
    }
    let phase = match extend {
        ExtendMode::Repeat => euclid(t - first.offset, period),
        ExtendMode::Reflect => {
            let raw = euclid(t - first.offset, 2.0 * period);
            raw.min(2.0 * period - raw)
        }
        ExtendMode::Pad => return gradient(t, stops, space, extend, x, y),
    };
    let tw = first.offset + phase;
    let base = gradient_value(tw, stops, space, ExtendMode::Pad);
    if span == 0.0 {
        return base.quantize(x, y);
    }
    let base_f = || match base {
        GradientValue::Exact(p) => channels(p),
        GradientValue::Dither(v) => v,
    };
    // Smooth the wrap-around discontinuity of Repeat gradients.
    if extend == ExtendMode::Repeat && first.color != last.color {
        if phase < span {
            let w = half_plane(-phase, dx, dy);
            return pack_premul(lerp(premul(last.color), base_f(), w));
        }
        if period - phase < span {
            let w = half_plane(phase - period, dx, dy);
            return pack_premul(lerp(premul(first.color), base_f(), w));
        }
    }
    let hi = stops.partition_point(|stop| stop.offset <= tw);
    if hi >= 2 {
        let mut l = hi - 1;
        let edge = stops[l].offset;
        if tw - edge < span {
            while l > 0 && stops[l - 1].offset == edge {
                l -= 1;
            }
            if l < hi - 1 && stops[l].color != stops[hi - 1].color {
                let w = half_plane(edge - tw, dx, dy);
                return pack_premul(lerp(premul(stops[l].color), base_f(), w));
            }
        }
    }
    if hi + 1 < stops.len() {
        let edge = stops[hi].offset;
        if edge - tw < span {
            let mut r = hi;
            while r + 1 < stops.len() && stops[r + 1].offset == edge {
                r += 1;
            }
            if r > hi && stops[hi].color != stops[r].color {
                let w = half_plane(tw - edge, dx, dy);
                return pack_premul(lerp(premul(stops[r].color), base_f(), w));
            }
        }
    }
    base.quantize(x, y)
}

fn pack_premul([b, g, r, a]: [f32; 4]) -> Pixel {
    let alpha = crate::pixel::byte(a);
    let ch = |v: f32| crate::pixel::byte(v).min(alpha);
    u32::from_le_bytes([ch(b), ch(g), ch(r), alpha])
}

/// The order in which a dithered step reaches the pixels of an eight pixel tile.
const BAYER: [u8; 64] = [
    0, 48, 12, 60, 3, 51, 15, 63, 32, 16, 44, 28, 35, 19, 47, 31, 8, 56, 4, 52, 11, 59, 7, 55, 40,
    24, 36, 20, 43, 27, 39, 23, 2, 50, 14, 62, 1, 49, 13, 61, 34, 18, 46, 30, 33, 17, 45, 29, 10,
    58, 6, 54, 9, 57, 5, 53, 42, 26, 38, 22, 41, 25, 37, 21,
];

impl GradientValue {
    fn quantize(&self, x: i32, y: i32) -> Pixel {
        let [blue, green, red, alpha] = match *self {
            Self::Exact(pixel) => return pixel,
            Self::Dither(values) => values,
        };
        let bias = (f32::from(BAYER[(y as usize & 7) * 8 + (x as usize & 7)]) + 0.5) / 64.0;
        let a = crate::pixel::byte(alpha);
        let quantize = |v: f32| ((v.clamp(0.0, 1.0) * 255.0 + bias) as u8).min(a);
        u32::from_le_bytes([quantize(blue), quantize(green), quantize(red), a])
    }
}

fn premul(c: Color) -> [f32; 4] {
    let a = c.a.clamp(0.0, 1.0);
    [
        c.b.clamp(0.0, 1.0) * a,
        c.g.clamp(0.0, 1.0) * a,
        c.r.clamp(0.0, 1.0) * a,
        a,
    ]
}

pub(crate) fn brush_coverage(pixel: Pixel, luminance: bool) -> f32 {
    if luminance {
        let c = crate::pixel::straight(pixel);
        c.luminance() * c.a
    } else {
        channels(pixel)[3]
    }
}

#[cfg(test)]
mod tests {
    use super::{between_levels, blend, lanes, oklch_ramp, premul, rounded};

    #[test]
    fn tabulated_oklch_mix_matches_the_exact_one() {
        use mara_types::Color;
        let pairs = [
            (Color::hex(0x1b2a6b), Color::hex(0xffc653)),
            (Color::hex(0x00ff00), Color::hex(0xff00ff)),
            (Color::hex(0x202020).with_alpha(0.0), Color::WHITE),
        ];
        for (a, b) in pairs {
            for i in 0..=5000 {
                let u = i as f32 / 5000.0;
                let (got, exact) = (oklch_ramp(a, b, u), premul(a.mix_oklch(b, u)));
                for c in 0..4 {
                    // Under one byte step even at the kinks where a channel leaves the gamut.
                    assert!(
                        (got[c] - exact[c]).abs() < 1.0 / 255.0,
                        "{u}: {got:?} {exact:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn filtering_matches_exact_arithmetic_and_stays_premultiplied() {
        // Premultiplied texels, among them both extremes.
        let near = [0xff10_80f0u32, 0x8040_2001, 0x0000_0000, 0xffff_ffff];
        let far = [0x8080_4000u32, 0x0100_0001, 0xffff_ffff, 0x0000_0000];
        let sample = |t: [u32; 4], u, v| {
            let [a, b, c, d] = t.map(lanes);
            blend(blend(a, b, u), blend(c, d, u), v)
        };
        let exact = |t: [u32; 4], i: usize, u: f64, v: f64| {
            let [a, b, c, d] = t.map(|t| f64::from(t.to_le_bytes()[i]));
            let (top, bottom) = (a + (b - a) * u, c + (d - c) * u);
            top + (bottom - top) * v
        };
        // Half a level for rounding and a hair for the bits cut between levels.
        let near_enough = |got: u8, exact: f64| (f64::from(got) - exact).abs() <= 0.5001;
        for u in (0..=4096u32).step_by(128) {
            for v in (0..=4096u32).step_by(64) {
                for w in [0u32, 1, 1000, 4095, 4096] {
                    let one = rounded(sample(near, u, v)).to_le_bytes();
                    let two = between_levels(sample(near, u, v), sample(far, u, v), w);
                    let two = rounded(two).to_le_bytes();
                    let [u, v, w] = [u, v, w].map(|x| f64::from(x) / 4096.0);
                    for i in 0..4 {
                        let a = exact(near, i, u, v);
                        let b = exact(far, i, u, v);
                        assert!(near_enough(one[i], a), "{u} {v} {i}");
                        assert!(near_enough(two[i], a + (b - a) * w), "{u} {v} {w} {i}");
                    }
                    for p in [one, two] {
                        assert!(p[..3].iter().all(|&c| c <= p[3]), "{u} {v} {w} {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "run explicitly to benchmark existing gradient fills"]
    fn benchmark_gradient_fills() {
        use crate::{CpuRenderer, Damage, GlyphSource, Target};
        use mara_scene::{
            ColorSpace, GradientStop, LinearGradient, Op, RadialGradient, RectOp, Scene, Shape,
        };
        use mara_types::{Color, Point, Rect};
        use std::sync::Arc;
        use std::time::Instant;

        struct NoGlyphs;
        impl GlyphSource for NoGlyphs {
            fn rasterize(&mut self, _: &mara_scene::GlyphKey) -> Option<mara_scene::GlyphBitmap> {
                None
            }
        }

        let (w, h) = (512u32, 512u32);
        let stops = [
            GradientStop::new(0.0, Color::hex(0x164570)),
            GradientStop::new(0.5, Color::hex(0x85dbc9)),
            GradientStop::new(1.0, Color::hex(0xe8ba75)),
        ];
        let scenes = [
            (
                "linear_srgb",
                mara_scene::Brush::Linear(Arc::new(LinearGradient::new(
                    Point::new(0.0, 0.0),
                    Point::new(512.0, 384.0),
                    stops,
                ))),
            ),
            (
                "radial_circle_srgb",
                mara_scene::Brush::Radial(Arc::new(RadialGradient::new(
                    Point::new(256.0, 256.0),
                    300.0,
                    stops,
                ))),
            ),
            ("linear_oklch", {
                let mut g =
                    LinearGradient::new(Point::new(0.0, 0.0), Point::new(512.0, 384.0), stops);
                g.space = ColorSpace::Oklch;
                mara_scene::Brush::Linear(Arc::new(g))
            }),
        ];

        eprintln!(
            "sizes: Brush={} Linear={} Radial={} Conic={} Stop={}",
            size_of::<mara_scene::Brush>(),
            size_of::<LinearGradient>(),
            size_of::<RadialGradient>(),
            size_of::<mara_scene::ConicGradient>(),
            size_of::<GradientStop>(),
        );

        let mut buf = vec![0u32; (w * h) as usize];
        let mut renderer = CpuRenderer::new();
        for (name, brush) in scenes {
            let mut scene = Scene::new((w, h), Color::WHITE);
            scene.push(Op::Rect(RectOp::new(
                Shape::rect(Rect::new(0.0, 0.0, w as f32, h as f32)),
                brush,
            )));
            let mut target = Target::new(&mut buf, w, h);
            renderer.render(&scene, &Damage::Full, &mut NoGlyphs, &mut target);
            let mut samples = Vec::with_capacity(7);
            for _ in 0..7 {
                let start = Instant::now();
                let mut target = Target::new(&mut buf, w, h);
                renderer.render(&scene, &Damage::Full, &mut NoGlyphs, &mut target);
                samples.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            samples.sort_by(f64::total_cmp);
            eprintln!(
                "bench {name}: median={:.3}ms min={:.3}ms max={:.3}ms (n=7)",
                samples[3], samples[0], samples[6]
            );
        }
    }
}
