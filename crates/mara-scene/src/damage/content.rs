use crate::{
    Backdrop, BorderOp, Brush, Clip, ConicGradient, Filter, Glass, Glyph, GlyphRun, GradientStop,
    Image, ImageOp, ImagePattern, Layer, LinearGradient, Mask, Op, Path, PathOp, PathPaint,
    RadialGradient, RectOp, ShaderEffect, ShaderOp, ShadowOp, Shape, Stroke, VideoOp,
};
use mara_types::{Affine, Color, Corners, Insets, Point, Rect};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::discriminant;
use std::ops::Range;

/// An operation as bytes, with its position taken out into an anchor, so that
/// the same drawing moved as a whole can be recognized. The bytes disambiguate
/// hash collisions; both frames reuse their byte buffers.
#[derive(Clone, Debug)]
pub(super) struct ContentKey {
    pub(super) hash: u64,
    /// Its bytes in the frame's buffer. A scene is far below 4 GiB.
    bytes: [u32; 2],
    /// Where it is, in device pixels.
    anchor: [f32; 2],
    /// Whether moving it by a whole number of pixels moves its pixels exactly.
    pub(super) movable: bool,
}

impl ContentKey {
    pub(super) fn write(op: &Op, buffer: &mut Vec<u8>) -> Self {
        let start = buffer.len();
        let (anchor, relative) = anchor(op);
        let mut writer = Content {
            buffer,
            start,
            anchor: if relative {
                anchor.map(f64::from)
            } else {
                [0.0; 2]
            },
            relative,
        };
        writer.op(op);
        Self {
            hash: writer.finish(),
            bytes: [start as u32, writer.buffer.len() as u32],
            anchor,
            movable: movable(op),
        }
    }

    fn bytes(&self) -> Range<usize> {
        self.bytes[0] as usize..self.bytes[1] as usize
    }

    /// Where it is, in device pixels. Differences of `f32`s are exact in `f64`.
    pub(super) fn at(&self) -> [f64; 2] {
        self.anchor.map(f64::from)
    }

    /// The same drawing at the same place.
    pub(super) fn matches(&self, other: &Self, a: &[u8], b: &[u8]) -> bool {
        self.anchor.map(f32::to_bits) == other.anchor.map(f32::to_bits)
            && self.same_shape(other, a, b)
    }

    /// The same drawing, `by` pixels further on than `old`.
    pub(super) fn moved_from(&self, old: &Self, by: [f64; 2], a: &[u8], b: &[u8]) -> bool {
        self.movable
            && old.movable
            && self.at()[0] == old.at()[0] + by[0]
            && self.at()[1] == old.at()[1] + by[1]
            && self.same_shape(old, a, b)
    }

    /// The same drawing anywhere. `a` holds the bytes of `self`.
    pub(super) fn same_shape(&self, other: &Self, a: &[u8], b: &[u8]) -> bool {
        self.hash == other.hash && a[self.bytes()] == b[other.bytes()]
    }
}

/// The point everything else about `op` is measured from, and whether its
/// geometry is written relative to it. An operation with its own transform is
/// anchored at the translation; one without at its first position.
fn anchor(op: &Op) -> ([f32; 2], bool) {
    let point = |x: f32, y: f32| [x, y];
    let transform = match op {
        Op::Rect(o) => o.transform,
        Op::Border(o) => o.transform,
        Op::Shadow(o) => o.transform,
        Op::Path(o) => o.transform,
        Op::Glyphs(o) => o.transform,
        Op::Image(o) => o.transform,
        Op::Video(o) => o.transform,
        Op::Shader(o) => o.transform,
        #[cfg(feature = "3d")]
        Op::Space(o) => o.transform,
        Op::PushLayer(layer) => return (point(layer.bounds.x, layer.bounds.y), true),
        Op::PopLayer => return ([0.0; 2], false),
    };
    if transform != Affine::IDENTITY || matches!(op, Op::Path(_)) {
        return (point(transform.0[4], transform.0[5]), false);
    }
    let origin = match op {
        Op::Rect(o) => o.shape.rect.origin(),
        Op::Border(o) => o.shape.rect.origin(),
        Op::Shadow(o) => o.shape.rect.origin(),
        Op::Image(o) => o.dest.rect.origin(),
        Op::Video(o) => o.dest.rect.origin(),
        Op::Shader(o) => o.shape.rect.origin(),
        #[cfg(feature = "3d")]
        Op::Space(o) => o.dest.rect.origin(),
        Op::Glyphs(o) => o
            .glyphs
            .first()
            .map_or(Point::ZERO, |g| Point::new(g.x, g.y)),
        Op::Path(_) | Op::PushLayer(_) | Op::PopLayer => Point::ZERO,
    };
    (point(origin.x, origin.y), true)
}

/// Gradients and patterns are dithered and sampled by screen position, and
/// effects read what surrounds them, so their pixels do not simply move.
/// Neither does anything turned or scaled, whose edges are computed from
/// screen positions; paths are rasterized from their own corner.
fn movable(op: &Op) -> bool {
    let solid = |brush: &Brush| matches!(brush, Brush::Solid(_));
    let upright = |Affine([a, b, c, d, _, _]): Affine| [a, b, c, d] == [1.0, 0.0, 0.0, 1.0];
    match op {
        Op::Rect(o) => solid(&o.brush) && upright(o.transform),
        Op::Border(o) => o.brushes.iter().all(solid) && upright(o.transform),
        Op::Path(o) => solid(&o.brush),
        Op::Glyphs(o) => solid(&o.brush) && upright(o.transform),
        Op::Shadow(o) => upright(o.transform),
        Op::Image(o) => upright(o.transform),
        Op::Video(o) => upright(o.transform),
        #[cfg(feature = "3d")]
        Op::Space(o) => upright(o.transform),
        Op::PopLayer => true,
        Op::Shader(_) => false,
        Op::PushLayer(layer) => {
            !layer.isolated
                && layer.backdrop.is_none()
                && layer.filters.is_empty()
                && layer.mask.is_none()
                && layer.projection.is_none()
                && layer.blend == crate::BlendMode::Normal
        }
    }
}

struct Content<'a> {
    buffer: &'a mut Vec<u8>,
    start: usize,
    anchor: [f64; 2],
    /// Positions are written relative to the anchor.
    relative: bool,
}

impl Hasher for Content<'_> {
    fn write(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    fn finish(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        hasher.write(&self.buffer[self.start..]);
        hasher.finish()
    }
}

impl Content<'_> {
    fn floats<const N: usize>(&mut self, values: [f32; N]) {
        for value in values {
            self.write_u32(value.to_bits());
        }
    }

    fn color(&mut self, Color { r, g, b, a }: Color) {
        self.floats([r, g, b, a]);
    }

    fn position(&mut self, x: f32, y: f32) {
        if self.relative {
            self.offset(f64::from(x) - self.anchor[0]);
            self.offset(f64::from(y) - self.anchor[1]);
        } else {
            self.floats([x, y]);
        }
    }

    /// A distance from the anchor, in four bytes where `f32` holds it exactly,
    /// as it does for snapped geometry, and in full otherwise. Rounding it
    /// would take two slightly different drawings for the same.
    fn offset(&mut self, distance: f64) {
        /// A NaN no exact value converts to, saying eight bytes follow.
        const WIDE: u32 = u32::MAX;
        let short = distance as f32;
        if f64::from(short) == distance {
            self.write_u32(short.to_bits());
        } else {
            self.write_u32(WIDE);
            self.write_u64(distance.to_bits());
        }
    }

    fn rect(
        &mut self,
        Rect {
            x,
            y,
            width,
            height,
        }: Rect,
    ) {
        self.position(x, y);
        self.floats([width, height]);
    }

    /// A part of a picture. It is in the picture's own pixels, so it stays the
    /// same wherever the picture is drawn.
    fn crop(
        &mut self,
        Rect {
            x,
            y,
            width,
            height,
        }: Rect,
    ) {
        self.floats([x, y, width, height]);
    }

    /// A point or a vector that does not move with the operation.
    fn point(&mut self, Point { x, y }: Point) {
        self.floats([x, y]);
    }

    fn transform(&mut self, Affine(matrix): Affine) {
        self.floats(matrix);
    }

    /// An operation's own transform. Its translation is the anchor when the
    /// geometry is not written relative to one.
    fn placement(&mut self, Affine([a, b, c, d, e, f]): Affine) {
        if self.relative {
            self.floats([a, b, c, d, e, f]);
        } else {
            self.floats([a, b, c, d]);
        }
    }

    fn shape(
        &mut self,
        Shape {
            rect,
            radii,
            smoothing,
        }: Shape,
    ) {
        let Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        } = radii;
        self.rect(rect);
        self.floats([top_left, top_right, bottom_right, bottom_left, smoothing]);
    }

    fn image(
        &mut self,
        Image {
            id,
            size,
            revision,
            opaque,
            pixels: _,
        }: &Image,
    ) {
        (id, size, revision, opaque).hash(self);
    }

    fn shader(
        &mut self,
        ShaderEffect {
            wgsl,
            uniforms,
            cpu,
            #[cfg(feature = "effects")]
            element,
        }: &ShaderEffect,
    ) {
        #[cfg(feature = "effects")]
        if let Some(element) = element {
            return self.element_effect(element);
        }
        wgsl.hash(self);
        uniforms.hash(self);
        cpu.map(|shader| shader as usize).hash(self);
    }

    #[cfg(feature = "effects")]
    fn element_effect(
        &mut self,
        crate::effect::ElementEffect {
            code,
            values,
            images,
            scale,
            time,
            pointer,
            reach,
            input,
            outset,
            stand_in,
        }: &crate::effect::ElementEffect,
    ) {
        (code.id(), input, values.len()).hash(self);
        for &value in values.iter() {
            self.floats([value]);
        }
        images.len().hash(self);
        for picture in images.iter() {
            self.image(&picture.image);
            (picture.sampling, picture.repeat).hash(self);
        }
        self.floats([*scale, *time, *reach]);
        self.floats([outset.top, outset.right, outset.bottom, outset.left]);
        self.optional(*pointer, |this, (at, over)| {
            this.point(at);
            over.hash(this);
        });
        self.optional(stand_in.as_ref(), Self::brush);
    }

    fn stops(&mut self, stops: &[GradientStop]) {
        stops.len().hash(self);
        for &GradientStop { offset, color } in stops {
            self.floats([offset]);
            self.color(color);
        }
    }

    fn brush(&mut self, brush: &Brush) {
        discriminant(brush).hash(self);
        match brush {
            Brush::Solid(color) => self.color(*color),
            Brush::Linear(gradient) => {
                let LinearGradient {
                    start,
                    end,
                    stops,
                    space,
                    extend,
                } = &**gradient;
                self.point(*start);
                self.point(*end);
                self.stops(stops);
                (space, extend).hash(self);
            }
            Brush::Radial(gradient) => {
                let RadialGradient {
                    center,
                    radius,
                    aspect,
                    focus,
                    stops,
                    space,
                    extend,
                } = &**gradient;
                self.point(*center);
                self.floats([*radius, *aspect]);
                focus.is_some().hash(self);
                if let Some((from, start)) = focus {
                    self.point(*from);
                    self.floats([*start]);
                }
                self.stops(stops);
                (space, extend).hash(self);
            }
            Brush::Conic(gradient) => {
                let ConicGradient {
                    center,
                    start_angle,
                    stops,
                    space,
                    extend,
                } = &**gradient;
                self.point(*center);
                self.floats([*start_angle]);
                self.stops(stops);
                (space, extend).hash(self);
            }
            Brush::Image(pattern) => {
                let ImagePattern {
                    image,
                    transform,
                    extend_x,
                    extend_y,
                    quality,
                } = &**pattern;
                self.image(image);
                self.transform(*transform);
                (extend_x, extend_y, quality).hash(self);
            }
        }
    }

    fn path(&mut self, path: &Path) {
        path.verbs().len().hash(self);
        for verb in path.verbs() {
            discriminant(verb).hash(self);
            for point in verb.points() {
                self.position(point.x, point.y);
            }
        }
    }

    fn paint(&mut self, paint: &PathPaint) {
        discriminant(paint).hash(self);
        match paint {
            PathPaint::Fill(rule) => rule.hash(self),
            PathPaint::Stroke(Stroke {
                width,
                cap,
                join,
                miter_limit,
                dashes,
                dash_offset,
            }) => {
                self.floats([*width, *miter_limit, *dash_offset]);
                (cap, join, dashes.len()).hash(self);
                for dash in dashes.iter() {
                    self.floats([*dash]);
                }
            }
        }
    }

    fn filters(&mut self, filters: &[Filter]) {
        filters.len().hash(self);
        for filter in filters {
            discriminant(filter).hash(self);
            match *filter {
                Filter::Blur(v)
                | Filter::Brightness(v)
                | Filter::Contrast(v)
                | Filter::Saturate(v)
                | Filter::HueRotate(v)
                | Filter::Grayscale(v)
                | Filter::Sepia(v)
                | Filter::Invert(v) => self.floats([v]),
                Filter::DropShadow {
                    offset,
                    blur,
                    color,
                } => {
                    self.point(offset);
                    self.floats([blur]);
                    self.color(color);
                }
                Filter::Matrix(matrix) => {
                    for row in matrix.rows() {
                        self.floats(row);
                    }
                }
            }
        }
    }

    fn optional<T>(&mut self, item: Option<T>, encode: impl FnOnce(&mut Self, T)) {
        item.is_some().hash(self);
        if let Some(item) = item {
            encode(self, item);
        }
    }

    fn backdrop(
        &mut self,
        Backdrop {
            shape,
            radii_down,
            filters,
            glass,
            shader,
            #[cfg(feature = "effects")]
            place,
        }: &Backdrop,
    ) {
        self.shape(*shape);
        self.optional(*radii_down, |this, down| {
            let Corners {
                top_left,
                top_right,
                bottom_right,
                bottom_left,
            } = down;
            this.floats([top_left, top_right, bottom_right, bottom_left]);
        });
        self.filters(filters);
        self.optional(
            *glass,
            |this,
             Glass {
                 refraction,
                 thickness,
                 dispersion,
                 rim_light,
                 noise,
             }| {
                this.floats([refraction, thickness, dispersion, rim_light, noise]);
            },
        );
        self.optional(shader.as_ref(), Self::shader);
        #[cfg(feature = "effects")]
        self.optional(*place, |this, (shape, transform)| {
            this.shape(shape);
            this.transform(transform);
        });
    }

    fn layer(&mut self, layer: &Layer) {
        let Layer {
            bounds,
            clip,
            opacity,
            blend,
            isolated,
            filters,
            backdrop,
            mask,
            projection,
        } = layer;
        self.rect(*bounds);
        self.optional(clip.as_ref(), |this, clip| {
            discriminant(clip).hash(this);
            match clip {
                Clip::Shape(shape) => this.shape(*shape),
                Clip::Path(path, rule) => {
                    this.path(path);
                    rule.hash(this);
                }
            }
        });
        self.floats([*opacity]);
        blend.hash(self);
        isolated.hash(self);
        self.filters(filters);
        self.optional(backdrop.as_deref(), Self::backdrop);
        self.optional(mask.as_ref(), |this, Mask { brush, mode }| {
            this.brush(brush);
            mode.hash(this);
        });
        self.optional(*projection, |this, projection| this.floats(projection.0));
    }

    fn op(&mut self, op: &Op) {
        discriminant(op).hash(self);
        match op {
            Op::Rect(RectOp {
                shape,
                brush,
                transform,
            }) => {
                self.shape(*shape);
                self.brush(brush);
                self.placement(*transform);
            }
            Op::Border(BorderOp {
                shape,
                widths,
                brushes,
                style,
                transform,
            }) => {
                let Insets {
                    top,
                    right,
                    bottom,
                    left,
                } = *widths;
                self.shape(*shape);
                self.floats([top, right, bottom, left]);
                for brush in brushes {
                    self.brush(brush);
                }
                style.hash(self);
                self.placement(*transform);
            }
            Op::Shadow(ShadowOp {
                shape,
                color,
                offset,
                blur,
                spread,
                inset,
                transform,
            }) => {
                self.shape(*shape);
                self.color(*color);
                self.point(*offset);
                self.floats([*blur, *spread]);
                inset.hash(self);
                self.placement(*transform);
            }
            Op::Path(PathOp {
                path,
                paint,
                brush,
                transform,
            }) => {
                self.path(path);
                self.paint(paint);
                self.brush(brush);
                self.placement(*transform);
            }
            Op::Glyphs(GlyphRun {
                font,
                size,
                brush,
                glyphs,
                transform,
                coords,
                skew,
                embolden,
            }) => {
                (font, coords, embolden, glyphs.len()).hash(self);
                self.floats([*size, *skew]);
                self.brush(brush);
                for &Glyph { id, x, y } in glyphs.iter() {
                    id.hash(self);
                    self.position(x, y);
                }
                self.placement(*transform);
            }
            Op::Image(ImageOp {
                image,
                dest,
                src,
                quality,
                opacity,
                transform,
            }) => {
                self.image(image);
                self.shape(*dest);
                self.optional(*src, Self::crop);
                quality.hash(self);
                self.floats([*opacity]);
                self.placement(*transform);
            }
            // The revision stands for the picture, as it does for images.
            Op::Video(VideoOp {
                id,
                revision,
                frame: _,
                dest,
                src,
                mirror,
                opacity,
                transform,
            }) => {
                (id, revision, mirror).hash(self);
                self.shape(*dest);
                self.optional(*src, Self::crop);
                self.floats([*opacity]);
                self.placement(*transform);
            }
            Op::Shader(ShaderOp {
                shape,
                effect,
                transform,
            }) => {
                self.shape(*shape);
                self.shader(effect);
                self.placement(*transform);
            }
            Op::PushLayer(layer) => self.layer(layer),
            #[cfg(feature = "3d")]
            Op::Space(crate::SpaceOp {
                space,
                dest,
                opacity,
                transform,
            }) => {
                (space.id, space.revision, space.size).hash(self);
                self.shape(*dest);
                self.floats([*opacity]);
                self.placement(*transform);
            }
            Op::PopLayer => {}
        }
    }
}
