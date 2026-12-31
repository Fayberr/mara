//! Encodes drawing ops into prim instances, with mara-cpu's geometry.

use mara_cpu::coverage::occluder;
use mara_scene::{
    BorderOp, BorderStyle, Brush, Clip, FillRule, GlyphFormat, GlyphMode, GlyphRun, GlyphSource,
    Image, ImageOp, Path, PathOp, PathVerb, RectOp, Sampling, ShadowOp, Shape,
};
use mara_types::{Affine, Color, Corners, Insets, IntRect, Point, Rect};
use std::sync::Arc;

use super::filter::{halo, sigma};
use super::geom::{bounds, intersect};
use super::glyphs::SourceId;
use super::records::{NONE, PatternImage, premul};
use super::{Context, KIND_FILL, Renderer, path};
use crate::device::{Device, GpuError, Instance, TexId};

const KIND_BORDER: u32 = 1;
const KIND_SHADOW: u32 = 2;
pub(super) const KIND_GLYPH: u32 = 3;
const KIND_GLYPH_AFFINE: u32 = 4;
pub(super) const KIND_IMAGE: u32 = 5;
const KIND_MASK: u32 = 6;

const ONE_BRUSH: u32 = 0x100;
const INSET: u32 = 0x200;
const HARD: u32 = 0x400;
const LCD: u32 = 0x800;
pub(super) const NEAREST: u32 = 0x1000;
const DASHED: u32 = 0x2000;
const DOTTED: u32 = 0x4000;
const FORMAT_LCD: u32 = 0x8000;
pub(super) const FORMAT_BGRA: u32 = 0x10000;
const LARGE: u32 = 0x20000;
const FILL: u32 = 0x40000;
const IMAGE_FILL: u32 = 0x80000;
const CORNER: u32 = 0x10_0000;

/// What fills a border's shape when the two are drawn as one.
pub(super) enum Fill<'a> {
    Brush(&'a Brush),
    Image(&'a ImageOp),
}

/// An image op's texture and how to sample it.
struct PlacedImage {
    texture: TexId,
    /// Linear part and translation of device to crop texels.
    map: [f32; 4],
    shift: [f32; 2],
    levels: f32,
    opacity: f32,
    source: [f32; 4],
    /// What the corner of the box shows: that of `source` unless cut off.
    corner: [f32; 2],
    size: [u32; 2],
    lod: f32,
    nearest: bool,
}

impl PlacedImage {
    /// The record `prim.wgsl` reads for an image fill.
    fn texels(&self) -> [[f32; 4]; 5] {
        let [x, y] = self.shift;
        let [w, h] = self.size;
        [
            self.map,
            [x, y, self.levels, self.opacity],
            self.source,
            [
                w as f32,
                h as f32,
                self.lod,
                f32::from(u8::from(self.nearest)),
            ],
            [self.corner[0], self.corner[1], 0.0, 0.0],
        ]
    }
}

/// A shape mapped into device space, as mara-cpu's `Geometry`.
#[derive(Clone, Copy)]
pub(super) struct Geometry {
    pub(super) rect: [f32; 4],
    pub(super) radii: [f32; 4],
    /// Differs from `radii` for oval corners.
    pub(super) radii_down: [f32; 4],
    pub(super) smoothing: f32,
    pub(super) inverse: Affine,
    pub(super) bounds: IntRect,
}

impl Geometry {
    pub(super) fn new(shape: Shape, transform: Affine) -> Option<Self> {
        let inverse = transform.inverse()?;
        let bounds = bounds(transform.transform_rect(shape.rect));
        if shape.rect.is_empty() || bounds.is_empty() {
            return None;
        }
        Some(Self {
            rect: xywh(shape.rect),
            radii: radii(shape),
            radii_down: radii(shape),
            smoothing: smoothing(shape),
            inverse,
            bounds,
        })
    }

    /// The shape in device space as `(rect, radii, smoothing)`, when it was
    /// only moved.
    pub(super) fn device_shape(&self) -> Option<([f32; 4], [f32; 4], f32)> {
        let [a, b, c, d, x, y] = self.inverse.0;
        ([a, b, c, d] == [1.0, 0.0, 0.0, 1.0]).then(|| {
            let [left, top, width, height] = self.rect;
            (
                [left - x, top - y, width, height],
                self.radii,
                self.smoothing,
            )
        })
    }

    /// An instance with the shape and device to local fields set.
    pub(super) fn instance(&self, kind: u32, node: u32) -> Instance {
        let [a, b, c, d, e, f] = self.inverse.0;
        Instance {
            rect: self.rect,
            rx: self.radii,
            ry: self.radii_down,
            m: [a, b, c, d],
            t: [e, f, self.smoothing, 0.0],
            ids: [kind, NONE, node, 0],
            ..Instance::default()
        }
    }
}

fn xywh(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.width, r.height]
}

fn radii(shape: Shape) -> [f32; 4] {
    let c = shape.normalized_radii();
    [c.top_left, c.top_right, c.bottom_right, c.bottom_left]
}

fn smoothing(shape: Shape) -> f32 {
    if shape.smoothing.is_nan() {
        0.0
    } else {
        shape.smoothing.clamp(0.0, 1.0)
    }
}

/// Folds a pure translation into the shape, which keeps spans exact.
fn folded(shape: Shape, transform: Affine) -> (Shape, Affine) {
    match transform.0 {
        [1.0, 0.0, 0.0, 1.0, x, y] => {
            let mut shape = shape;
            shape.rect = shape.rect.translate(Point::new(x, y));
            (shape, Affine::IDENTITY)
        }
        _ => (shape, transform),
    }
}

/// CSS shadow spread, as mara-cpu's `spread_shape`.
fn spread_shape(shape: Shape, offset: Point, amount: f32) -> Shape {
    let c = shape.normalized_radii();
    let radius = |r: f32| {
        if amount > 0.0 && r < amount {
            r + amount * (1.0 - (1.0 - r / amount).powi(3))
        } else {
            (r + amount).max(0.0)
        }
    };
    Shape::new(
        shape.rect.translate(offset).outset(amount),
        Corners::new(
            radius(c.top_left),
            radius(c.top_right),
            radius(c.bottom_right),
            radius(c.bottom_left),
        ),
        shape.smoothing,
    )
}

fn full_image(image: &Image) -> Rect {
    Rect::new(0.0, 0.0, image.size.0 as f32, image.size.1 as f32)
}

fn usable(image: &Image) -> bool {
    image.size.0 > 0 && image.size.1 > 0 && image.has_valid_pixel_count()
}

/// Mip level for a device to source map: log2 of its largest singular value.
fn level_of_detail(map: Affine, quality: Sampling) -> f32 {
    if quality != Sampling::Linear {
        return 0.0;
    }
    let [a, b, c, d, _, _] = map.0;
    let (xx, yy, xy) = (a * a + b * b, c * c + d * d, a * c + b * d);
    let footprint = ((xx + yy + ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt()) * 0.5).sqrt();
    footprint.log2().max(0.0)
}

/// Mips are only used when the image is minified enough to matter.
fn mip_needed(lod: f32, width: i32, height: i32) -> bool {
    lod > 0.001 && (width > 1 || height > 1)
}

/// A conservative solid rectangle of an image, as mara-cpu proves it.
pub(super) fn image_opaque_rect(op: &ImageOp) -> IntRect {
    let empty = super::geom::EMPTY;
    let [a, b, c, d, _, _] = op.transform.0;
    if !op.image.opaque
        || byte(op.opacity) != 255
        || !usable(&op.image)
        || b != 0.0
        || c != 0.0
        || a == 0.0
        || d == 0.0
        || op
            .src
            .is_some_and(|src| src.intersect(full_image(&op.image)).is_none())
    {
        return empty;
    }
    let c = op.dest.normalized_radii();
    let radius = c
        .top_left
        .max(c.top_right)
        .max(c.bottom_left)
        .max(c.bottom_right);
    let r = op
        .transform
        .transform_rect(op.dest.rect.inset(mara_types::Insets::from(radius * 0.293)));
    if r.is_empty()
        || ![r.x, r.y, r.right(), r.bottom()]
            .into_iter()
            .all(f32::is_finite)
    {
        return empty;
    }
    IntRect::from_ltrb(
        r.x.ceil() as i32,
        r.y.ceil() as i32,
        r.right().floor() as i32,
        r.bottom().floor() as i32,
    )
}

pub(super) fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Straight color of premultiplied bytes, as mara-cpu's `straight`.
fn straight(color: Color) -> Color {
    let [r, g, b, a] = premul(color).map(|v| (v * 255.0).round());
    if a == 0.0 {
        Color::TRANSPARENT
    } else {
        Color::new(r / a, g / a, b / a, a / 255.0)
    }
}

/// The text contrast exponent for a solid color, quantized like the CPU's
/// lookup tables.
fn contrast_gamma(color: Color) -> f32 {
    let level = (straight(color).luminance().clamp(0.0, 1.0) * 64.0 + 0.5) as u32;
    0.86 - 0.18 * level as f32 / 64.0
}

pub(super) struct Raster {
    pub(super) axis: bool,
    pub(super) scale: f32,
}

pub(super) fn raster(run: &GlyphRun) -> Raster {
    let [a, b, c, d, _, _] = run.transform.0;
    let axis = b == 0.0 && c == 0.0 && a > 0.0 && a == d;
    let scale = if axis {
        a
    } else {
        (a * a + b * b).max(c * c + d * d).sqrt()
    };
    Raster { axis, scale }
}

pub(super) fn glyph_key(
    run: &GlyphRun,
    id: u32,
    axis: bool,
    lcd: bool,
    size: mara_scene::FixedSize,
    quarter: i32,
) -> mara_scene::GlyphKey {
    let mode = if axis && lcd {
        GlyphMode::Lcd
    } else {
        GlyphMode::Gray
    };
    let subpixel = if axis { quarter.rem_euclid(4) as u8 } else { 0 };
    run.glyph_key(id, size, subpixel, mode)
}

/// One brush prepared for instances: its record (or an inline color) and the
/// image texture it reads.
#[derive(Clone, Copy)]
pub(super) struct Paint {
    pub(super) record: u32,
    pub(super) color: [f32; 4],
    pub(super) image: Option<TexId>,
}

pub(super) fn shares_hard_ring(outer: &ShadowOp, inner: &ShadowOp) -> bool {
    !outer.inset
        && !inner.inset
        && outer.blur == 0.0
        && inner.blur == 0.0
        && outer.offset == Point::ZERO
        && inner.offset == Point::ZERO
        && outer.spread > inner.spread
        && inner.spread > 0.0
        && outer.shape == inner.shape
        && outer.transform == inner.transform
}

impl<D: Device> Renderer<D> {
    /// Prepares brushes sharing one inverse transform. Image patterns are
    /// placed side by side in one texture.
    pub(super) fn paints<const N: usize>(
        &mut self,
        brushes: [&Brush; N],
        inverse: Affine,
        inline: bool,
    ) -> Result<([Paint; N], Option<TexId>), GpuError> {
        let mut images: Vec<(&Image, IntRect)> = Vec::new();
        let mut patterns = [None; N];
        let mut mipped = false;
        for (slot, brush) in patterns.iter_mut().zip(brushes) {
            let Brush::Image(pattern) = brush else {
                continue;
            };
            let Some(map) = pattern.transform.inverse() else {
                continue;
            };
            if !usable(&pattern.image) {
                continue;
            }
            let (w, h) = (pattern.image.size.0 as i32, pattern.image.size.1 as i32);
            let lod = level_of_detail(map * inverse, pattern.quality);
            let mips = mip_needed(lod, w, h);
            mipped |= mips;
            let index = images
                .iter()
                .position(|(i, _)| **i == pattern.image)
                .unwrap_or_else(|| {
                    images.push((&pattern.image, IntRect::new(0, 0, w, h)));
                    images.len() - 1
                });
            *slot = Some((index, if mips { lod } else { 0.0 }, pattern.quality));
        }
        let (texture, placed) = if images.is_empty() {
            (None, Vec::new())
        } else {
            let (texture, placed) = self.images.get(&mut self.device, &images, mipped)?;
            (Some(texture), placed)
        };
        let paints = std::array::from_fn(|i| {
            let brush = brushes[i];
            if inline && let Brush::Solid(color) = brush {
                return Paint {
                    record: NONE,
                    color: premul(*color),
                    image: None,
                };
            }
            let image = patterns[i].and_then(|(index, lod, quality)| {
                placed.get(index).map(|p| PatternImage {
                    size: p.size,
                    offset: p.offset,
                    levels: p.levels,
                    lod,
                    nearest: quality == Sampling::Nearest,
                })
            });
            Paint {
                record: self.records.brush(brush, inverse, image),
                color: [0.0; 4],
                image: image.and(texture),
            }
        });
        Ok((paints, texture))
    }

    fn paint(&mut self, brush: &Brush, inverse: Affine) -> Result<Paint, GpuError> {
        let ([paint], _) = self.paints([brush], inverse, true)?;
        Ok(paint)
    }

    pub(super) fn rect(&mut self, op: &RectOp, context: Context) -> Result<(), GpuError> {
        let (shape, affine) = folded(op.shape, op.transform);
        let (Some(geometry), Some(inverse)) =
            (Geometry::new(shape, affine), op.transform.inverse())
        else {
            return Ok(());
        };
        let visible = intersect(geometry.bounds, context.clip);
        if visible.is_empty() {
            return Ok(());
        }
        let paint = self.paint(&op.brush, inverse)?;
        let mut instance = geometry.instance(KIND_FILL, context.node);
        instance.color = paint.color;
        instance.ids[1] = paint.record;
        let blend = self.over();
        self.emit(context.surface, instance, visible, paint.image, None, blend)
    }

    /// A border, together with the `fill` that shares its outer edge.
    pub(super) fn border(
        &mut self,
        op: &BorderOp,
        fill: Option<Fill<'_>>,
        context: Context,
    ) -> Result<(), GpuError> {
        let Some(geometry) = Geometry::new(op.shape, op.transform) else {
            return Ok(());
        };
        let visible = intersect(context.clip, geometry.bounds);
        let w = op.widths;
        let width = [w.top, w.right, w.bottom, w.left].map(|v| v.max(0.0));
        if visible.is_empty() || width == [0.0; 4] {
            return Ok(());
        }
        let mut instance = geometry.instance(KIND_BORDER, context.node);
        instance.p = width;

        // The dash mask comes first: making room for it may submit.
        let mut mask_at = [0.0; 2];
        let mut large = None;
        if op.style != BorderStyle::Solid {
            let key = path::pattern_key(
                op.shape,
                op.widths,
                op.style,
                op.transform,
                geometry.bounds,
                visible,
            );
            if let Some((texture, at)) = self.mask(&key)? {
                mask_at = [at[0] - key.rect.x as f32, at[1] - key.rect.y as f32];
                large = texture;
                instance.ids[0] |= if op.style == BorderStyle::Dotted {
                    DOTTED
                } else {
                    DASHED
                };
                if large.is_some() {
                    instance.ids[0] |= LARGE;
                }
            }
        }

        let one_brush = op.brushes[1..].iter().all(|b| b == &op.brushes[0]);
        if one_brush {
            instance.ids[0] |= ONE_BRUSH;
        }
        let [a, b, c, d] = &op.brushes;
        let mut fill_record = NONE;
        let mut image_record = NONE;
        let texture = match fill {
            Some(Fill::Brush(brush)) => {
                let ([fill, paints @ ..], texture) =
                    self.paints([brush, a, b, c, d], geometry.inverse, false)?;
                instance.ids[0] |= FILL;
                fill_record = fill.record;
                instance.ids[1] = paints[0].record;
                instance.q = paints.map(|p| p.record as f32);
                texture
            }
            fill => {
                let texture = if one_brush {
                    let paint = self.paint(a, geometry.inverse)?;
                    instance.ids[1] = paint.record;
                    instance.color = paint.color;
                    paint.image
                } else {
                    let (paints, texture) = self.paints([a, b, c, d], geometry.inverse, false)?;
                    instance.q = paints.map(|p| p.record as f32);
                    texture
                };
                let image = match fill {
                    Some(Fill::Image(image)) => self.place_image(image, geometry.inverse)?,
                    _ => None,
                };
                match image {
                    Some(image) => {
                        instance.ids[0] |= FILL | IMAGE_FILL;
                        image_record = self.records.image_fill(image.texels());
                        Some(image.texture)
                    }
                    None => texture,
                }
            }
        };
        if instance.ids[0] & (FILL | DASHED | DOTTED) != 0 {
            instance.ids[3] = self
                .records
                .border_extra(mask_at, fill_record, image_record);
        }
        let blend = self.over();
        self.emit(context.surface, instance, visible, texture, large, blend)
    }

    /// Composites two concentric hard outer spread shadows as a single filled
    /// border clipped out by the casting shape, matching `mara-cpu`'s
    /// `shadow_ring` without adding a shader variant.
    pub(super) fn shadow_ring(
        &mut self,
        outer: &ShadowOp,
        inner: &ShadowOp,
        covered: bool,
        context: Context,
    ) -> Result<(), GpuError> {
        let (shape, transform) = folded(outer.shape, outer.transform);
        let outer_shape = spread_shape(shape, Point::ZERO, outer.spread);
        let Some(geometry) = Geometry::new(outer_shape, transform) else {
            return Ok(());
        };
        let visible = intersect(geometry.bounds, context.clip);
        if visible.is_empty() || (premul(outer.color)[3] == 0.0 && premul(inner.color)[3] == 0.0) {
            return Ok(());
        }
        let width = outer.spread - inner.spread;
        let mut border = BorderOp::new(
            outer_shape,
            Insets::new(width, width, width, width),
            outer.color,
        );
        border.transform = transform;

        let outer_rect = Rect::from(visible).outset(1.0);
        let mut cutout = Path::rect(outer_rect);
        for verb in occluder(shape, transform, covered).to_path().verbs() {
            match *verb {
                PathVerb::MoveTo(p) => {
                    cutout.move_to(transform.transform_point(p));
                }
                PathVerb::LineTo(p) => {
                    cutout.line_to(transform.transform_point(p));
                }
                PathVerb::QuadTo(c, p) => {
                    cutout.quad_to(transform.transform_point(c), transform.transform_point(p));
                }
                PathVerb::CubicTo(c1, c2, p) => {
                    cutout.cubic_to(
                        transform.transform_point(c1),
                        transform.transform_point(c2),
                        transform.transform_point(p),
                    );
                }
                PathVerb::Close => {
                    cutout.close();
                }
            }
        }
        let pinned = self.pinned.len();
        let node = self.clip_record(
            context.node,
            Some(&Clip::Path(Arc::new(cutout), FillRule::EvenOdd)),
            visible,
            None,
        )?;
        let fill = Brush::Solid(inner.color);
        let result = self.border(
            &border,
            Some(Fill::Brush(&fill)),
            Context {
                clip: visible,
                node,
                ..context
            },
        );
        self.pinned.truncate(pinned);
        result
    }

    pub(super) fn shadow(
        &mut self,
        op: &ShadowOp,
        covered: bool,
        context: Context,
    ) -> Result<(), GpuError> {
        let (shape, transform) = folded(op.shape, op.transform);
        let Some(geometry) = Geometry::new(occluder(shape, transform, covered), transform) else {
            return Ok(());
        };
        let sigma = sigma(op.blur * 0.5);
        let padding = halo(sigma);
        let spread = if op.inset { -op.spread } else { op.spread };
        let spread = spread_shape(shape, op.offset, spread);
        let hard = sigma == 0.0 || spread.rect.is_empty();
        if hard && shape == spread {
            return Ok(());
        }
        let visible = if op.inset {
            geometry.bounds
        } else {
            bounds(transform.transform_rect(spread.rect.outset(padding as f32)))
        };
        let visible = intersect(visible, context.clip);
        if visible.is_empty() || premul(op.color)[3] == 0.0 || (!op.inset && spread.rect.is_empty())
        {
            return Ok(());
        }
        let mut instance = geometry.instance(KIND_SHADOW, context.node);
        instance.p = xywh(spread.rect);
        instance.q = radii(spread);
        instance.color = premul(op.color);
        instance.t[3] = sigma;
        if op.inset {
            instance.ids[0] |= INSET;
        }
        if hard {
            instance.ids[0] |= HARD;
        }
        let blend = self.over();
        self.emit(context.surface, instance, visible, None, None, blend)
    }

    /// The texture and sampling of an image op under `inverse`, its device to
    /// local transform. `None` when it paints nothing.
    fn place_image(
        &mut self,
        op: &ImageOp,
        inverse: Affine,
    ) -> Result<Option<PlacedImage>, GpuError> {
        let opacity = byte(op.opacity);
        let r = op.dest.rect;
        if opacity == 0 || !usable(&op.image) || r.is_empty() {
            return Ok(None);
        }
        let full = full_image(&op.image);
        let source = op.src.unwrap_or(full);
        if source.is_empty() {
            return Ok(None);
        }
        let map = Affine::translate(source.x, source.y)
            * Affine::scale(source.width / r.width, source.height / r.height)
            * Affine::translate(-r.x, -r.y)
            * inverse;
        let corner = source.origin();
        let Some(source) = source.intersect(full) else {
            return Ok(None);
        };
        let crop = source.round_out();
        let lod = level_of_detail(map, op.quality);
        let mipped = mip_needed(lod, crop.width, crop.height);
        let (texture, placed) = self
            .images
            .get(&mut self.device, &[(&op.image, crop)], mipped)?;
        let Some(place) = placed.first() else {
            return Ok(None);
        };
        let [a, b, c, d, e, f] = map.0;
        let (x, y) = (crop.x as f32, crop.y as f32);
        Ok(Some(PlacedImage {
            texture,
            map: [a, b, c, d],
            shift: [e - x, f - y],
            levels: place.levels as f32,
            opacity: f32::from(opacity),
            source: [
                source.x - x,
                source.y - y,
                source.right() - x,
                source.bottom() - y,
            ],
            corner: [corner.x - x, corner.y - y],
            size: [place.size.0, place.size.1],
            lod: if mipped { lod } else { 0.0 },
            nearest: op.quality == Sampling::Nearest,
        }))
    }

    pub(super) fn image(&mut self, op: &ImageOp, context: Context) -> Result<(), GpuError> {
        let Some(geometry) = Geometry::new(op.dest, op.transform) else {
            return Ok(());
        };
        let visible = intersect(context.clip, geometry.bounds);
        if visible.is_empty() {
            return Ok(());
        }
        let Some(image) = self.place_image(op, geometry.inverse)? else {
            return Ok(());
        };
        let mut instance = geometry.instance(KIND_IMAGE | CORNER, context.node);
        if image.nearest {
            instance.ids[0] |= NEAREST;
        }
        let [x, y] = image.shift;
        instance.q = image.map;
        instance.color = [x, y, image.levels, image.opacity];
        instance.t[3] = image.lod;
        instance.p = image.source;
        if image.corner != image.source[..2] {
            instance.ids[1] = self.records.image_corner(image.corner);
        }
        instance.ids[3] = image.size[0] | (image.size[1] << 16);
        let blend = self.over();
        let texture = Some(image.texture);
        self.emit(context.surface, instance, visible, texture, None, blend)
    }

    pub(super) fn path_op(&mut self, op: &PathOp, context: Context) -> Result<(), GpuError> {
        let Some(inverse) = op.transform.inverse() else {
            return Ok(());
        };
        let key = path::path_key(&op.path, &op.paint, op.transform, context.clip);
        let visible = intersect(context.clip, key.rect);
        if visible.is_empty() {
            return Ok(());
        }
        let paint = self.paint(&op.brush, inverse)?;
        let Some((large, at)) = self.mask(&key)? else {
            return Ok(());
        };
        // A path clipped by itself already has that edge (mara-cpu's
        // `path_cover`).
        let mut node = context.node;
        if self.pinned.iter().any(|(k, r)| *r == node && *k == key)
            && let Some(parent) = self.records.unbounded_parent(node)
        {
            node = parent;
        }
        let flags = if large.is_some() { LARGE } else { 0 };
        let instance = Instance {
            p: [
                at[0] - key.rect.x as f32,
                at[1] - key.rect.y as f32,
                0.0,
                0.0,
            ],
            color: paint.color,
            ids: [KIND_MASK | flags, paint.record, node, 0],
            ..Instance::default()
        };
        let blend = self.over();
        self.emit(
            context.surface,
            instance,
            visible,
            paint.image,
            large,
            blend,
        )
    }

    /// Looks up or rasterizes one glyph.
    pub(super) fn glyph(
        &mut self,
        source: &mut dyn GlyphSource,
        id: SourceId,
        key: &mara_scene::GlyphKey,
    ) -> Result<Option<super::glyphs::Slot>, GpuError> {
        self.cached(|atlases, device| atlases.glyph(device, source, id, key))
    }

    /// Whether every glyph of an axis aligned run lies inside `proof`, so
    /// subpixel text over that opaque image is safe.
    pub(super) fn glyphs_inside(
        &mut self,
        run: &GlyphRun,
        proof: IntRect,
        source: &mut dyn GlyphSource,
    ) -> Result<bool, GpuError> {
        let Raster { axis, scale } = raster(run);
        if !axis || !scale.is_finite() {
            return Ok(false);
        }
        let size = mara_scene::FixedSize::from_px(run.size * scale);
        for g in run.glyphs.iter() {
            let p = run.transform.transform_point(Point::new(g.x, g.y));
            if !p.x.is_finite()
                || !p.y.is_finite()
                || p.x < proof.x as f32
                || p.x > proof.right() as f32
                || p.y < proof.y as f32
                || p.y > proof.bottom() as f32
            {
                return Ok(false);
            }
            let quarter = (p.x * 4.0).round() as i32;
            let key = glyph_key(run, g.id, axis, true, size, quarter);
            let id = self.source;
            let Some(slot) = self.glyph(source, id, &key)? else {
                return Ok(false);
            };
            let x = i64::from(quarter.div_euclid(4)) + i64::from(slot.left);
            let y = i64::from(p.y.round() as i32) - i64::from(slot.top);
            if x < i64::from(proof.x)
                || y < i64::from(proof.y)
                || x + i64::from(slot.width) > i64::from(proof.right())
                || y + i64::from(slot.height) > i64::from(proof.bottom())
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn glyph_run(
        &mut self,
        run: &GlyphRun,
        context: Context,
        source: &mut dyn GlyphSource,
        opaque: bool,
    ) -> Result<(), GpuError> {
        let Raster {
            axis,
            scale: raster_scale,
        } = raster(run);
        let size = mara_scene::FixedSize::from_px(run.size * raster_scale);
        if size.0 == 0 || !raster_scale.is_finite() {
            return Ok(());
        }
        let Some(inverse) = run.transform.inverse() else {
            return Ok(());
        };
        // Without dual source blending, subpixel coverage cannot be applied.
        let lcd = opaque && self.device.dual_source();
        let mut paint = None;
        for g in run.glyphs.iter() {
            let origin = Point::new(g.x, g.y);
            let device = run.transform.transform_point(origin);
            if !device.x.is_finite() || !device.y.is_finite() {
                continue;
            }
            let quarter = (device.x * 4.0).round() as i32;
            let position = Point::new(quarter.div_euclid(4) as f32, device.y.round());
            let key = glyph_key(run, g.id, axis, lcd, size, quarter);
            let id = self.source;
            let Some(slot) = self.glyph(source, id, &key)? else {
                continue;
            };
            let t = if axis {
                Affine::translate(position.x + slot.left as f32, position.y - slot.top as f32)
            } else {
                run.transform
                    * Affine::translate(
                        origin.x + slot.left as f32 / raster_scale,
                        origin.y - slot.top as f32 / raster_scale,
                    )
                    * Affine::scale(raster_scale.recip(), raster_scale.recip())
            };
            let r = Rect::new(0.0, 0.0, slot.width as f32, slot.height as f32);
            let full = bounds(t.transform_rect(if axis { r } else { r.outset(0.5) }));
            let visible = intersect(context.clip, full);
            if visible.is_empty() {
                continue;
            }
            let paint = match paint {
                Some(paint) => paint,
                None => *paint.insert(self.paint(&run.brush, inverse)?),
            };
            let mut flags = 0;
            match slot.format {
                GlyphFormat::Bgra => flags |= FORMAT_BGRA,
                GlyphFormat::Lcd => {
                    flags |= FORMAT_LCD;
                    if key.mode == GlyphMode::Lcd {
                        flags |= LCD;
                    }
                }
                GlyphFormat::A8 => {}
            }
            let gamma = match &run.brush {
                Brush::Solid(color) => contrast_gamma(*color),
                _ => 0.0,
            };
            let mut instance = if axis {
                let (x0, y0) = (full.x, full.y);
                Instance {
                    p: [
                        (i64::from(slot.x) - i64::from(x0)) as f32,
                        (i64::from(slot.y) - i64::from(y0)) as f32,
                        0.0,
                        0.0,
                    ],
                    ids: [KIND_GLYPH | flags, paint.record, context.node, 0],
                    ..Instance::default()
                }
            } else {
                let Some(to_bitmap) = t.inverse() else {
                    continue;
                };
                let [a, b, c, d, e, f] = to_bitmap.0;
                Instance {
                    m: [a, b, c, d],
                    t: [e, f, 0.0, 0.0],
                    p: [
                        slot.x as f32,
                        slot.y as f32,
                        slot.width as f32,
                        slot.height as f32,
                    ],
                    ids: [KIND_GLYPH_AFFINE | flags, paint.record, context.node, 0],
                    ..Instance::default()
                }
            };
            instance.color = paint.color;
            instance.t[3] = gamma;
            let blend = self.over();
            self.emit(context.surface, instance, visible, paint.image, None, blend)?;
        }
        Ok(())
    }
}
