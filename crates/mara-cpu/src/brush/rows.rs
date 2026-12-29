//! Upright pictures a row at a time. Where a device column reads from does not
//! depend on the row, so it is worked out once per column instead of once per
//! pixel: the same arithmetic as [`ImageSampler::sample`], and the same pixels.

use super::{ImageSampler, Lanes, Plane, between_levels, blend, lanes, rounded, weight};
use crate::pixel::Pixel;
use mara_scene::Sampling;
use mara_types::{IntRect, Point};

/// Where one device column reads on one mip level.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Column {
    left: u32,
    right: u32,
    weight: u32,
}

/// The columns of one picture and the row sampled last, kept by the renderer so
/// that drawing a picture does not allocate.
#[derive(Debug, Default)]
pub(crate) struct RowBuffer {
    columns: Vec<Column>,
    pixels: Vec<Pixel>,
}

impl RowBuffer {
    pub fn bytes(&self) -> usize {
        self.columns.capacity() * size_of::<Column>() + self.pixels.capacity() * size_of::<Pixel>()
    }
}

/// Samples `area` of an upright picture row by row.
pub(crate) struct Rows<'s, 'a> {
    sampler: &'s ImageSampler<'a>,
    buffer: &'s mut RowBuffer,
    area: IntRect,
    /// The row in the buffer.
    y: Option<i32>,
}

impl<'s, 'a> Rows<'s, 'a> {
    /// `None` for a picture that is turned or skewed, or sampled nearest.
    pub fn new(
        sampler: &'s ImageSampler<'a>,
        area: IntRect,
        buffer: &'s mut RowBuffer,
    ) -> Option<Self> {
        let [_, b, c, ..] = sampler.map.0;
        if b != 0.0 || c != 0.0 || sampler.quality == Sampling::Nearest || area.is_empty() {
            return None;
        }
        let planes = 1 + usize::from(sampler.fraction != 0.0);
        buffer.columns.clear();
        for plane in &sampler.planes[..planes] {
            buffer.columns.extend((area.x..area.right()).map(|x| {
                let p = sampler.position(x, area.y);
                let x = (p.x - plane.origin.0) * plane.unit - 0.5;
                let i = x.floor() as i32;
                Column {
                    left: plane.x.texel(i, sampler.extend[0]) as u32,
                    right: plane.x.texel(i.saturating_add(1), sampler.extend[0]) as u32,
                    weight: weight(x - i as f32),
                }
            }));
        }
        buffer.pixels.clear();
        buffer.pixels.resize(area.width as usize, 0);
        Some(Self {
            sampler,
            buffer,
            area,
            y: None,
        })
    }

    /// The samples of row `y`, from the left edge of the area.
    #[inline]
    pub fn row(&mut self, y: i32) -> &[Pixel] {
        if self.y != Some(y) {
            self.y = Some(y);
            self.fill(y);
        }
        &self.buffer.pixels
    }

    fn fill(&mut self, y: i32) {
        let sampler = self.sampler;
        let p = sampler.position(self.area.x, y);
        let RowBuffer { columns, pixels } = &mut *self.buffer;
        let (near, far) = columns.split_at(pixels.len());
        let first = Lines::at(sampler, &sampler.planes[0], p);
        if sampler.fraction == 0.0 {
            for (out, &column) in pixels.iter_mut().zip(near) {
                *out = rounded(first.sample(column));
            }
        } else {
            let second = Lines::at(sampler, &sampler.planes[1], p);
            let fraction = weight(sampler.fraction);
            for ((out, &a), &b) in pixels.iter_mut().zip(near).zip(far) {
                *out = rounded(between_levels(first.sample(a), second.sample(b), fraction));
            }
        }
    }
}

/// The two texel rows of one mip level that a device row reads between.
struct Lines<'d> {
    top: &'d [Pixel],
    bottom: &'d [Pixel],
    weight: u32,
}

impl<'d> Lines<'d> {
    fn at(sampler: &'d ImageSampler<'_>, plane: &Plane, p: Point) -> Self {
        let data = sampler.level(plane);
        let y = (p.y - plane.origin.1) * plane.unit - 0.5;
        let j = y.floor() as i32;
        let line = |j: i32| {
            let start = plane.y.texel(j, sampler.extend[1]) * plane.width;
            &data[start..start + plane.width]
        };
        Self {
            top: line(j),
            bottom: line(j.saturating_add(1)),
            weight: weight(y - j as f32),
        }
    }

    #[inline]
    fn sample(&self, c: Column) -> Lanes {
        let (l, r) = (c.left as usize, c.right as usize);
        blend(
            blend(lanes(self.top[l]), lanes(self.top[r]), c.weight),
            blend(lanes(self.bottom[l]), lanes(self.bottom[r]), c.weight),
            self.weight,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::ImageCache;
    use crate::storage::point;
    use mara_scene::{Image, ImageId, ImageOp};
    use mara_types::{Affine, Rect};

    #[test]
    fn a_row_holds_what_each_of_its_pixels_would_sample() {
        let texels: Vec<u32> = (0..64 * 48u32)
            .map(|i| 0xff00_0000 | i.wrapping_mul(0x0009_3f1d) & 0x00ff_ffff)
            .collect();
        let image = Image::new(ImageId(7), (64, 48), 1, texels);
        let mut cache = ImageCache::new(1 << 20);
        let (mut buffer, mut drawn) = (RowBuffer::default(), 0);
        // Larger, smaller (with mip levels), squeezed one way, mirrored, between
        // pixels and cropped.
        let boxes = [
            Rect::new(3.0, 5.0, 150.0, 101.0),
            Rect::new(2.5, 1.25, 21.0, 13.0),
            Rect::new(-9.0, 4.0, 64.0, 9.5),
        ];
        for dest in boxes {
            for transform in [Affine::IDENTITY, Affine([-1.5, 0.0, 0.0, 0.75, 90.0, 7.3])] {
                for crop in [None, Some(Rect::new(5.5, 3.0, 40.0, 31.0))] {
                    let mut op = ImageOp::new(image.clone(), dest);
                    op.src = crop;
                    let inverse = transform.inverse().expect("an invertible transform");
                    let sampler =
                        ImageSampler::placed(&op, inverse, &mut cache).expect("a picture");
                    let area = IntRect::new(-4, -3, 120, 90);
                    let mut rows = Rows::new(&sampler, area, &mut buffer).expect("upright");
                    for y in area.y..area.bottom() {
                        let row = rows.row(y);
                        for (x, &got) in (area.x..).zip(row) {
                            assert_eq!(got, sampler.sample(point(x, y)), "{dest:?} {x},{y}");
                        }
                    }
                    drawn += 1;
                }
            }
        }
        assert_eq!(drawn, 12);
    }
}
