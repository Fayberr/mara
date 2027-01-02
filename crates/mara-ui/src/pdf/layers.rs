//! Layers of a scene: clips, groups of the file, and pictures where it has nothing like them.

use super::Error;
use super::canvas::{Canvas, Round};
use super::file::Num;
use super::painter::{Painter, closing};
use super::shade::{Channel, Shade};
use mara_scene::{BlendMode, Brush, Clip, FillRule, Layer, MaskMode, Op};
use mara_types::{Affine, Color, Rect};
use std::fmt::Write as _;
use std::ops::Range;

impl Painter<'_, '_> {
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
    pub fn layer(&mut self, layer: &Layer, at: usize, end: usize) -> Result<(), Error> {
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

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}
