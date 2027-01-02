//! Turns the operations of a scene into those of a page. What the file cannot show as shapes
//! is drawn by the renderer for the processor and put there as a picture, only that part.

use super::canvas::{Canvas, Round};
use super::file::{File, Num, Ref};
use super::font::Fonts;
use super::picture::{self, Jpeg, Placed};
use super::shade::{Channel, Shade};
use super::{Error, glyphs};
use crate::text::SharedText;
use mara_cpu::{CpuRenderer, Target};
use mara_scene::{
    BlendMode, BorderOp, BorderStyle, Brush, Clip, Damage, FillRule, Filter, Image, ImageId,
    ImageOp, Layer, LineCap, LineJoin, MaskMode, Op, Path, PathOp, PathPaint, RectOp, Sampling,
    Scene, ShadowOp, Shape,
};
use mara_types::{Affine, Color, Corners, Point, Rect};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

/// Pixels of one picture at most. A larger one gets coarser.
const MOST_PIXELS: f32 = 48.0 * 1024.0 * 1024.0;

/// What all pages share.
pub(super) struct Shared<'a> {
    pub file: File<'a>,
    pub fonts: Fonts,
    pub text: SharedText,
    renderer: CpuRenderer,
    images: HashMap<(ImageId, u64, bool), Placed>,
    /// Files that images were read from, until the image is written.
    pub originals: HashMap<ImageId, Arc<[u8]>>,
    pub color_glyphs: glyphs::ColorGlyphs,
    states: HashMap<String, Ref>,
}

impl<'a> Shared<'a> {
    pub fn new(file: File<'a>, text: SharedText) -> Self {
        Self {
            file,
            fonts: Fonts::default(),
            text,
            renderer: CpuRenderer::new(),
            images: HashMap::new(),
            originals: HashMap::new(),
            color_glyphs: HashMap::new(),
            states: HashMap::new(),
        }
    }

    /// A graphics state with these entries, written once.
    fn state(&mut self, entries: &str) -> Result<Ref, Error> {
        if let Some(&id) = self.states.get(entries) {
            return Ok(id);
        }
        let id = self.file.add(&format!("<<{entries}>>"))?;
        self.states.insert(entries.to_owned(), id);
        Ok(id)
    }

    /// An image of the app, written once however often it is shown.
    fn image(&mut self, image: &Image, smooth: bool) -> Result<Placed, Error> {
        let original = self.originals.remove(&image.id);
        let jpeg = original.and_then(|bytes| Some((Jpeg::read(&bytes)?, bytes)));
        let key = (image.id, image.revision, smooth);
        if let Some(&placed) = self.images.get(&key) {
            return Ok(placed);
        }
        match jpeg {
            Some((jpeg, bytes)) if jpeg.shown_size() == image.size => {
                let placed = jpeg.write(&mut self.file, &bytes)?;
                self.images.insert((image.id, image.revision, true), placed);
                self.images
                    .insert((image.id, image.revision, false), placed);
                Ok(placed)
            }
            _ => {
                let placed = picture::pixels(&mut self.file, image, smooth)?;
                self.images.insert(key, placed);
                Ok(placed)
            }
        }
    }
}

/// How a brush is put on what is drawn.
pub(super) enum Ink {
    Nothing,
    Solid(Color),
    Pattern(Ref),
    /// Cut out of a picture of the brush.
    Picture,
}

pub(super) struct Painter<'p, 'a> {
    pub shared: &'p mut Shared<'a>,
    pub canvas: Canvas,
    pub ops: &'p [Op],
    /// The part of the scene that is on this page.
    pub region: Rect,
    /// The scene goes on above or below the region.
    pub sliced: bool,
    /// Inside a group that is put together by itself before it gets to the page.
    grouped: bool,
    /// Something on the page is mixed with what is below it, so the paper has to be there.
    pub needs_paper: bool,
}

impl<'p, 'a> Painter<'p, 'a> {
    pub fn new(
        shared: &'p mut Shared<'a>,
        canvas: Canvas,
        ops: &'p [Op],
        region: Rect,
        sliced: bool,
    ) -> Self {
        Self {
            shared,
            canvas,
            ops,
            region,
            sliced,
            grouped: false,
            needs_paper: false,
        }
    }

    pub fn paint(&mut self, range: Range<usize>) -> Result<(), Error> {
        let ops = self.ops;
        let mut at = range.start;
        while at < range.end {
            let Some(op) = ops.get(at) else {
                break;
            };
            match op {
                Op::PushLayer(layer) => {
                    let end = closing(ops, at).min(range.end);
                    if layer.bounds.intersect(self.region).is_some() {
                        self.layer(layer, at, end)?;
                    }
                    at = end;
                }
                Op::PopLayer => {}
                op => {
                    if reach(op).is_none_or(|r| touches(r, self.region)) {
                        self.op(op, at)?;
                    }
                }
            }
            at += 1;
        }
        Ok(())
    }

    fn op(&mut self, op: &Op, at: usize) -> Result<(), Error> {
        match op {
            Op::Rect(o) => {
                let outline = |canvas: &mut Canvas| canvas.shape(o.shape, o.transform);
                self.fill(
                    outline,
                    FillRule::NonZero,
                    &o.brush,
                    o.transform,
                    o.shape.rect,
                )
            }
            Op::Border(o) => self.border(o),
            Op::Shadow(o) => self.shadow(o, at),
            Op::Path(o) => self.path(o),
            Op::Glyphs(run) => self.glyphs(run, true),
            Op::Image(o) => self.image(o),
            Op::Video(_) | Op::Shader(_) => self.op_picture(op),
            #[cfg(feature = "3d")]
            Op::Space(_) => self.op_picture(op),
            Op::PushLayer(_) | Op::PopLayer => Ok(()),
        }
    }

    /// Prepares a brush for an operation that covers `area` of its own space. Sets the
    /// opacity, so it stands between [`Canvas::save`] and [`Canvas::restore`] if it is a
    /// pattern.
    pub fn ink(&mut self, brush: &Brush, transform: Affine, area: Rect) -> Result<Ink, Error> {
        let shade = match brush {
            Brush::Solid(color) => return self.solid(*color),
            Brush::Linear(_) | Brush::Radial(_) => {
                let stops = match brush {
                    Brush::Linear(g) => &g.stops,
                    Brush::Radial(g) => &g.stops,
                    _ => return Ok(Ink::Picture),
                };
                match &stops[..] {
                    [] => return Ok(Ink::Nothing),
                    [one] => return self.solid(one.color),
                    _ => Shade::new(brush, area),
                }
            }
            Brush::Conic(_) | Brush::Image(_) => None,
        };
        let Some(shade) = shade else {
            return Ok(Ink::Picture);
        };
        match shade.alpha() {
            Some(alpha) if alpha <= 0.0 => return Ok(Ink::Nothing),
            Some(alpha) => self.opacity(alpha)?,
            None => {
                let area = transform.transform_rect(area);
                let mask = self.shade_mask(&shade, Channel::Alpha, transform, area)?;
                self.canvas.state(mask);
            }
        }
        let pattern = shade.pattern(Channel::Color, self.canvas.base * transform);
        Ok(Ink::Pattern(self.shared.file.add(&pattern)?))
    }

    fn solid(&mut self, color: Color) -> Result<Ink, Error> {
        if color.a.is_nan() || color.a <= 0.0 {
            return Ok(Ink::Nothing);
        }
        self.opacity(color.a)?;
        Ok(Ink::Solid(color))
    }

    fn opacity(&mut self, alpha: f32) -> Result<(), Error> {
        if alpha < 1.0 || self.canvas.has_state() {
            let alpha = Num(alpha.clamp(0.0, 1.0));
            let state = self.shared.state(&format!("/ca {alpha}/CA {alpha}"))?;
            self.canvas.state(state);
        }
        Ok(())
    }

    /// A state that lets things through as far as a gradient says, within `area` of the scene.
    fn shade_mask(
        &mut self,
        shade: &Shade,
        channel: Channel,
        transform: Affine,
        area: Rect,
    ) -> Result<Ref, Error> {
        let pattern = self.shared.file.add(&shade.pattern(channel, transform))?;
        let mut canvas = Canvas::new(Affine::IDENTITY);
        let area = area.outset(2.0);
        canvas.fill_pattern(pattern);
        canvas.rect(area);
        canvas.fill(FillRule::NonZero);
        let form = self.form(&canvas, area, "/S/Transparency/CS/DeviceGray/I true")?;
        self.shared
            .state(&format!("/SMask<</S/Luminosity/G {form}>>"))
    }

    /// Writes a stream that is drawn as one thing.
    fn form(&mut self, canvas: &Canvas, area: Rect, group: &str) -> Result<Ref, Error> {
        let id = self.shared.file.reserve();
        let entries = format!(
            "/Type/XObject/Subtype/Form/BBox[{} {} {} {}]/Group<<{group}>>/Resources{}",
            Num(area.x),
            Num(area.y),
            Num(area.right()),
            Num(area.bottom()),
            canvas.resources
        );
        self.shared
            .file
            .stream(id, &entries, canvas.code.as_bytes())?;
        Ok(id)
    }

    pub fn fill(
        &mut self,
        outline: impl Fn(&mut Canvas),
        rule: FillRule,
        brush: &Brush,
        transform: Affine,
        area: Rect,
    ) -> Result<(), Error> {
        let plain = matches!(brush, Brush::Solid(_));
        if !plain {
            self.canvas.save();
        }
        match self.ink(brush, transform, area)? {
            Ink::Nothing => {}
            Ink::Solid(color) => {
                self.canvas.fill_color(color);
                outline(&mut self.canvas);
                self.canvas.fill(rule);
            }
            Ink::Pattern(pattern) => {
                self.canvas.fill_pattern(pattern);
                outline(&mut self.canvas);
                self.canvas.fill(rule);
            }
            Ink::Picture => {
                outline(&mut self.canvas);
                self.canvas.clip(rule);
                self.brush_picture(brush, transform, area)?;
            }
        }
        if !plain {
            self.canvas.restore();
        }
        Ok(())
    }

    /// Fills an area with a picture of a brush, for an outline that cuts it.
    pub fn brush_picture(
        &mut self,
        brush: &Brush,
        transform: Affine,
        area: Rect,
    ) -> Result<(), Error> {
        // Past the edge, so that the outline alone decides where it ends.
        let margin = 2.0 / scale_of(transform).max(1e-3);
        let mut op = RectOp::new(Shape::rect(area.outset(margin)), brush.clone());
        op.transform = transform;
        let region = transform.transform_rect(area).outset(1.0);
        self.picture(vec![Op::Rect(op)], region, Color::TRANSPARENT, 1.0)
    }

    fn path(&mut self, op: &PathOp) -> Result<(), Error> {
        let Some(bounds) = op.path.bounds() else {
            return Ok(());
        };
        let stroke = match &op.paint {
            PathPaint::Fill(rule) => {
                let outline = |canvas: &mut Canvas| canvas.path(&op.path, op.transform);
                return self.fill(outline, *rule, &op.brush, op.transform, bounds);
            }
            PathPaint::Stroke(stroke) => stroke,
        };
        if stroke.width.is_nan() || stroke.width <= 0.0 {
            return Ok(());
        }
        let area = bounds.outset(crate::paint::stroke_reach(stroke));
        self.canvas.save();
        match self.ink(&op.brush, op.transform, area)? {
            Ink::Nothing => {}
            Ink::Picture => self.op_picture(&Op::Path(op.clone()))?,
            ink => {
                match ink {
                    Ink::Pattern(pattern) => self.canvas.stroke_pattern(pattern),
                    Ink::Solid(color) => self.canvas.stroke_color(color),
                    _ => {}
                }
                if op.transform != Affine::IDENTITY {
                    self.canvas.transform(op.transform);
                }
                let (cap, join) = (
                    match stroke.cap {
                        LineCap::Butt => 0,
                        LineCap::Round => 1,
                        LineCap::Square => 2,
                    },
                    match stroke.join {
                        LineJoin::Miter => 0,
                        LineJoin::Round => 1,
                        LineJoin::Bevel => 2,
                    },
                );
                let code = &mut self.canvas.code;
                let _ = write!(
                    code,
                    "{} w {cap} J {join} j {} M ",
                    Num(stroke.width),
                    Num(stroke.miter_limit.max(1.0))
                );
                let sound = |d: &f32| d.is_finite() && *d >= 0.0;
                if stroke.dashes.iter().all(sound) && stroke.dashes.iter().sum::<f32>() > 1e-3 {
                    code.push('[');
                    for dash in stroke.dashes.iter() {
                        let _ = write!(code, "{} ", Num(*dash));
                    }
                    // Only a start at or after the first dash is allowed.
                    let once: f32 = stroke.dashes.iter().sum();
                    let twice = if stroke.dashes.len() % 2 == 1 {
                        2.0
                    } else {
                        1.0
                    };
                    let start = stroke.dash_offset.rem_euclid(once * twice);
                    let _ = write!(code, "] {} d", Num(start));
                }
                code.push('\n');
                self.canvas.path(&op.path, Affine::IDENTITY);
                self.canvas.code.push_str("S\n");
            }
        }
        self.canvas.restore();
        Ok(())
    }

    fn border(&mut self, op: &BorderOp) -> Result<(), Error> {
        let w = op.widths;
        let widths = [w.top, w.right, w.bottom, w.left].map(|v| v.max(0.0));
        if op.shape.rect.is_empty() {
            return Ok(());
        }
        let outer = Round::new(op.shape);
        let outline = if op.style == BorderStyle::Solid {
            outer.ring(widths)
        } else {
            mara_cpu::coverage::border_pattern_outline(op.shape, op.widths, op.style, op.transform)
        };
        let t = op.transform;
        let sides: Vec<usize> = (0..4).filter(|&i| widths[i] > 0.0).collect();
        let Some(&first) = sides.first() else {
            return Ok(());
        };
        if sides.iter().all(|&i| op.brushes[i] == op.brushes[first]) {
            let draw = |canvas: &mut Canvas| canvas.path(&outline, t);
            return self.fill(
                draw,
                FillRule::NonZero,
                &op.brushes[first],
                t,
                op.shape.rect,
            );
        }
        let mut done = [false; 4];
        for &side in &sides {
            if done[side] {
                continue;
            }
            self.canvas.save();
            for &other in &sides {
                if op.brushes[other] == op.brushes[side] {
                    done[other] = true;
                    self.canvas.path(&sector(op.shape.rect, widths, other), t);
                }
            }
            self.canvas.clip(FillRule::NonZero);
            let draw = |canvas: &mut Canvas| canvas.path(&outline, t);
            self.fill(draw, FillRule::NonZero, &op.brushes[side], t, op.shape.rect)?;
            self.canvas.restore();
        }
        Ok(())
    }

    fn shadow(&mut self, op: &ShadowOp, at: usize) -> Result<(), Error> {
        if op.shape.rect.is_empty() || op.color.a <= 0.0 {
            return Ok(());
        }
        let after = self.ops.get(at + 1..).unwrap_or_default();
        let covered = mara_cpu::coverage::under_box(op, after);
        let sigma = (op.blur * 0.5).max(0.0);
        let sharp = op.blur.is_nan() || sigma * scale_of(op.transform) < 0.25;
        let spread = if op.inset { -op.spread } else { op.spread };
        let cast = spread_shape(op.shape, op.offset, spread);
        let t = op.transform;
        if sharp {
            self.canvas.save();
            let mut outline = Path::new();
            let around = op.shape.rect.union(cast.rect).outset(10.0);
            append(&mut outline, &Path::rect(around));
            if op.inset {
                self.canvas.shape(op.shape, t);
                self.canvas.clip(FillRule::NonZero);
                append(&mut outline, &cast.to_path());
            } else {
                append(&mut outline, &op.shape.to_path());
                if !covered {
                    self.canvas.path(&outline, t);
                    self.canvas.clip(FillRule::EvenOdd);
                }
                outline = cast.to_path();
            }
            let brush = Brush::Solid(op.color);
            let draw = |canvas: &mut Canvas| canvas.path(&outline, t);
            self.fill(draw, FillRule::EvenOdd, &brush, t, around)?;
            self.canvas.restore();
            return Ok(());
        }
        let reach = sigma * 3.2 + 2.0;
        if !covered || op.inset {
            let area = if op.inset {
                op.shape.rect
            } else {
                cast.rect.outset(reach)
            };
            let region = t.transform_rect(area);
            return self.picture(vec![Op::Shadow(*op)], region, Color::TRANSPARENT, 1.0);
        }
        // Nothing but the blur shows, and a blur needs few pixels.
        let sigma = sigma * scale_of(t);
        let mut rect = RectOp::new(cast, op.color);
        rect.transform = t;
        let region = t.transform_rect(cast.rect).outset(sigma * 3.2 + 2.0);
        let mut layer = Layer::new(region);
        layer.filters = [Filter::Blur(sigma)].into();
        let ops = vec![Op::PushLayer(layer), Op::Rect(rect), Op::PopLayer];
        self.picture(ops, region, Color::TRANSPARENT, (4.0 / sigma).min(1.0))
    }

    fn image(&mut self, op: &ImageOp) -> Result<(), Error> {
        let (width, height) = (op.image.size.0 as f32, op.image.size.1 as f32);
        let all = Rect::new(0.0, 0.0, width, height);
        let part = op.src.unwrap_or(all);
        let dest = op.dest.rect;
        if part.is_empty()
            || dest.is_empty()
            || !op.image.has_valid_pixel_count()
            || op.opacity.is_nan()
            || op.opacity <= 0.0
        {
            return Ok(());
        }
        let placed = self
            .shared
            .image(&op.image, op.quality == Sampling::Linear)?;
        self.canvas.save();
        if part != all || op.dest.normalized_radii() != Corners::ZERO {
            self.canvas.shape(op.dest, op.transform);
            self.canvas.clip(FillRule::NonZero);
        }
        self.opacity(op.opacity)?;
        let (sx, sy) = (dest.width / part.width, dest.height / part.height);
        let to_dest = Affine::translate(dest.x - part.x * sx, dest.y - part.y * sy)
            * Affine::scale(width * sx, height * sy);
        self.canvas.transform(op.transform * to_dest * placed.turn);
        self.canvas.object(placed.id);
        self.canvas.restore();
        Ok(())
    }

    fn op_picture(&mut self, op: &Op) -> Result<(), Error> {
        let region = reach(op).unwrap_or(self.region);
        self.picture(vec![op.clone()], region, Color::TRANSPARENT, 1.0)
    }

    /// Draws operations of the scene as a picture of `region`, with `detail` pixels per pixel
    /// of the scene.
    fn picture(
        &mut self,
        ops: Vec<Op>,
        region: Rect,
        clear: Color,
        detail: f32,
    ) -> Result<(), Error> {
        let Some(region) = region.intersect(self.region.outset(2.0)) else {
            return Ok(());
        };
        let region = Rect::from(region.round_out());
        let pixels = region.width * region.height;
        let detail = detail.min((MOST_PIXELS / pixels).sqrt());
        let size = |v: f32| (v * detail).ceil().max(1.0);
        let (width, height) = (size(region.width), size(region.height));
        // Whole pixels, which may change the scale by a fraction of one.
        let (sx, sy) = (width / region.width, height / region.height);
        let back = Affine::translate(-region.x, -region.y);
        let text = self.shared.text.lock();
        let ops: Vec<Op> = ops
            .into_iter()
            .map(|mut op| {
                crate::paint::transform(&mut op, back);
                if detail != 1.0 {
                    crate::paint::scale_for_export(&mut op, detail, Affine::scale(sx, sy));
                }
                if let Op::Glyphs(run) = &mut op {
                    run.font = text.shared_font(run.font);
                }
                op
            })
            .collect();
        drop(text);
        let (width, height) = (width as u32, height as u32);
        let count = width as usize * height as usize;
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(count)
            .map_err(|_| Error::TooLarge)?;
        buffer.resize(count, 0);
        let scene = Scene::from_ops((width, height), clear, ops);
        self.shared.renderer.render(
            &scene,
            &Damage::Full,
            &mut self.shared.text,
            &mut Target::new(&mut buffer, width, height),
        );
        if buffer.iter().all(|&p| p >> 24 == 0) {
            return Ok(());
        }
        let image =
            Image::from_premul_bgra8(width, height, buffer.into()).map_err(|_| Error::TooLarge)?;
        let placed = picture::pixels(&mut self.shared.file, &image, true)?;
        self.canvas.save();
        self.canvas.transform(
            Affine::translate(region.x, region.y)
                * Affine::scale(region.width, region.height)
                * placed.turn,
        );
        self.canvas.object(placed.id);
        self.canvas.restore();
        Ok(())
    }

    fn clip_to(&mut self, layer: &Layer) {
        let within = match &layer.clip {
            Some(Clip::Shape(shape)) => {
                self.canvas.shape(*shape, Affine::IDENTITY);
                self.canvas.clip(FillRule::NonZero);
                inside(shape.rect, layer.bounds)
            }
            Some(Clip::Path(path, rule)) => {
                if path.is_empty() {
                    self.canvas.rect(Rect::ZERO);
                }
                self.canvas.path(path, Affine::IDENTITY);
                self.canvas.clip(*rule);
                path.bounds().is_some_and(|b| inside(b, layer.bounds))
            }
            None => false,
        };
        if !within {
            self.canvas.rect(layer.bounds);
            self.canvas.clip(FillRule::NonZero);
        }
    }

    /// Draws the layer that opens at `at` and closes at `end`.
    fn layer(&mut self, layer: &Layer, at: usize, end: usize) -> Result<(), Error> {
        let inner = at + 1..end;
        if !layer.requires_offscreen() {
            self.canvas.save();
            self.clip_to(layer);
            self.paint(inner)?;
            self.canvas.restore();
            return Ok(());
        }
        let group = group_entries(layer);
        let reads = layer.backdrop.is_some() || layer.blend.shares().is_some();
        if reads && !self.grouped {
            self.needs_paper = true;
            return self.over_backdrop(layer, at, end);
        }
        let mask = match &layer.mask {
            None => Some(None),
            Some(mask) => match &mask.brush {
                Brush::Linear(_) | Brush::Radial(_) => {
                    Shade::new(&mask.brush, layer.bounds).map(|shade| Some((shade, mask.mode)))
                }
                _ => None,
            },
        };
        let (Some(mask), Some(group), false) =
            (mask, group, reads || reads_below(&self.ops[inner.clone()]))
        else {
            // Blended with the page by the file, everything else is in the picture.
            let mut ops = self.ops[at..=end].to_vec();
            let blend = layer.blend.shares().is_none().then_some(layer.blend);
            if let (Some(Op::PushLayer(layer)), Some(_)) = (ops.first_mut(), blend) {
                layer.blend = BlendMode::Normal;
            }
            self.canvas.save();
            if let Some(name) = blend.and_then(blend_name) {
                let state = self.shared.state(&format!("/BM/{name}"))?;
                self.canvas.state(state);
                self.needs_paper = true;
            }
            // Turned in space it can show beside its bounds.
            let region = layer.projection.map_or(layer.bounds, |p| {
                crate::paint::project_rect(p, layer.bounds, self.region)
            });
            self.picture(ops, region, Color::TRANSPARENT, 1.0)?;
            self.canvas.restore();
            return self.hidden_text(layer, inner);
        };
        let Some(area) = layer.bounds.intersect(self.region.outset(2.0)) else {
            return Ok(());
        };
        let base = std::mem::replace(&mut self.canvas, Canvas::new(Affine::IDENTITY));
        let grouped = std::mem::replace(&mut self.grouped, true);
        self.clip_to(layer);
        let painted = self.paint(inner);
        self.grouped = grouped;
        let canvas = std::mem::replace(&mut self.canvas, base);
        painted?;
        let form = self.form(&canvas, area, "/S/Transparency/CS/DeviceRGB/I true")?;
        self.canvas.save();
        if let Some((shade, mode)) = mask {
            let channel = match mode {
                MaskMode::Alpha => Channel::Alpha,
                MaskMode::Luminance => Channel::Luminance,
            };
            let state = self.shade_mask(&shade, channel, Affine::IDENTITY, area)?;
            self.canvas.state(state);
        }
        if !group.is_empty() {
            self.needs_paper |= layer.blend != BlendMode::Normal;
            let state = self.shared.state(&group)?;
            self.canvas.state(state);
        }
        self.canvas.object(form);
        self.canvas.restore();
        Ok(())
    }

    /// A layer that changes what is below it. That becomes a picture, and the content of the
    /// layer stays what it is if nothing else happens to it.
    fn over_backdrop(&mut self, layer: &Layer, at: usize, end: usize) -> Result<(), Error> {
        let plain = layer.opacity == 1.0
            && layer.blend == BlendMode::Normal
            && layer.filters.is_empty()
            && layer.mask.is_none()
            && layer.projection.is_none();
        let last = if plain { at } else { end };
        let mut ops = self.ops[..=last].to_vec();
        let mut open = 0_usize;
        for op in &ops {
            match op {
                Op::PushLayer(_) => open += 1,
                Op::PopLayer => open = open.saturating_sub(1),
                _ => {}
            }
        }
        ops.extend(std::iter::repeat_n(Op::PopLayer, open));
        self.canvas.save();
        self.clip_to(layer);
        let mut region = layer.bounds;
        if let (true, Some(backdrop)) = (plain, &layer.backdrop) {
            let round = Round::backdrop(backdrop);
            region = region.intersect(round.rect).unwrap_or(Rect::ZERO);
            self.canvas.save();
            self.canvas.path(&round.path(), Affine::IDENTITY);
            self.canvas.clip(FillRule::NonZero);
            self.picture(ops, region, Color::WHITE, 1.0)?;
            self.canvas.restore();
            self.paint(at + 1..end)?;
            self.canvas.restore();
            return Ok(());
        }
        self.picture(ops, region, Color::WHITE, 1.0)?;
        self.canvas.restore();
        self.hidden_text(layer, at + 1..end)
    }

    /// The text of a layer that was drawn as a picture, to be found and copied.
    fn hidden_text(&mut self, layer: &Layer, range: Range<usize>) -> Result<(), Error> {
        if layer.projection.is_some() || layer.opacity <= 0.0 {
            return Ok(());
        }
        let ops = self.ops;
        let mut at = range.start;
        while at < range.end {
            match &ops[at] {
                // Turned in space, so it is not known where it shows.
                Op::PushLayer(inner) if inner.projection.is_some() => at = closing(ops, at),
                Op::Glyphs(run) => self.glyphs(run, false)?,
                _ => {}
            }
            at += 1;
        }
        Ok(())
    }
}

/// The graphics state that puts a group on the page, or nothing if the file has no such one.
fn group_entries(layer: &Layer) -> Option<String> {
    if !layer.filters.is_empty() || layer.projection.is_some() {
        return None;
    }
    let mut out = String::new();
    if layer.opacity != 1.0 {
        let _ = write!(out, "/ca {}", Num(layer.opacity.clamp(0.0, 1.0)));
    }
    if layer.blend != BlendMode::Normal {
        let _ = write!(out, "/BM/{}", blend_name(layer.blend)?);
    }
    Some(out)
}

fn blend_name(mode: BlendMode) -> Option<&'static str> {
    Some(match mode {
        BlendMode::Normal => return None,
        BlendMode::Multiply => "Multiply",
        BlendMode::Screen => "Screen",
        BlendMode::Overlay => "Overlay",
        BlendMode::Darken => "Darken",
        BlendMode::Lighten => "Lighten",
        BlendMode::ColorDodge => "ColorDodge",
        BlendMode::ColorBurn => "ColorBurn",
        BlendMode::HardLight => "HardLight",
        BlendMode::SoftLight => "SoftLight",
        BlendMode::Difference => "Difference",
        BlendMode::Exclusion => "Exclusion",
        BlendMode::Hue => "Hue",
        BlendMode::Saturation => "Saturation",
        BlendMode::Color => "Color",
        BlendMode::Luminosity => "Luminosity",
        _ => return None,
    })
}

/// Whether operations change what is below them within their own group.
fn reads_below(ops: &[Op]) -> bool {
    let mut at = 0;
    while let Some(op) = ops.get(at) {
        if let Op::PushLayer(layer) = op {
            if layer.backdrop.is_some() || layer.blend.shares().is_some() {
                return true;
            }
            if layer.requires_offscreen() {
                // That group is put together by itself.
                at = closing(ops, at);
            }
        }
        at += 1;
    }
    false
}

/// Where the layer that opens at `at` closes.
fn closing(ops: &[Op], at: usize) -> usize {
    let mut depth = 0;
    for (n, op) in ops.iter().enumerate().skip(at) {
        match op {
            Op::PushLayer(_) => depth += 1,
            Op::PopLayer => {
                depth -= 1;
                if depth == 0 {
                    return n;
                }
            }
            _ => {}
        }
    }
    ops.len().saturating_sub(1)
}

/// All of the scene that an operation can draw on. `None` if that is not known.
fn reach(op: &Op) -> Option<Rect> {
    let (rect, t) = match op {
        Op::Rect(o) => (o.shape.rect, o.transform),
        Op::Border(o) => (o.shape.rect, o.transform),
        Op::Shadow(o) if o.inset => (o.shape.rect, o.transform),
        Op::Shadow(o) => {
            let far = o.spread.max(0.0) + o.blur.max(0.0) * 1.6 + 2.0;
            (o.shape.rect.translate(o.offset).outset(far), o.transform)
        }
        Op::Path(o) => {
            let bounds = o.path.bounds()?;
            let far = match &o.paint {
                PathPaint::Fill(_) => 0.0,
                PathPaint::Stroke(stroke) => crate::paint::stroke_reach(stroke),
            };
            (bounds.outset(far), o.transform)
        }
        Op::Image(o) => (o.dest.rect, o.transform),
        Op::Video(o) => (o.dest.rect, o.transform),
        Op::Shader(o) => (o.shape.rect, o.transform),
        #[cfg(feature = "3d")]
        Op::Space(o) => (o.dest.rect, o.transform),
        Op::Glyphs(_) | Op::PushLayer(_) | Op::PopLayer => return None,
    };
    Some(t.transform_rect(rect))
}

/// Like an intersection, but lines without a height count too.
fn touches(a: Rect, b: Rect) -> bool {
    a.x <= b.right() && a.right() >= b.x && a.y <= b.bottom() && a.bottom() >= b.y
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

/// How much larger a transform makes things, on average.
pub(super) fn scale_of(t: Affine) -> f32 {
    let [a, b, c, d, _, _] = t.0;
    (a * d - b * c).abs().sqrt()
}

pub(super) fn append(path: &mut Path, other: &Path) {
    use mara_scene::PathVerb::{Close, CubicTo, LineTo, MoveTo, QuadTo};
    for verb in other.verbs() {
        match *verb {
            MoveTo(p) => path.move_to(p),
            LineTo(p) => path.line_to(p),
            QuadTo(c, p) => path.quad_to(c, p),
            CubicTo(a, b, p) => path.cubic_to(a, b, p),
            Close => path.close(),
        };
    }
}

/// The part of a box that the color of one side of its border takes: nearer to that side than
/// to the others, measured in border widths. Sides are top, right, bottom, left.
fn sector(r: Rect, widths: [f32; 4], side: usize) -> Path {
    let [t, right, b, l] = widths;
    // How many border widths it is to the middle, where opposite sides meet.
    let meet = |room: f32, both: f32| if both > 0.0 { room / both } else { f32::MAX };
    let s = meet(r.width, l + right)
        .min(meet(r.height, t + b))
        .min(r.width.max(r.height));
    let outer = [
        Point::new(r.x, r.y),
        Point::new(r.right(), r.y),
        Point::new(r.right(), r.bottom()),
        Point::new(r.x, r.bottom()),
    ];
    let inner = [
        Point::new(r.x + l * s, r.y + t * s),
        Point::new(r.right() - right * s, r.y + t * s),
        Point::new(r.right() - right * s, r.bottom() - b * s),
        Point::new(r.x + l * s, r.bottom() - b * s),
    ];
    let next = (side + 1) % 4;
    let mut path = Path::new();
    path.move_to(outer[side])
        .line_to(outer[next])
        .line_to(inner[next])
        .line_to(inner[side])
        .close();
    path
}

/// The shape that casts a shadow, as the renderers have it.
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
