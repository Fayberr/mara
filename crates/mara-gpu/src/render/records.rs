//! Brush and clip records in a float texture, read with `textureLoad`.
//!
//! Layouts are documented next to their readers in `wgsl/common.wgsl`.

use mara_scene::{Brush, ColorSpace, ExtendMode, GradientStop, Shape};
use mara_types::{Affine, Color, IntRect, Rect};

use crate::device::{Device, Format, GpuError, TexDesc, TexId};

/// Texels per row, `DATA_WIDTH` in the shaders.
const WIDTH: usize = 1024;
/// Matches `NONE` in the shaders.
pub(crate) const NONE: u32 = u32::MAX;

/// An image pattern as placed in its texture.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PatternImage {
    pub(crate) size: (u32, u32),
    /// Top left of this image inside the bound texture.
    pub(crate) offset: (u32, u32),
    pub(crate) levels: u32,
    pub(crate) lod: f32,
    pub(crate) nearest: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Records {
    data: Vec<[f32; 4]>,
    texture: Option<(TexId, usize)>,
    /// Texels already in the texture.
    uploaded: usize,
}

fn extend_code(e: ExtendMode) -> f32 {
    match e {
        ExtendMode::Pad => 0.0,
        ExtendMode::Repeat => 1.0,
        ExtendMode::Reflect => 2.0,
    }
}

pub(crate) fn premul(c: Color) -> [f32; 4] {
    let p = c.to_premul_bgra8();
    [
        ((p >> 16) & 0xff) as f32 / 255.0,
        ((p >> 8) & 0xff) as f32 / 255.0,
        (p & 0xff) as f32 / 255.0,
        (p >> 24) as f32 / 255.0,
    ]
}

impl Records {
    /// Starts a new frame. Indices from earlier frames become invalid.
    pub(crate) fn begin(&mut self) {
        self.data.clear();
        self.uploaded = 0;
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.texture
            .map_or(0, |(_, rows)| (rows * WIDTH * 16) as u64)
            + (self.data.capacity() * 16) as u64
    }

    fn push(&mut self, texels: &[[f32; 4]]) -> u32 {
        let index = self.data.len() as u32;
        self.data.extend_from_slice(texels);
        index
    }

    /// The linear record of an inverse (device to local) transform.
    fn inverse_texels(inverse: Affine, offset: (u32, u32)) -> [[f32; 4]; 2] {
        let [a, b, c, d, e, f] = inverse.0;
        [[a, b, c, d], [e, f, offset.0 as f32, offset.1 as f32]]
    }

    pub(crate) fn solid(&mut self, color: Color) -> u32 {
        self.push(&[[0.0; 4], premul(color)])
    }

    fn gradient(
        &mut self,
        kind: f32,
        geometry: [f32; 4],
        stops: &[GradientStop],
        space: ColorSpace,
        extend: ExtendMode,
        inverse: Affine,
    ) -> u32 {
        let space = match space {
            ColorSpace::Srgb => 0.0,
            ColorSpace::Oklch => 1.0,
        };
        let head = [kind, extend_code(extend), space, stops.len() as f32];
        let [m, t] = Self::inverse_texels(inverse, (0, 0));
        let index = self.push(&[head, geometry, m, t]);
        for stop in stops {
            let c = stop.color;
            self.push(&[
                [c.r, c.g, c.b, c.a],
                premul(c),
                [stop.offset, 0.0, 0.0, 0.0],
            ]);
        }
        index
    }

    /// A brush under `inverse`, the device to local transform of its op.
    /// Image patterns need their placed `image`, `None` paints nothing.
    pub(crate) fn brush(
        &mut self,
        brush: &Brush,
        inverse: Affine,
        image: Option<PatternImage>,
    ) -> u32 {
        match brush {
            Brush::Solid(color) => self.solid(*color),
            Brush::Linear(g) => self.gradient(
                1.0,
                [g.start.x, g.start.y, g.end.x, g.end.y],
                &g.stops,
                g.space,
                g.extend,
                inverse,
            ),
            Brush::Radial(g) => {
                let (mut kind, mut inverse) = (2.0, inverse);
                let mut geometry = [g.center.x, g.center.y, g.radius, g.radius * g.aspect];
                if let Some((from, start)) = g.focus {
                    // Seen from the first center with the aspect taken out, so that the
                    // record needs no more room than others.
                    let y = 1.0 / g.aspect;
                    let (dx, dy) = (g.center.x - from.x, (g.center.y - from.y) * y);
                    kind = 5.0;
                    geometry = [dx, dy, start, g.radius - start];
                    inverse = Affine::new(1.0, 0.0, 0.0, y, -from.x, -from.y * y) * inverse;
                }
                self.gradient(kind, geometry, &g.stops, g.space, g.extend, inverse)
            }
            Brush::Conic(g) => self.gradient(
                3.0,
                [g.center.x, g.center.y, g.start_angle, 0.0],
                &g.stops,
                g.space,
                g.extend,
                inverse,
            ),
            Brush::Image(pattern) => {
                let (Some(image), Some(map)) = (image, pattern.transform.inverse()) else {
                    return self.solid(Color::TRANSPARENT);
                };
                let head = [
                    4.0,
                    if image.nearest { 0.0 } else { 1.0 },
                    image.lod,
                    image.levels as f32,
                ];
                let geometry = [
                    image.size.0 as f32,
                    image.size.1 as f32,
                    extend_code(pattern.extend_x),
                    extend_code(pattern.extend_y),
                ];
                let [m, t] = Self::inverse_texels(map * inverse, image.offset);
                self.push(&[head, geometry, m, t])
            }
        }
    }

    fn clip_head(kind: f32, parent: u32, bounds: Option<Rect>, smoothing: f32) -> [f32; 4] {
        let parent = if parent == NONE { -1.0 } else { parent as f32 };
        [
            kind,
            parent,
            if bounds.is_some() { 1.0 } else { 0.0 },
            smoothing,
        ]
    }

    fn bounds_texel(bounds: Option<Rect>) -> [f32; 4] {
        bounds.map_or([0.0; 4], |r| [r.x, r.y, r.width, r.height])
    }

    /// A rounded shape clip over `parent`, optionally also limited to the
    /// layer's fractional `bounds`.
    pub(crate) fn shape_clip(&mut self, parent: u32, shape: Shape, bounds: Option<Rect>) -> u32 {
        let c = shape.normalized_radii();
        let radii = [c.top_left, c.top_right, c.bottom_right, c.bottom_left];
        let smoothing = if shape.smoothing.is_nan() {
            0.0
        } else {
            shape.smoothing.clamp(0.0, 1.0)
        };
        let r = shape.rect;
        self.push(&[
            Self::clip_head(1.0, parent, bounds, smoothing),
            [r.x, r.y, r.width, r.height],
            radii,
            radii,
            Self::bounds_texel(bounds),
        ])
    }

    /// A path clip rasterized into the mask atlas at `atlas`, covering `rect`.
    pub(crate) fn path_clip(
        &mut self,
        parent: u32,
        rect: IntRect,
        atlas: (u32, u32),
        bounds: Option<Rect>,
    ) -> u32 {
        let area = [
            rect.x as f32,
            rect.y as f32,
            rect.right() as f32,
            rect.bottom() as f32,
        ];
        let offset = [
            (atlas.0 as i64 - i64::from(rect.x)) as f32,
            (atlas.1 as i64 - i64::from(rect.y)) as f32,
            0.0,
            0.0,
        ];
        self.push(&[
            Self::clip_head(2.0, parent, bounds, 0.0),
            area,
            offset,
            [0.0; 4],
            Self::bounds_texel(bounds),
        ])
    }

    /// What a border needs beyond its instance: where its dash mask lies in
    /// the atlas, and the brush or image record of a fill it shares.
    pub(crate) fn border_extra(&mut self, mask: [f32; 2], fill: u32, image: u32) -> u32 {
        let index = |v: u32| if v == NONE { -1.0 } else { v as f32 };
        self.push(&[[mask[0], mask[1], index(fill), index(image)]])
    }

    /// An image that fills a border's shape: the map from device to source
    /// texels, the source rect, how to sample it, and the texel at the corner
    /// of the shape.
    pub(crate) fn image_fill(&mut self, texels: [[f32; 4]; 5]) -> u32 {
        self.push(&texels)
    }

    /// The texel at the corner of an image whose source starts outside it.
    pub(crate) fn image_corner(&mut self, [x, y]: [f32; 2]) -> u32 {
        self.push(&[[x, y, 0.0, 0.0]])
    }

    /// The parent of a clip record that clips with its mask alone.
    pub(crate) fn unbounded_parent(&self, record: u32) -> Option<u32> {
        let head = self.data.get(record as usize)?;
        (head[2] == 0.0).then(|| if head[1] < 0.0 { NONE } else { head[1] as u32 })
    }

    /// Points an earlier [`Self::path_clip`] at the mask's new atlas position.
    pub(crate) fn move_path_clip(&mut self, record: u32, rect: IntRect, atlas: (u32, u32)) {
        let texel = record as usize + 2;
        if let Some(offset) = self.data.get_mut(texel) {
            offset[0] = (atlas.0 as i64 - i64::from(rect.x)) as f32;
            offset[1] = (atlas.1 as i64 - i64::from(rect.y)) as f32;
            self.uploaded = self.uploaded.min(texel);
        }
    }

    /// An empty clip, or with `bounds` only the fractional layer rect.
    pub(crate) fn bounds_clip(&mut self, parent: u32, bounds: Rect, empty: bool) -> u32 {
        let kind = if empty { 3.0 } else { 0.0 };
        let b = Some(bounds);
        self.push(&[
            Self::clip_head(kind, parent, b, 0.0),
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            Self::bounds_texel(b),
        ])
    }

    /// Writes new texels and returns the texture to bind. Growing replaces the
    /// texture, so call this once before each submission and bind the result.
    pub(crate) fn upload<D: Device>(&mut self, device: &mut D) -> Result<TexId, GpuError> {
        let rows = self.data.len().div_ceil(WIDTH).max(1);
        let (texture, _) = match self.texture {
            Some((texture, have)) if have >= rows => (texture, have),
            old => {
                let have = rows.next_power_of_two();
                let height = u32::try_from(have)
                    .ok()
                    .filter(|&h| h <= device.max_texture_size())
                    .ok_or_else(|| GpuError::new("too many brushes and clips in one frame"))?;
                let texture = device.create_texture(TexDesc {
                    width: WIDTH as u32,
                    height,
                    format: Format::Rgba32F,
                    target: false,
                })?;
                if let Some((old, _)) = old {
                    device.destroy_texture(old);
                }
                self.texture = Some((texture, have));
                self.uploaded = 0;
                (texture, have)
            }
        };
        // Rewrite from the first row holding new data.
        let first = self.uploaded / WIDTH;
        let last = self.data.len().div_ceil(WIDTH);
        if last > first && self.data.len() > self.uploaded {
            let mut bytes = vec![0_u8; (last - first) * WIDTH * 16];
            for (i, texel) in self.data[first * WIDTH..].iter().enumerate() {
                for (j, v) in texel.iter().enumerate() {
                    let at = i * 16 + j * 4;
                    bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            device.upload(
                texture,
                [0, first as u32, WIDTH as u32, (last - first) as u32],
                &bytes,
                WIDTH * 16,
            );
            self.uploaded = self.data.len();
        }
        Ok(texture)
    }

    pub(crate) fn destroy<D: Device>(&mut self, device: &mut D) {
        if let Some((texture, _)) = self.texture.take() {
            device.destroy_texture(texture);
        }
        self.data = Vec::new();
        self.uploaded = 0;
    }
}
