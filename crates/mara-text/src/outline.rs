//! Glyph outlines from the font tables, for text drawn with a stroke. The same on every
//! platform, unlike the rasterizers.

use mara_scene::{GlyphRun, Path};
use mara_types::Point;
use parley::FontData;
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::collections::HashMap;
use std::sync::Arc;

/// What a glyph looks like to something that draws its edge.
#[derive(Clone, Debug)]
pub enum GlyphShape {
    Path(Arc<Path>),
    /// A color glyph, such as an emoji, which keeps its own picture.
    Color,
    /// Nothing to draw, as for a space.
    Empty,
}

/// Half of the most bytes of paths that are kept. When the newer half is full, the older
/// one is dropped, so shapes in use stay.
const HALF_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    font: u32,
    glyph: u32,
    size: u32,
    skew: u32,
    embolden: bool,
    coords: Arc<[i16]>,
}

#[derive(Debug, Default)]
pub(crate) struct OutlineCache {
    newer: HashMap<Key, GlyphShape>,
    older: HashMap<Key, GlyphShape>,
    bytes: usize,
}

fn cost(shape: &GlyphShape) -> usize {
    let verbs = match shape {
        GlyphShape::Path(path) => std::mem::size_of_val(path.verbs()),
        _ => 0,
    };
    verbs + std::mem::size_of::<(Key, GlyphShape)>()
}

impl OutlineCache {
    pub fn shape(&mut self, font: &FontData, run: &GlyphRun, glyph: u32) -> GlyphShape {
        let key = Key {
            font: run.font.0,
            glyph,
            size: run.size.to_bits(),
            skew: run.skew.to_bits(),
            embolden: run.embolden,
            coords: run.coords.clone(),
        };
        if let Some(shape) = self.newer.get(&key) {
            return shape.clone();
        }
        let shape = match self.older.remove(&key) {
            Some(shape) => shape,
            None => load(font, run, glyph),
        };
        let bytes = cost(&shape);
        if self.bytes + bytes > HALF_BYTES {
            self.older = std::mem::take(&mut self.newer);
            self.bytes = 0;
        }
        self.bytes += bytes;
        self.newer.insert(key, shape.clone());
        shape
    }
}

fn load(font: &FontData, run: &GlyphRun, glyph: u32) -> GlyphShape {
    let Ok(face) = FontRef::from_index(font.data.as_ref(), font.index) else {
        return GlyphShape::Empty;
    };
    let id = GlyphId::new(glyph);
    let size = Size::new(run.size);
    if face.color_glyphs().get(id).is_some()
        || face.bitmap_strikes().glyph_for_size(size, id).is_some()
    {
        return GlyphShape::Color;
    }
    let Some(outline) = face.outline_glyphs().get(id) else {
        return GlyphShape::Empty;
    };
    let coords: Vec<NormalizedCoord> = run
        .coords
        .iter()
        .map(|&c| NormalizedCoord::from_bits(c))
        .collect();
    let mut pen = Pen {
        path: Path::new(),
        skew: if run.skew.is_finite() {
            run.skew.clamp(-4.0, 4.0)
        } else {
            0.0
        },
        // The rasterizer widens a made up bold glyph to the right by a 32nd of the size;
        // the edge is put in the middle of that.
        shift: if run.embolden { run.size / 64.0 } else { 0.0 },
    };
    let settings = DrawSettings::unhinted(size, LocationRef::new(&coords));
    if outline.draw(settings, &mut pen).is_err() || pen.path.is_empty() {
        return GlyphShape::Empty;
    }
    GlyphShape::Path(Arc::new(pen.path))
}

/// The outline of a glyph at a size, upright, or nothing if it has none.
#[cfg(feature = "pdf")]
pub(crate) fn unhinted(face: &FontRef<'_>, glyph: u32, size: f32, coords: &[i16]) -> Path {
    let coords: Vec<NormalizedCoord> = coords
        .iter()
        .map(|&c| NormalizedCoord::from_bits(c))
        .collect();
    let mut pen = Pen {
        path: Path::new(),
        skew: 0.0,
        shift: 0.0,
    };
    let settings = DrawSettings::unhinted(Size::new(size), LocationRef::new(&coords));
    let drawn = face
        .outline_glyphs()
        .get(GlyphId::new(glyph))
        .is_some_and(|outline| outline.draw(settings, &mut pen).is_ok());
    if drawn { pen.path } else { Path::new() }
}

/// Turns font coordinates, with y up, into a path with y down.
struct Pen {
    path: Path,
    skew: f32,
    shift: f32,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> Point {
        Point::new(x + self.skew * y + self.shift, -y)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.move_to(p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.line_to(p);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (c, p) = (self.at(cx, cy), self.at(x, y));
        self.path.quad_to(c, p);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, p) = (self.at(ax, ay), self.at(bx, by), self.at(x, y));
        self.path.cubic_to(a, b, p);
    }

    fn close(&mut self) {
        self.path.close();
    }
}
