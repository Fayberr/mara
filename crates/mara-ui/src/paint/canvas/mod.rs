//! The painter handed to [`canvas`](crate::canvas) closures.

mod fill;
mod group;
mod hard;
mod text;
mod text_path;

pub use fill::{Fill, Pattern};
pub use group::{DrawGroup, DrawImage};
pub use text::{DrawText, TextSide, TextSize};
pub use text_path::{PathText, PathTextSide, text_on_path};

use super::layers::{
    clip_path, clip_shape, cuts, filters_reach, spread_clearing, transform_filters, transform_path,
};
use super::moved_brush::{fits, similarity, transform_brush};
use super::ops;
use crate::style::{Background, Shadow};
use crate::tree::CanvasBox;
use fill::Kind;
use mara_reactive::{Scope, Signal};
use mara_scene::{
    BlendMode, BorderOp, Clip, FillRule, Image, ImageOp, Layer, LineCap, LineJoin, Mask, MaskMode,
    Op, Path, PathOp, PathPaint, RectOp, ShadowOp, Shape, Stroke,
};
use mara_types::{Affine, Corners, Point, Rect};
use std::sync::Arc;

/// Draws into a canvas. Coordinates are logical pixels from the canvas's top
/// left corner; later calls are on top.
///
/// Gradients fit themselves to the shape they paint.
///
/// [`transform`](Self::transform), the clips and [`group`](Self::group) take a closure and
/// apply to all that is drawn in it. They nest freely, and nothing can be left open.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::DrawText;
///
/// let dial = canvas(|p, size| {
///     let center = Point::new(size.width / 2.0, size.height / 2.0);
///     for hour in 1..=12 {
///         p.rotate(hour as f32 * 30.0, center, |p| {
///             let top = Point::new(center.x, 8.0);
///             p.line(top, Point::new(center.x, 14.0), 2.0, Color::BLACK);
///         });
///     }
///     p.text_with("12:00", center, DrawText::new().center().middle());
/// });
/// ```
#[derive(Default)]
pub struct Painter {
    ops: Vec<Op>,
    /// Everything drawn in the current layer, in coordinates of the canvas.
    area: Rect,
    /// From the current coordinates to those of the canvas.
    transform: Affine,
    /// Whether anything has to be done to an operation: `transform` or `hard`.
    placed: bool,
    /// Draw without smoothing.
    hard: bool,
    /// Layers open around the current drawing.
    depth: u32,
    /// A group in the current layer takes away from what is below it.
    cuts: bool,
    text: text::Letters,
}

impl std::fmt::Debug for Painter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Painter")
            .field("ops", &self.ops)
            .field("transform", &self.transform)
            .finish_non_exhaustive()
    }
}

/// What a canvas closure has drawn.
pub(crate) struct Drawing {
    pub ops: Vec<Op>,
    /// Where it draws, in logical pixels from the content box.
    pub area: Rect,
    /// It used the text style, the scale and the fonts, and must be drawn again when one of
    /// them changes.
    pub text: bool,
    /// The text engine was in use, so text is missing.
    pub starved: bool,
}

impl Painter {
    /// Made inside the effect that draws.
    pub(crate) fn new(canvas: Signal<CanvasBox>) -> Self {
        Self {
            text: text::Letters::new(canvas, Scope::current()),
            ..Self::default()
        }
    }

    pub(crate) fn finish(mut self) -> Drawing {
        // Only a painter swapped for another inside a closure can end like this.
        for _ in 0..self.depth {
            self.ops.push(Op::PopLayer);
        }
        self.isolate(0);
        Drawing {
            ops: self.ops,
            area: self.area,
            text: self.text.used(),
            starved: self.text.starved,
        }
    }

    /// Makes what was drawn from `start` on a group of its own if a group in it cuts, which
    /// would otherwise take away from what is behind.
    fn isolate(&mut self, start: usize) {
        if !std::mem::take(&mut self.cuts) || self.area.is_empty() {
            return;
        }
        let Some(inside) = self.ops.get_mut(start..) else {
            return;
        };
        spread_clearing(inside, self.area);
        let mut all = Layer::new(self.area);
        all.isolated = true;
        self.ops.insert(start, Op::PushLayer(all));
        self.ops.push(Op::PopLayer);
    }

    /// Adds an operation that draws within `area`, both in current coordinates.
    #[inline]
    fn push(&mut self, mut op: Op, mut area: Rect) {
        if self.placed {
            if self.hard {
                op = hard::harden(op);
            }
            ops::transform(&mut op, self.transform);
            area = self.transform.transform_rect(area);
        }
        self.push_placed(op, area);
    }

    /// Adds an operation in coordinates of the canvas.
    #[inline]
    fn push_placed(&mut self, op: Op, area: Rect) {
        self.area = self.area.union(area);
        self.ops.push(op);
    }

    pub fn fill_rect(&mut self, rect: Rect, fill: impl Into<Fill>) {
        self.fill_rounded(rect, 0.0, fill);
    }

    pub fn fill_rounded(&mut self, rect: Rect, radius: impl Into<Corners>, fill: impl Into<Fill>) {
        let shape = Shape::rounded(rect, radius);
        let op = match fill.into() {
            Fill(Kind::Fitted(Background::Image(image))) => Op::Image(ImageOp::new(image, shape)),
            fill => Op::Rect(RectOp::new(shape, fill.brush(rect))),
        };
        self.push(op, rect);
    }

    pub fn circle(&mut self, center: Point, radius: f32, fill: impl Into<Fill>) {
        let rect = Rect::new(
            center.x - radius,
            center.y - radius,
            2.0 * radius,
            2.0 * radius,
        );
        self.fill_rounded(rect, radius, fill);
    }

    /// An outline on the inside of `rect`.
    pub fn stroke_rect(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        width: f32,
        fill: impl Into<Fill>,
    ) {
        let brush = fill.into().brush(rect);
        let op = BorderOp::new(Shape::rounded(rect, radius), width, brush);
        self.push(Op::Border(op), rect);
    }

    /// Fills a path. Where it crosses itself, all of it is filled; for holes see
    /// [`fill_path_rule`](Self::fill_path_rule).
    pub fn fill_path(&mut self, path: impl Into<Arc<Path>>, fill: impl Into<Fill>) {
        self.fill_path_rule(path, FillRule::NonZero, fill);
    }

    /// Fills a path by a rule that says what is inside. With [`FillRule::EvenOdd`] an outline
    /// within an outline is a hole.
    pub fn fill_path_rule(
        &mut self,
        path: impl Into<Arc<Path>>,
        rule: FillRule,
        fill: impl Into<Fill>,
    ) {
        let path = path.into();
        let Some(bounds) = path.bounds() else {
            return;
        };
        let brush = fill.into().brush(bounds);
        let op = PathOp::new(path, PathPaint::Fill(rule), brush);
        self.push(Op::Path(op), bounds);
    }

    /// Strokes with full control over caps, joins and dashes.
    pub fn stroke(&mut self, path: impl Into<Arc<Path>>, stroke: Stroke, fill: impl Into<Fill>) {
        self.stroke_brushed(path.into(), stroke, &fill.into());
    }

    fn stroke_brushed(&mut self, path: Arc<Path>, stroke: Stroke, fill: &Fill) {
        let Some(bounds) = path.bounds() else {
            return;
        };
        let brush = fill.brush(bounds.outset(stroke.width * 0.5));
        let area = bounds.outset(ops::stroke_reach(&stroke));
        let op = PathOp::new(path, PathPaint::Stroke(stroke), brush);
        self.push(Op::Path(op), area);
    }

    /// Like [`stroke`](Self::stroke), but the width and the dashes stay as they are in logical
    /// pixels however the drawing around it is scaled: for outlines and grids of something
    /// that can be zoomed.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    ///
    /// let cx = Scope::new_root();
    /// let zoom = cx.signal(3.0_f32);
    /// let map = canvas(move |p, _| {
    ///     p.scale(zoom.get(), |p| {
    ///         let coast = Path::from_svg("M4 20 Q12 4 30 12").unwrap_or_default();
    ///         p.stroke_fixed(coast, Stroke::new(1.5), Color::hex(0x2563eb));
    ///     });
    /// });
    /// ```
    pub fn stroke_fixed(
        &mut self,
        path: impl Into<Arc<Path>>,
        mut stroke: Stroke,
        fill: impl Into<Fill>,
    ) {
        let (path, fill) = (path.into(), fill.into());
        if let Some(scale) = similarity(self.transform) {
            if scale != 1.0 {
                stroke.width /= scale;
                stroke.dash_offset /= scale;
                if !stroke.dashes.is_empty() {
                    stroke.dashes = stroke.dashes.iter().map(|dash| dash / scale).collect();
                }
            }
            self.stroke_brushed(path, stroke, &fill);
            return;
        }
        // Stretched, the line itself must not be: only its path is.
        let Some(bounds) = path.bounds() else {
            return;
        };
        let to = self.transform;
        let mut path = transform_path(&path, to);
        if self.hard {
            path.set_hard_edges(true);
        }
        let path = Arc::new(path);
        let Some(placed) = path.bounds() else {
            return;
        };
        let mut brush = fill.brush(bounds);
        if fits(&brush, to) {
            transform_brush(&mut brush, to, bounds);
        } else {
            // A stretched round gradient has no brush of its own, so it is fitted anew.
            brush = fill.brush(placed);
        }
        let area = placed.outset(ops::stroke_reach(&stroke));
        let op = PathOp::new(path, PathPaint::Stroke(stroke), brush);
        self.push_placed(Op::Path(op), area);
    }

    /// Strokes with round caps and joins.
    pub fn stroke_path(&mut self, path: impl Into<Arc<Path>>, width: f32, fill: impl Into<Fill>) {
        let mut stroke = Stroke::new(width);
        stroke.cap = LineCap::Round;
        stroke.join = LineJoin::Round;
        self.stroke(path, stroke, fill);
    }

    pub fn line(&mut self, from: Point, to: Point, width: f32, fill: impl Into<Fill>) {
        let mut path = Path::new();
        path.move_to(from).line_to(to);
        self.stroke_path(path, width, fill);
    }

    /// The shadow of a rounded rectangle. Draw it before the shape. For the shadow of
    /// anything else see [`group`](Self::group) with [`Filter::DropShadow`](crate::Filter).
    pub fn shadow(&mut self, rect: Rect, radius: impl Into<Corners>, shadow: Shadow) {
        let mut op = ShadowOp::new(
            Shape::rounded(rect, radius),
            shadow.color,
            shadow.offset,
            shadow.blur,
        );
        op.spread = shadow.spread;
        op.inset = shadow.inset;
        let area = if shadow.inset {
            rect
        } else {
            // Three sigma, where sigma is half the blur radius.
            let grow = (shadow.spread + 1.5 * shadow.blur.max(0.0)).max(0.0);
            rect.translate(shadow.offset).outset(grow)
        };
        self.push(Op::Shadow(op), area);
    }

    /// A picture stretched to `dest`.
    pub fn image(&mut self, image: Image, dest: Rect) {
        self.push(Op::Image(ImageOp::new(image, dest)), dest);
    }

    /// A picture, or a part of it, stretched to `dest`.
    pub fn image_with(&mut self, image: Image, dest: Rect, options: DrawImage) {
        if self.hard && options.opacity < 1.0 {
            return self.group(options.opacity, |p| {
                p.image_with(image, dest, options.opacity(1.0));
            });
        }
        let mut dest = dest;
        let mut src = None;
        if let Some(part) = options.part {
            let all = Rect::new(0.0, 0.0, image.size.0 as f32, image.size.1 as f32);
            let Some(shown) = part.intersect(all) else {
                return;
            };
            let (x, y) = (dest.width / part.width, dest.height / part.height);
            dest = Rect::new(
                dest.x + (shown.x - part.x) * x,
                dest.y + (shown.y - part.y) * y,
                shown.width * x,
                shown.height * y,
            );
            src = Some(shown);
        }
        let mut op = ImageOp::new(image, Shape::rounded(dest, options.radius));
        op.src = src;
        op.quality = fill::quality(options.sharp);
        op.opacity = options.opacity.clamp(0.0, 1.0);
        self.push(Op::Image(op), dest);
    }

    /// Draws in coordinates that `transform` leads from: moved, turned, scaled or slanted.
    ///
    /// Clips, blurs, shadows, patterns and text in it follow.
    pub fn transform<R>(&mut self, transform: Affine, draw: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.transform;
        self.set_transform(outer * transform);
        let result = draw(self);
        self.set_transform(outer);
        result
    }

    fn set_transform(&mut self, transform: Affine) {
        self.transform = transform;
        self.placed = self.hard || transform != Affine::IDENTITY;
    }

    /// Draws without smoothing what the closure draws: each pixel gets all of a shape, a line or
    /// a picture, or nothing of it. For pixel art and technical drawings. Clips cut the same
    /// way. Text and shadows stay smooth, and so do the pixels inside an enlarged picture until
    /// [`sharp`](DrawImage::sharp) is asked for.
    ///
    /// Lines thinner than a device pixel get gaps.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    ///
    /// let plan = canvas(|p, size| {
    ///     p.hard_edges(|p| {
    ///         let far = Point::new(size.width, size.height);
    ///         p.line(Point::new(0.0, 0.0), far, 1.0, Color::BLACK);
    ///     });
    /// });
    /// ```
    pub fn hard_edges<R>(&mut self, draw: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.hard, true);
        self.set_transform(self.transform);
        let result = draw(self);
        self.hard = outer;
        self.set_transform(self.transform);
        result
    }

    /// Draws with the origin at `to`.
    pub fn translate<R>(&mut self, to: Point, draw: impl FnOnce(&mut Self) -> R) -> R {
        self.transform(Affine::translate(to.x, to.y), draw)
    }

    /// Draws everything `factor` times as large, seen from the origin.
    pub fn scale<R>(&mut self, factor: f32, draw: impl FnOnce(&mut Self) -> R) -> R {
        self.transform(Affine::scale(factor, factor), draw)
    }

    /// Draws turned clockwise around a point, in degrees.
    pub fn rotate<R>(
        &mut self,
        degrees: f32,
        around: Point,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let turn = Affine::translate(around.x, around.y)
            * Affine::rotate(degrees.to_radians())
            * Affine::translate(-around.x, -around.y);
        self.transform(turn, draw)
    }

    /// Cuts what is drawn in the closure to a rectangle.
    pub fn clip_rect<R>(&mut self, rect: Rect, draw: impl FnOnce(&mut Self) -> R) -> R {
        self.clip_rounded(rect, 0.0, draw)
    }

    /// Cuts what is drawn in the closure to a rounded rectangle.
    pub fn clip_rounded<R>(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let shape = Shape::rounded(rect, radius);
        let clip = if self.hard {
            clip_path(&hard::path(shape), FillRule::NonZero, self.transform)
        } else {
            clip_shape(shape, self.transform)
        };
        self.clip(clip, draw)
    }

    /// Cuts what is drawn in the closure to the inside of a path, by the rule given.
    pub fn clip_path<R>(
        &mut self,
        path: impl Into<Arc<Path>>,
        rule: FillRule,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let mut path = path.into();
        if self.hard {
            hard::set(&mut path);
        }
        let clip = clip_path(&path, rule, self.transform);
        self.clip(clip, draw)
    }

    fn clip<R>(&mut self, (clip, bounds): (Clip, Rect), draw: impl FnOnce(&mut Self) -> R) -> R {
        let (start, outer) = self.open();
        let result = draw(self);
        self.close(start, outer, |inner| {
            let shown = inner.intersect(bounds)?;
            let mut layer = Layer::new(shown);
            layer.clip = Some(clip);
            Some(layer)
        });
        result
    }

    /// Draws a group that is put on the picture as a whole, with an opacity, a blend mode,
    /// filters and a mask. See [`DrawGroup`].
    pub fn group<R>(
        &mut self,
        options: impl Into<DrawGroup>,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let options = options.into();
        if options.is_plain() {
            let start = self.ops.len();
            let outer = std::mem::replace(&mut self.area, Rect::ZERO);
            let around = std::mem::take(&mut self.cuts);
            let result = draw(self);
            self.isolate(start);
            self.cuts = around;
            self.area = self.area.union(outer);
            return result;
        }
        let blend = options.blend;
        if blend.clears_outside() {
            // It gets the bounds of all around it, and what it draws keeps its own.
            let mut inside = options;
            inside.blend = BlendMode::Normal;
            if !inside.is_plain() {
                return self.draw_group(Self::only(blend), |p| p.draw_group(inside, draw));
            }
            return self.draw_group(Self::only(blend), draw);
        }
        self.draw_group(options, draw)
    }

    fn only(blend: BlendMode) -> DrawGroup {
        DrawGroup::new().blend(blend)
    }

    fn draw_group<R>(&mut self, options: DrawGroup, draw: impl FnOnce(&mut Self) -> R) -> R {
        let around = std::mem::take(&mut self.cuts) || cuts(options.blend);
        let (start, outer) = self.open();
        let result = draw(self);
        let to = self.transform;
        self.close(start, outer, |inner| group_layer(options, inner, to));
        if std::mem::replace(&mut self.cuts, around)
            && let Some((Op::PushLayer(layer), inside)) = self
                .ops
                .get_mut(start..)
                .and_then(|ops| ops.split_first_mut())
        {
            spread_clearing(inside, layer.bounds);
        }
        result
    }

    /// Opens a layer whose properties [`close`](Self::close) fills in.
    fn open(&mut self) -> (usize, Rect) {
        self.ops.push(Op::PushLayer(Layer::new(Rect::ZERO)));
        self.depth += 1;
        let outer = std::mem::replace(&mut self.area, Rect::ZERO);
        (self.ops.len() - 1, outer)
    }

    /// Ends a layer. `layer` gets the area drawn in it, and gives none if nothing shows. The
    /// bounds of the layer are where it draws.
    fn close(&mut self, start: usize, outer: Rect, layer: impl FnOnce(Rect) -> Option<Layer>) {
        // The closure can have put another painter in this one's place.
        let Some(Op::PushLayer(open)) = self.ops.get_mut(start).filter(|_| self.depth > 0) else {
            return;
        };
        self.depth -= 1;
        let inner = std::mem::replace(&mut self.area, outer);
        let matters = |l: &Layer| !l.bounds.is_empty() || l.blend.clears_outside();
        match layer(inner).filter(matters) {
            Some(layer) => {
                self.area = self.area.union(layer.bounds);
                *open = layer;
                self.ops.push(Op::PopLayer);
            }
            None => self.ops.truncate(start),
        }
    }
}

/// The layer of a group that draws in `inner`, a place in the canvas. `to` leads there from
/// the coordinates its options are in.
fn group_layer(options: DrawGroup, inner: Rect, to: Affine) -> Option<Layer> {
    if options.blend.clears_outside() {
        let mut layer = Layer::new(inner);
        layer.blend = options.blend;
        return Some(layer);
    }
    if inner.is_empty() || options.opacity.is_nan() || options.opacity <= 0.0 {
        return None;
    }
    let mut layer = Layer::new(inner);
    layer.opacity = options.opacity.min(1.0);
    layer.blend = options.blend;
    layer.isolated = options.isolated;
    layer.filters = options.filters.0;
    transform_filters(&mut layer, to);
    let reach = filters_reach(&layer.filters);
    if reach > 0.0 {
        // The renderers round the reach of a blur up to whole pixels.
        layer.bounds = inner.outset(reach + 1.0);
    }
    if let Some((area, fill)) = options.mask {
        let mut brush = fill.brush(area);
        transform_brush(&mut brush, to, area);
        layer.mask = Some(Mask::new(brush, MaskMode::Alpha));
        let (clip, bounds) = clip_shape(Shape::rect(area), to);
        layer.clip = Some(clip);
        layer.bounds = layer.bounds.intersect(bounds)?;
    }
    Some(layer)
}

#[cfg(test)]
mod tests;
