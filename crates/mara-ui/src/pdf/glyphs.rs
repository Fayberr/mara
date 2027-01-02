//! Runs of glyphs as text of the file, which can be searched and copied.

use super::Error;
use super::canvas::Canvas;
use super::file::{Num, hex16, matrix};
use super::painter::{Ink, Painter, append, scale_of};
use super::picture::{self, Placed};
use crate::text::TextSystem;
use mara_scene::{
    Brush, FillRule, FixedSize, FontId, GlyphFormat, GlyphKey, GlyphMode, GlyphRun, GlyphSource,
    Image, Path,
};
use mara_text::{GlyphShape, RunText};
use mara_types::{Affine, Color, Point, Rect};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

/// Pictures of glyphs with colors of their own, by font, glyph and size in pixels.
pub(super) type ColorGlyphs = HashMap<(FontId, u32, u32, Arc<[i16]>), Option<ColorGlyph>>;

#[derive(Clone, Copy)]
pub(super) struct ColorGlyph {
    picture: Placed,
    /// From the origin of the glyph, in pixels of the size it was drawn in.
    area: Rect,
}

/// The sizes color glyphs are drawn in, so that one picture serves similar ones.
const COLOR_SIZES: [u32; 4] = [64, 128, 256, 512];

/// Glyphs that belong together and the characters they stand for.
struct Cluster {
    glyphs: Range<usize>,
    text: String,
    /// Every glyph is one of the characters, in this order.
    single: bool,
}

impl Painter<'_, '_> {
    /// Draws a run, or only puts its characters there if the glyphs are in a picture.
    pub fn glyphs(&mut self, run: &GlyphRun, visible: bool) -> Result<(), Error> {
        let Some(first) = run.glyphs.first() else {
            return Ok(());
        };
        let t = run.transform;
        let sound = |v: f32| v.is_finite();
        if !(run.size > 0.0 && run.size.is_finite()) || !t.0.into_iter().all(sound) {
            return Ok(());
        }
        // A line belongs to the page that its baseline is on.
        let y = t.transform_point(Point::new(first.x, first.y)).y;
        let here = y > self.region.y + 1.0 && y <= self.region.bottom() + 1.0;
        let large = run.size * scale_of(t) > self.region.height * 0.5;
        if self.sliced && !here && !large {
            return Ok(());
        }
        let system = self.shared.text.clone();
        let face = system.lock().shared_font(run.font);
        let clusters = self.clusters(&system.lock(), face, run);
        let (may_embed, color): (bool, Vec<bool>) = match system.lock().font_face(face) {
            Some(font) => (
                font.may_embed(),
                run.glyphs.iter().map(|g| font.is_color(g.id)).collect(),
            ),
            None => return Ok(()),
        };
        if visible && !may_embed {
            self.glyph_shapes(run)?;
        }
        let seen = visible && may_embed;
        self.canvas.save();
        let ink = if seen {
            self.ink(&run.brush, t, area_of(run))?
        } else {
            Ink::Nothing
        };
        // 0 fills, 2 fills and strokes, 3 is invisible and 7 clips.
        let mode = match ink {
            Ink::Nothing => 3,
            Ink::Picture => 7,
            _ if run.embolden => 2,
            _ => 0,
        };
        match ink {
            Ink::Solid(c) => {
                self.canvas.fill_color(c);
                if run.embolden {
                    self.canvas.stroke_color(c);
                }
            }
            Ink::Pattern(pattern) => {
                self.canvas.fill_pattern(pattern);
                if run.embolden {
                    self.canvas.stroke_pattern(pattern);
                }
            }
            _ => {}
        }
        if t != Affine::IDENTITY {
            self.canvas.transform(t);
        }
        if mode == 2 {
            // As much as the rasterizers widen a made up bold glyph.
            let _ = writeln!(self.canvas.code, "{} w 1 j", Num(run.size / 32.0));
        }
        self.canvas.code.push_str("BT\n");
        if mode != 0 {
            let _ = writeln!(self.canvas.code, "{mode} Tr");
        }
        let mut line = Line::new(run);
        for cluster in &clusters {
            let count = cluster.glyphs.len();
            let whole = count > 1 && !cluster.single;
            if whole {
                line.end(&mut self.canvas);
                let mut text = String::new();
                hex16(&cluster.text, &mut text);
                let _ = writeln!(self.canvas.code, "/Span<</ActualText<FEFF{text}>>>BDC");
            }
            let mut letters = cluster.text.chars();
            for (n, at) in cluster.glyphs.clone().enumerate() {
                let glyph = run.glyphs[at];
                let text: String = if cluster.single {
                    letters.next().into_iter().collect()
                } else if n == 0 {
                    cluster.text.clone()
                } else {
                    String::new()
                };
                let blank = !may_embed || color[at];
                let code = self.shared.fonts.code(
                    &mut self.shared.file,
                    &system.lock(),
                    (face, &run.coords),
                    (glyph.id, &text, blank),
                );
                line.show(&mut self.canvas, code, Point::new(glyph.x, glyph.y));
            }
            if whole {
                line.end(&mut self.canvas);
                self.canvas.code.push_str("EMC\n");
            }
        }
        line.end(&mut self.canvas);
        self.canvas.code.push_str("ET\n");
        if mode == 7 {
            // Clipped by the text now, in its own space.
            if let Some(back) = t.inverse() {
                self.canvas.transform(back);
                self.brush_picture(&run.brush, t, area_of(run))?;
            }
        }
        self.canvas.restore();
        if visible {
            for (glyph, _) in run.glyphs.iter().zip(&color).filter(|(_, color)| **color) {
                self.color_glyph(run, face, glyph.id, Point::new(glyph.x, glyph.y))?;
            }
        }
        Ok(())
    }

    /// The characters behind a run.
    fn clusters(&mut self, system: &TextSystem, face: FontId, run: &GlyphRun) -> Vec<Cluster> {
        let known = system
            .run_text(run.font)
            .filter(|text| text.is_of(&run.glyphs));
        let mut out = Vec::new();
        let mut at = 0;
        if let Some(text) = known.as_deref().map(RunText::clusters) {
            for (glyphs, text) in text {
                let range = at..at + glyphs.len();
                at = range.end;
                if !range.is_empty() {
                    out.push(self.cluster(system, face, glyphs, text, range));
                }
            }
            return out;
        }
        let ids: Vec<u32> = run.glyphs.iter().map(|g| g.id).collect();
        (0..ids.len())
            .map(|n| self.cluster(system, face, &ids[n..=n], "", n..n + 1))
            .collect()
    }

    fn cluster(
        &mut self,
        system: &TextSystem,
        face: FontId,
        glyphs: &[u32],
        text: &str,
        range: Range<usize>,
    ) -> Cluster {
        let fonts = &mut self.shared.fonts;
        let mut alone = |glyph: u32| fonts.character(system, face, glyph);
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            // Made by the layout, such as the dots where a text was cut.
            return Cluster {
                glyphs: range,
                text: glyphs.iter().filter_map(|&g| alone(g)).collect(),
                single: glyphs.iter().all(|&g| alone(g).is_some()),
            };
        }
        let font = system.font_face(face);
        let shows =
            |c: char, glyph: u32| font.as_ref().and_then(|font| font.glyph_of(c)) == Some(glyph);
        if let (&[glyph], Some(c)) = (glyphs, one(text.chars())) {
            // Text can be shown in capitals that were not written so.
            let other = [one(c.to_uppercase()), one(c.to_lowercase())]
                .into_iter()
                .flatten()
                .find(|&o| o != c && shows(o, glyph) && !shows(c, glyph));
            return Cluster {
                glyphs: range,
                text: other.unwrap_or(c).into(),
                single: true,
            };
        }
        let in_order = |text: &str| {
            text.chars().count() == glyphs.len()
                && text.chars().zip(glyphs).all(|(c, &glyph)| shows(c, glyph))
        };
        let single = glyphs.len() > 1 && in_order(&text);
        Cluster {
            glyphs: range,
            text,
            single,
        }
    }

    /// Draws glyphs of a font that may not be embedded.
    fn glyph_shapes(&mut self, run: &GlyphRun) -> Result<(), Error> {
        let mut outline = Path::new();
        for glyph in run.glyphs.iter() {
            let shape = self.shared.text.lock().glyph_shape(run, glyph.id);
            if let GlyphShape::Path(shape) = shape {
                append(
                    &mut outline,
                    &crate::paint::transform_path(&shape, Affine::translate(glyph.x, glyph.y)),
                );
            }
        }
        self.glyph_outline(run, outline)
    }

    fn color_glyph(
        &mut self,
        run: &GlyphRun,
        face: FontId,
        glyph: u32,
        at: Point,
    ) -> Result<(), Error> {
        let wanted = run.size * scale_of(run.transform);
        let [.., largest] = COLOR_SIZES;
        let size = COLOR_SIZES
            .into_iter()
            .find(|&s| s as f32 >= wanted)
            .unwrap_or(largest);
        let key = (face, glyph, size, run.coords.clone());
        let drawn = match self.shared.color_glyphs.get(&key) {
            Some(drawn) => *drawn,
            None => {
                let drawn = self.draw_color_glyph(run, face, glyph, size)?;
                self.shared.color_glyphs.insert(key, drawn);
                drawn
            }
        };
        let Some(ColorGlyph { picture, area }) = drawn else {
            return Ok(());
        };
        let scale = run.size / size as f32;
        self.canvas.save();
        self.canvas.transform(
            run.transform
                * Affine::translate(at.x + area.x * scale, at.y + area.y * scale)
                * Affine::scale(area.width * scale, area.height * scale)
                * picture.turn,
        );
        self.canvas.object(picture.id);
        self.canvas.restore();
        Ok(())
    }

    fn draw_color_glyph(
        &mut self,
        run: &GlyphRun,
        face: FontId,
        glyph: u32,
        size: u32,
    ) -> Result<Option<ColorGlyph>, Error> {
        let key = GlyphKey {
            font: face,
            glyph,
            size: FixedSize::from_px(size as f32),
            subpixel_x: 0,
            mode: GlyphMode::Gray,
            coords: run.coords.clone(),
            skew: 0.0.into(),
            embolden: false,
        };
        let bitmap = self.shared.text.lock().rasterize(&key);
        let Some(bitmap) = bitmap.filter(|b| b.format == GlyphFormat::Bgra) else {
            return Ok(None);
        };
        let (pixels, _) = bitmap.data.as_chunks::<4>();
        let pixels: Arc<[u32]> = pixels.iter().map(|p| u32::from_le_bytes(*p)).collect();
        let Ok(image) = Image::from_premul_bgra8(bitmap.width, bitmap.height, pixels) else {
            return Ok(None);
        };
        let picture = picture::pixels(&mut self.shared.file, &image, true)?;
        let area = Rect::new(
            bitmap.left as f32,
            -bitmap.top as f32,
            bitmap.width as f32,
            bitmap.height as f32,
        );
        Ok(Some(ColorGlyph { picture, area }))
    }

    fn glyph_outline(&mut self, run: &GlyphRun, outline: Path) -> Result<(), Error> {
        if outline.is_empty() {
            return Ok(());
        }
        let t = run.transform;
        let draw = |canvas: &mut Canvas| canvas.path(&outline, t);
        self.fill(draw, FillRule::NonZero, &run.brush, t, area_of(run))?;
        if run.embolden
            && let Brush::Solid(color) = run.brush
        {
            self.canvas.save();
            self.widen(&outline, run.size / 32.0, color, t)?;
            self.canvas.restore();
        }
        Ok(())
    }

    fn widen(&mut self, outline: &Path, by: f32, color: Color, t: Affine) -> Result<(), Error> {
        self.canvas.stroke_color(color);
        self.canvas.transform(t);
        let _ = writeln!(self.canvas.code, "{} w 1 j", Num(by));
        self.canvas.path(outline, Affine::IDENTITY);
        self.canvas.code.push_str("S\n");
        Ok(())
    }
}

/// The only item, if there is just one.
fn one(mut items: impl Iterator<Item = char>) -> Option<char> {
    items.next().filter(|_| items.next().is_none())
}

/// Everything the glyphs of a run can touch, in its own space.
fn area_of(run: &GlyphRun) -> Rect {
    let origins = run.glyphs.iter().map(|g| Rect::new(g.x, g.y, 1e-3, 1e-3));
    let size = run.size;
    origins
        .reduce(Rect::union)
        .unwrap_or_default()
        .outset(size * 1.5)
}

/// Glyphs on one line, whose places are given as what they differ from their widths.
struct Line {
    size: f32,
    skew: f32,
    shift: f32,
    /// Where the next glyph goes by itself, and the height of the line.
    pen: Option<(f64, f32)>,
    font: Option<super::file::Ref>,
    /// Inside the list of an operator, and there inside a string.
    open: bool,
    string: bool,
}

impl Line {
    fn new(run: &GlyphRun) -> Self {
        Self {
            size: run.size,
            skew: if run.skew.is_finite() {
                run.skew.clamp(-4.0, 4.0)
            } else {
                0.0
            },
            shift: if run.embolden { run.size / 64.0 } else { 0.0 },
            pen: None,
            font: None,
            open: false,
            string: false,
        }
    }

    fn show(&mut self, canvas: &mut Canvas, code: super::font::Code, at: Point) {
        if self.font != Some(code.font) {
            self.end(canvas);
            canvas.font(code.font, self.size);
            self.font = Some(code.font);
        }
        let x = f64::from(at.x);
        let unit = f64::from(self.size) / 1000.0;
        // Thousandths of the size that the glyph stands further left than the pen.
        let back = match self.pen {
            Some((pen, y)) if (y - at.y).abs() < 0.01 => ((pen - x) / unit).round(),
            _ => f64::INFINITY,
        };
        if back.abs() > 30_000.0 {
            self.end(canvas);
            let t = Affine::new(1.0, 0.0, self.skew, -1.0, at.x + self.shift, at.y);
            let _ = writeln!(canvas.code, "{} Tm", matrix(t));
            self.pen = Some((x, at.y));
        } else if back != 0.0 {
            if self.string {
                canvas.code.push('>');
                self.string = false;
            }
            if !self.open {
                canvas.code.push('[');
                self.open = true;
            }
            let _ = write!(canvas.code, "{back}");
            if let Some((pen, _)) = &mut self.pen {
                *pen -= back * unit;
            }
        }
        if !self.open {
            canvas.code.push('[');
            self.open = true;
        }
        if !self.string {
            canvas.code.push('<');
            self.string = true;
        }
        let _ = write!(canvas.code, "{:04X}", code.code);
        if let Some((pen, _)) = &mut self.pen {
            *pen += f64::from(code.width) * unit;
        }
    }

    fn end(&mut self, canvas: &mut Canvas) {
        if std::mem::take(&mut self.string) {
            canvas.code.push('>');
        }
        if std::mem::take(&mut self.open) {
            canvas.code.push_str("]TJ\n");
        }
    }
}
