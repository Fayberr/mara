use crate::ClipContext;
use crate::brush::Paint;
use crate::pixel::{byte, mul255, over, scale, straight};
use crate::storage::{Cache, Surface, bounds, intersect, point};
use mara_scene::{FixedSize, GlyphBitmap, GlyphFormat, GlyphKey, GlyphMode, GlyphRun, GlyphSource};
use mara_types::{Affine, Point, Rect};
use rustc_hash::FxHashMap;
use std::sync::{Arc, OnceLock};

pub(crate) type GlyphCache = Cache<GlyphKey, Option<Arc<GlyphBitmap>>>;
pub(crate) type Snapshot = FxHashMap<GlyphKey, Option<Arc<GlyphBitmap>>>;

pub(crate) enum Glyphs<'a> {
    Source(&'a mut dyn GlyphSource),
    Snapshot(&'a Snapshot),
}

impl Glyphs<'_> {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<Arc<GlyphBitmap>> {
        match self {
            Self::Source(source) => source.rasterize(key).filter(valid).map(Arc::new),
            Self::Snapshot(map) => map.get(key).cloned().flatten(),
        }
    }
}

fn raster_scale(run: &GlyphRun) -> (bool, f32) {
    let [a, b, c, d, _, _] = run.transform.0;
    let axis = b == 0.0 && c == 0.0 && a > 0.0 && a == d;
    let scale = if axis {
        a
    } else {
        (a * a + b * b).max(c * c + d * d).sqrt()
    };
    (axis, scale)
}

/// The quarter pixel a glyph origin falls in. Halves round up on both sides of
/// zero, so a run moved by whole pixels keeps its rasters.
fn quarter_of(x: f32) -> i32 {
    (x * 4.0 + 0.5).floor() as i32
}

/// The pixel row of a baseline, rounded the same way.
fn row_of(y: f32) -> f32 {
    (y + 0.5).floor()
}

fn raster_key(
    run: &GlyphRun,
    id: u32,
    axis: bool,
    opaque: bool,
    size: FixedSize,
    quarter: i32,
) -> GlyphKey {
    let mode = if axis && opaque {
        GlyphMode::Lcd
    } else {
        GlyphMode::Gray
    };
    let subpixel = if axis { quarter.rem_euclid(4) as u8 } else { 0 };
    run.glyph_key(id, size, subpixel, mode)
}

/// The raster for `key`, from the cache or made now. A hit is one lookup.
fn cached(
    cache: &mut GlyphCache,
    key: &GlyphKey,
    source: &mut Glyphs<'_>,
) -> Option<Arc<GlyphBitmap>> {
    if let Some(bitmap) = cache.get(key) {
        return bitmap.clone();
    }
    let bitmap = source.rasterize(key);
    let bytes = bitmap.as_ref().map_or(0, |b| b.data.capacity()) + size_of_val(key.coords.as_ref());
    cache.insert(key.clone(), bitmap, bytes).clone()
}

pub(crate) fn capture(
    run: &GlyphRun,
    opaque: bool,
    cache: &mut GlyphCache,
    source: &mut Glyphs<'_>,
    snapshot: &mut Snapshot,
) {
    let (axis, scale) = raster_scale(run);
    let size = FixedSize::from_px(run.size * scale);
    if size.0 == 0 || !scale.is_finite() || run.transform.inverse().is_none() {
        return;
    }
    for g in run.glyphs.iter() {
        let device = run.transform.transform_point(Point::new(g.x, g.y));
        if device.x.is_finite() && device.y.is_finite() {
            let key = raster_key(run, g.id, axis, opaque, size, quarter_of(device.x));
            snapshot
                .entry(key.clone())
                .or_insert_with(|| cached(cache, &key, source));
        }
    }
}

impl crate::CpuRenderer {
    /// Glyph bearings and advances can extend beyond the positioned origin.
    /// Prove the whole run against the image before choosing a raster mode.
    pub(crate) fn glyphs_inside(
        &mut self,
        run: &GlyphRun,
        proof: mara_types::IntRect,
        source: &mut Glyphs<'_>,
    ) -> bool {
        let (axis, scale) = raster_scale(run);
        if !axis || !scale.is_finite() {
            return false;
        }
        let size = FixedSize::from_px(run.size * scale);
        run.glyphs.iter().all(|g| {
            let px = run.transform.transform_point(Point::new(g.x, g.y));
            if !px.x.is_finite() || !px.y.is_finite() {
                return false;
            }
            // Avoid LCD requests when a glyph baseline is already outside.
            if px.x < proof.x as f32
                || px.x > proof.right() as f32
                || px.y < proof.y as f32
                || px.y > proof.bottom() as f32
            {
                return false;
            }
            let quarter = quarter_of(px.x);
            let key = raster_key(run, g.id, axis, true, size, quarter);
            let bitmap = match source {
                Glyphs::Snapshot(snapshot) => snapshot.get(&key).cloned().flatten(),
                Glyphs::Source(_) => cached(&mut self.glyph_cache, &key, source),
            };
            bitmap.is_some_and(|b| {
                let x = i64::from(quarter.div_euclid(4)) + i64::from(b.left);
                let y = i64::from(row_of(px.y) as i32) - i64::from(b.top);
                x >= i64::from(proof.x)
                    && y >= i64::from(proof.y)
                    && x + i64::from(b.width) <= i64::from(proof.right())
                    && y + i64::from(b.height) <= i64::from(proof.bottom())
            })
        })
    }

    pub(crate) fn glyphs(
        &mut self,
        run: &GlyphRun,
        dst: &mut Surface<'_>,
        clip: ClipContext<'_>,
        source: &mut Glyphs<'_>,
        opaque: bool,
    ) {
        let (axis, raster_scale) = raster_scale(run);
        let size = FixedSize::from_px(run.size * raster_scale);
        if size.0 == 0 || !raster_scale.is_finite() {
            return;
        }

        let Some(inverse) = run.transform.inverse() else {
            return;
        };
        let paint = Paint::new(&run.brush, inverse, &mut self.images);
        let solid = paint.solid();
        let lut = solid.map(|p| contrast_lut(straight(p).luminance()));
        // How far ink can reach from a glyph's origin: the same allowance the
        // damage tracker makes, so a glyph beyond it cannot touch the clip and
        // needs no cache lookup.
        let near = axis.then(|| {
            let ems = 4.0 * run.size.abs() + 2.0;
            let (x, y) = (
                ems * (1.0 + run.skew.abs()) * raster_scale,
                ems * raster_scale,
            );
            let c = clip.rect;
            (
                c.x as f32 - x..c.right() as f32 + x,
                c.y as f32 - y..c.bottom() as f32 + y,
            )
        });
        for g in run.glyphs.iter() {
            let origin = Point::new(g.x, g.y);
            let device = run.transform.transform_point(origin);
            if !device.x.is_finite() || !device.y.is_finite() {
                continue;
            }
            if let Some((across, down)) = &near
                && (!across.contains(&device.x) || !down.contains(&device.y))
            {
                continue;
            }
            let quarter = quarter_of(device.x);
            let position = Point::new(quarter.div_euclid(4) as f32, row_of(device.y));
            let key = raster_key(run, g.id, axis, opaque, size, quarter);
            let mode = key.mode;
            let bitmap = match source {
                Glyphs::Snapshot(snapshot) => snapshot.get(&key).cloned().flatten(),
                Glyphs::Source(_) => cached(&mut self.glyph_cache, &key, source),
            };
            let Some(bitmap) = bitmap else {
                continue;
            };
            let t = if axis {
                Affine::translate(
                    position.x + bitmap.left as f32,
                    position.y - bitmap.top as f32,
                )
            } else {
                run.transform
                    * Affine::translate(
                        origin.x + bitmap.left as f32 / raster_scale,
                        origin.y - bitmap.top as f32 / raster_scale,
                    )
                    * Affine::scale(raster_scale.recip(), raster_scale.recip())
            };
            let Some(bitmap_inverse) = t.inverse() else {
                continue;
            };
            let r = Rect::new(0.0, 0.0, bitmap.width as f32, bitmap.height as f32);
            let shown = t.transform_rect(if axis { r } else { r.outset(0.5) });
            let rect = intersect(clip.rect, bounds(shown));
            if rect.is_empty() {
                continue;
            }
            // Most text stands where every clip covers it whole.
            let clear = clip.node.is_none()
                || (rect.y..rect.bottom()).all(|y| {
                    let (from, to) = clip.full_span(y);
                    from <= rect.x && rect.right() <= to
                });
            let clip = if clear {
                ClipContext::new(clip.rect)
            } else {
                clip
            };
            if axis
                && clip.node.is_none()
                && let (Some(color), Some(lut)) = (solid, lut)
            {
                solid_aligned(dst, rect, &bitmap, t, mode, color, lut);
                continue;
            }
            for y in rect.y..rect.bottom() {
                let (full_from, full_to) = clip.full_span(y);
                for (i, dst) in dst.row_mut(rect.x, y, rect.width).iter_mut().enumerate() {
                    let x = rect.x + i as i32;
                    let p = point(x, y);
                    let local = bitmap_inverse.transform_point(p);
                    let coverage = if x >= full_from && x < full_to {
                        255
                    } else {
                        byte(clip.cover(x, y))
                    };
                    if coverage == 0 {
                        continue;
                    }
                    if bitmap.format == GlyphFormat::Bgra {
                        let c = sample(&bitmap, local, axis);
                        *dst = over(scale(u32::from_le_bytes(c), coverage), *dst);
                        continue;
                    }

                    let b = sample(&bitmap, local, axis);
                    if b[0] | b[1] | b[2] == 0 {
                        continue;
                    }
                    let color = solid.unwrap_or_else(|| paint.sample(p, x, y));
                    let luminance = || straight(color).luminance();
                    let correct = |v: u8| {
                        lut.as_ref()
                            .map_or_else(|| contrast(v, luminance()), |lut| lut[v as usize])
                    };
                    if bitmap.format == GlyphFormat::Lcd && mode == GlyphMode::Lcd {
                        let src = color.to_le_bytes();
                        let mut out = dst.to_le_bytes();
                        for (i, channel) in out[..3].iter_mut().enumerate() {
                            let mask = mul255(u16::from(correct(b[2 - i])), u16::from(coverage));
                            *channel = (mul255(u16::from(src[i]), mask)
                                + mul255(
                                    u16::from(*channel),
                                    255 - mul255(u16::from(src[3]), mask),
                                )) as u8;
                        }
                        *dst = u32::from_le_bytes(out);
                    } else {
                        let a = ((u16::from(b[0]) + 2 * u16::from(b[1]) + u16::from(b[2]) + 2) / 4)
                            as u8;
                        let a = mul255(u16::from(correct(a)), u16::from(coverage)) as u8;
                        *dst = over(scale(color, a), *dst);
                    }
                }
            }
        }
    }
}

fn solid_aligned(
    dst: &mut Surface<'_>,
    rect: mara_types::IntRect,
    bitmap: &GlyphBitmap,
    t: Affine,
    mode: GlyphMode,
    color: u32,
    lut: &[u8; 256],
) {
    let count = channel_count(bitmap.format);
    let stride = bitmap.width as usize * count;
    let x = (rect.x - t.0[4] as i32) as usize * count;
    let y0 = t.0[5] as i32;
    let src_color = color.to_le_bytes().map(u16::from);
    for y in rect.y..rect.bottom() {
        let start = (y - y0) as usize * stride + x;
        let src = &bitmap.data[start..start + rect.width as usize * count];
        let out = dst.row_mut(rect.x, y, rect.width);
        match bitmap.format {
            GlyphFormat::A8 => {
                // Most of a glyph's box is empty or solid, and the table keeps
                // both ends where they are.
                let opaque = color >> 24 == 255;
                for (d, &a) in out.iter_mut().zip(src) {
                    match a {
                        0 => {}
                        255 if opaque => *d = color,
                        _ => *d = over(scale(color, lut[a as usize]), *d),
                    }
                }
            }
            GlyphFormat::Lcd if mode == GlyphMode::Lcd => {
                for (d, &[r, g, b]) in out.iter_mut().zip(src.as_chunks::<3>().0) {
                    if r | g | b == 0 {
                        continue;
                    }
                    let mut channels = d.to_le_bytes();
                    for (i, a) in [b, g, r].into_iter().enumerate() {
                        let m = u16::from(lut[a as usize]);
                        channels[i] = (mul255(src_color[i], m)
                            + mul255(u16::from(channels[i]), 255 - mul255(src_color[3], m)))
                            as u8;
                    }
                    *d = u32::from_le_bytes(channels);
                }
            }
            GlyphFormat::Lcd => {
                for (d, &[r, g, b]) in out.iter_mut().zip(src.as_chunks::<3>().0) {
                    let a = (u16::from(r) + 2 * u16::from(g) + u16::from(b) + 2) / 4;
                    *d = over(scale(color, lut[a as usize]), *d);
                }
            }
            GlyphFormat::Bgra => {
                for (d, &p) in out.iter_mut().zip(src.as_chunks::<4>().0) {
                    *d = over(u32::from_le_bytes(p), *d);
                }
            }
        }
    }
}

fn valid(b: &GlyphBitmap) -> bool {
    (u64::from(b.width) * u64::from(b.height)).checked_mul(channel_count(b.format) as u64)
        == Some(b.data.len() as u64)
}

fn channel_count(format: GlyphFormat) -> usize {
    match format {
        GlyphFormat::A8 => 1,
        GlyphFormat::Lcd => 3,
        GlyphFormat::Bgra => 4,
    }
}

fn sample(b: &GlyphBitmap, p: Point, aligned: bool) -> [u8; 4] {
    let count = channel_count(b.format);
    let at = |x: i32, y: i32| {
        if x < 0 || y < 0 || x as u32 >= b.width || y as u32 >= b.height {
            return [0; 4];
        }
        let start = (y as usize * b.width as usize + x as usize) * count;
        let data = &b.data[start..start + count];
        match b.format {
            GlyphFormat::A8 => [data[0]; 4],
            GlyphFormat::Lcd => [data[0], data[1], data[2], 0],
            GlyphFormat::Bgra => [data[0], data[1], data[2], data[3]],
        }
    };
    if aligned {
        return at(p.x.floor() as i32, p.y.floor() as i32);
    }
    let (x, y) = (p.x - 0.5, p.y - 0.5);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (x - i as f32, y - j as f32);
    let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
    std::array::from_fn(|i| {
        let top = f32::from(a[i]) * (1.0 - u) + f32::from(b[i]) * u;
        let bottom = f32::from(c[i]) * (1.0 - u) + f32::from(d[i]) * u;
        (top * (1.0 - v) + bottom * v + 0.5) as u8
    })
}

fn contrast_lut(luminance: f32) -> &'static [u8; 256] {
    // A luminance-dependent coverage transfer keeps light-on-dark stems
    // from losing weight. The curve only changes partially covered pixels.
    // Quantizing luminance keeps the glyph loops to one lookup per channel.
    static TABLE: OnceLock<[[u8; 256]; 65]> = OnceLock::new();
    let index = (luminance.clamp(0.0, 1.0) * 64.0 + 0.5) as usize;
    &TABLE.get_or_init(|| {
        std::array::from_fn(|level| {
            let gamma = 0.86 - 0.18 * level as f32 / 64.0;
            std::array::from_fn(|a| byte((a as f32 / 255.0).powf(gamma)))
        })
    })[index]
}

fn contrast(a: u8, luminance: f32) -> u8 {
    contrast_lut(luminance)[a as usize]
}

#[cfg(test)]
mod tests {
    use super::contrast_lut;

    #[test]
    fn coverage_correction_preserves_endpoints_and_lifts_light_text() {
        let dark = contrast_lut(0.0);
        let light = contrast_lut(1.0);
        assert_eq!((dark[0], light[0], dark[255], light[255]), (0, 0, 255, 255));
        assert!(dark.is_sorted() && light.is_sorted());
        assert!(light[128] > dark[128] + 15);
    }
}
