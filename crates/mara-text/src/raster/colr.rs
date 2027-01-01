//! `COLR` version 0 and 1 glyphs: skrifa walks the paint graph, tiny-skia draws it.

use mara_scene::{GlyphBitmap, GlyphFormat, GlyphKey};
use skrifa::color::{Brush, ColorPainter, ColorStop, CompositeMode, Extend};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia as sk;

/// Color glyphs are a few hundred pixels at most; this bounds what a broken font can ask for.
const MAX_SIDE: f32 = 2048.0;
/// Deeper nesting of clips or groups than any real glyph has. Each group is a whole canvas.
const MAX_DEPTH: usize = 16;
/// Pixels one glyph may paint or mask in all. A font can list tens of thousands
/// of layers, each as large as the glyph; this is seconds, where they would be
/// minutes. Emoji with thousands of layers stay below it at any usual size.
const MAX_WORK: u64 = 1 << 29;
/// What a step costs at least, for the outline it loads.
const MIN_STEP: u64 = 4096;
/// Outlines looked up to find the size of a glyph without a clip box.
const MAX_BOUNDS_OUTLINES: usize = 16_384;
/// The palette index that stands for the text color.
const FOREGROUND: u16 = 0xFFFF;

/// Returns `None` for glyphs without color layers.
pub(super) fn rasterize(
    face: &FontRef<'_>,
    id: GlyphId,
    key: &GlyphKey,
    override_palette: Option<&crate::FontPalette>,
) -> Option<GlyphBitmap> {
    let color_glyph = face.color_glyphs().get(id)?;
    let upem = f32::from(face.head().ok()?.units_per_em().max(1));
    let scale = key.size.to_px() / upem;
    let coords: Vec<NormalizedCoord> = key
        .coords
        .iter()
        .map(|&c| NormalizedCoord::from_bits(c))
        .collect();
    let location = LocationRef::new(&coords);

    let [x_min, y_min, x_max, y_max] = match color_glyph.bounding_box(location, Size::unscaled()) {
        Some(b) => [b.x_min, b.y_min, b.x_max, b.y_max],
        // Version 0 glyphs have no clip box, so a first pass finds what they cover.
        None => {
            let mut bounds = Bounds::new(face, location);
            color_glyph.paint(location, &mut bounds).ok()?;
            if bounds.outlines > MAX_BOUNDS_OUTLINES {
                return None;
            }
            bounds.total?
        }
    };

    let shift = f32::from(key.subpixel_x % 4) * 0.25;
    let left = (x_min * scale + shift).floor();
    let top = (y_max * scale).ceil();
    let width = (x_max * scale + shift).ceil() - left;
    let height = top - (y_min * scale).floor();
    if !(width >= 1.0 && height >= 1.0 && width <= MAX_SIDE && height <= MAX_SIDE) {
        return None;
    }
    let (width, height) = (width as u32, height as u32);

    // Font units, y up, to bitmap pixels, y down.
    let base = sk::Transform::from_row(scale, 0.0, 0.0, -scale, shift - left, top);
    let mut painter = Painter {
        face,
        location,
        palette: palette(face, override_palette),
        transforms: vec![base],
        clips: Vec::new(),
        targets: vec![sk::Pixmap::new(width, height)?],
        skipped: 0,
        work: 0,
    };
    color_glyph.paint(location, &mut painter).ok()?;
    if painter.work > MAX_WORK {
        return None;
    }
    let pixmap = painter.targets.into_iter().next()?;

    let mut data = Vec::with_capacity(pixmap.data().len());
    for p in pixmap.data().as_chunks::<4>().0 {
        data.extend([p[2], p[1], p[0], p[3]]);
    }
    Some(GlyphBitmap {
        left: left as i32,
        top: top as i32,
        width,
        height,
        format: GlyphFormat::Bgra,
        data,
    })
}

fn palette(face: &FontRef<'_>, options: Option<&crate::FontPalette>) -> Vec<[u8; 4]> {
    let palettes = face.color_palettes();
    let mut colors: Vec<_> = palettes
        .get(options.map_or(0, |p| p.index))
        .or_else(|| palettes.get(0))
        .map(|p| {
            p.colors()
                .iter()
                .map(|c| [c.red, c.green, c.blue, c.alpha])
                .collect()
        })
        .unwrap_or_default();
    if let Some(options) = options {
        for &(index, color) in options.overrides.iter() {
            if let Some(entry) = colors.get_mut(usize::from(index)) {
                *entry = [color.r, color.g, color.b, color.a]
                    .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    colors
}

struct PathSink(sk::PathBuilder);

impl OutlinePen for PathSink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(cx0, cy0, x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.cubic_to(cx0, cy0, cx1, cy1, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// The outline of a glyph in font units.
fn outline(face: &FontRef<'_>, location: LocationRef<'_>, id: GlyphId) -> Option<sk::Path> {
    let mut sink = PathSink(sk::PathBuilder::new());
    let settings = DrawSettings::unhinted(Size::unscaled(), location);
    face.outline_glyphs()
        .get(id)?
        .draw(settings, &mut sink)
        .ok()?;
    sink.0.finish()
}

/// Collects the area that the clip glyphs and boxes can reach, in font units.
struct Bounds<'a> {
    face: &'a FontRef<'a>,
    location: LocationRef<'a>,
    transforms: Vec<sk::Transform>,
    /// Left, bottom, right, top.
    total: Option<[f32; 4]>,
    outlines: usize,
}

impl<'a> Bounds<'a> {
    fn new(face: &'a FontRef<'a>, location: LocationRef<'a>) -> Self {
        Self {
            face,
            location,
            transforms: vec![sk::Transform::identity()],
            total: None,
            outlines: 0,
        }
    }

    fn add(&mut self, rect: Option<sk::Rect>) {
        let t = self.transforms.last().copied().unwrap_or_default();
        let Some(r) = rect.and_then(|r| r.transform(t)) else {
            return;
        };
        let new = [r.left(), r.top(), r.right(), r.bottom()];
        self.total = Some(self.total.map_or(new, |b| {
            [
                b[0].min(new[0]),
                b[1].min(new[1]),
                b[2].max(new[2]),
                b[3].max(new[3]),
            ]
        }));
    }
}

fn skia(t: skrifa::color::Transform) -> sk::Transform {
    sk::Transform::from_row(t.xx, t.yx, t.xy, t.yy, t.dx, t.dy)
}

fn push(transforms: &mut Vec<sk::Transform>, t: skrifa::color::Transform) {
    let current = transforms.last().copied().unwrap_or_default();
    transforms.push(current.pre_concat(skia(t)));
}

impl ColorPainter for Bounds<'_> {
    fn push_transform(&mut self, transform: skrifa::color::Transform) {
        push(&mut self.transforms, transform);
    }
    fn pop_transform(&mut self) {
        self.transforms.pop();
    }
    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        self.outlines += 1;
        if self.outlines > MAX_BOUNDS_OUTLINES {
            return;
        }
        let path = outline(self.face, self.location, glyph_id);
        self.add(path.map(|p| p.bounds()));
    }
    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        self.add(sk::Rect::from_ltrb(b.x_min, b.y_min, b.x_max, b.y_max));
    }
    fn pop_clip(&mut self) {}
    fn fill(&mut self, _brush: Brush<'_>) {}
    fn push_layer(&mut self, _mode: CompositeMode) {}
}

struct Painter<'a> {
    face: &'a FontRef<'a>,
    location: LocationRef<'a>,
    palette: Vec<[u8; 4]>,
    transforms: Vec<sk::Transform>,
    /// Each entry is the intersection with all clips below it.
    clips: Vec<sk::Mask>,
    /// The canvas and the groups being composited onto it.
    targets: Vec<sk::Pixmap>,
    /// Groups not opened, so that their ends do not close an outer one.
    skipped: usize,
    /// Pixels touched so far.
    work: u64,
}

impl Painter<'_> {
    fn transform(&self) -> sk::Transform {
        self.transforms.last().copied().unwrap_or_default()
    }

    /// Counts one step over the canvas. Once this is `false` nothing more is
    /// drawn and the glyph is given up on.
    fn afford(&mut self) -> bool {
        let area = self.targets.first().map_or(0, |canvas| {
            u64::from(canvas.width()) * u64::from(canvas.height())
        });
        self.work = self.work.saturating_add(area.max(MIN_STEP));
        self.work <= MAX_WORK
    }

    fn clip(&mut self, path: Option<sk::Path>) {
        // Out of work, the glyph is dropped, so no mask is needed any more.
        let Some(canvas) = self.targets.first().filter(|_| self.work <= MAX_WORK) else {
            return;
        };
        let (width, height) = (canvas.width(), canvas.height());
        let Some(path) = path.filter(|_| self.clips.len() < MAX_DEPTH) else {
            // An empty clip keeps push and pop balanced and draws nothing.
            if let Some(empty) = sk::Mask::new(width, height) {
                self.clips.push(empty);
            }
            return;
        };
        let t = self.transform();
        let mask = match self.clips.last() {
            Some(parent) => {
                let mut mask = parent.clone();
                mask.intersect_path(&path, sk::FillRule::Winding, true, t);
                Some(mask)
            }
            None => sk::Mask::new(width, height).map(|mut mask| {
                mask.fill_path(&path, sk::FillRule::Winding, true, t);
                mask
            }),
        };
        self.clips.extend(mask);
    }

    fn color(&self, index: u16, alpha: f32) -> sk::Color {
        let [r, g, b, a] = if index == FOREGROUND {
            [0, 0, 0, 255]
        } else {
            self.palette
                .get(usize::from(index))
                .copied()
                .unwrap_or([0, 0, 0, 255])
        };
        let a = (f32::from(a) * alpha.clamp(0.0, 1.0)).round() as u8;
        sk::Color::from_rgba8(r, g, b, a)
    }

    fn stops(&self, stops: &[ColorStop]) -> Vec<sk::GradientStop> {
        stops
            .iter()
            .map(|s| sk::GradientStop::new(s.offset, self.color(s.palette_index, s.alpha)))
            .collect()
    }

    fn shader(&self, brush: &Brush<'_>) -> Option<sk::Shader<'static>> {
        let spread = |extend| match extend {
            Extend::Repeat => sk::SpreadMode::Repeat,
            Extend::Reflect => sk::SpreadMode::Reflect,
            _ => sk::SpreadMode::Pad,
        };
        let point = |p: skrifa::raw::types::Point<f32>| sk::Point::from_xy(p.x, p.y);
        let t = self.transform();
        // A degenerate gradient falls back to its last color.
        let flat = |stops: &[ColorStop]| {
            stops
                .last()
                .map(|s| sk::Shader::SolidColor(self.color(s.palette_index, s.alpha)))
        };
        match *brush {
            Brush::Solid {
                palette_index,
                alpha,
            } => Some(sk::Shader::SolidColor(self.color(palette_index, alpha))),
            Brush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend,
            } => sk::LinearGradient::new(
                point(p0),
                point(p1),
                self.stops(color_stops),
                spread(extend),
                t,
            )
            .or_else(|| flat(color_stops)),
            Brush::RadialGradient {
                c0,
                r0,
                c1,
                r1,
                color_stops,
                extend,
            } => sk::RadialGradient::new(
                point(c0),
                r0.max(0.0),
                point(c1),
                r1.max(0.0),
                self.stops(color_stops),
                spread(extend),
                t,
            )
            .or_else(|| flat(color_stops)),
            Brush::SweepGradient {
                c0,
                start_angle,
                end_angle,
                color_stops,
                extend,
            } => sk::SweepGradient::new(
                point(c0),
                start_angle,
                end_angle,
                self.stops(color_stops),
                spread(extend),
                t,
            )
            .or_else(|| flat(color_stops)),
        }
    }
}

impl ColorPainter for Painter<'_> {
    fn push_transform(&mut self, transform: skrifa::color::Transform) {
        push(&mut self.transforms, transform);
    }

    fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        let path = self
            .afford()
            .then(|| outline(self.face, self.location, glyph_id))
            .flatten();
        self.clip(path);
    }

    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let rect = sk::Rect::from_ltrb(b.x_min, b.y_min, b.x_max, b.y_max);
        self.clip(rect.map(sk::PathBuilder::from_rect));
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        if !self.afford() {
            return;
        }
        let Some(shader) = self.shader(&brush) else {
            return;
        };
        let paint = sk::Paint {
            shader,
            anti_alias: true,
            ..Default::default()
        };
        let Some(target) = self.targets.last_mut() else {
            return;
        };
        let all = sk::Rect::from_xywh(0.0, 0.0, target.width() as f32, target.height() as f32);
        if let Some(all) = all {
            target.fill_rect(all, &paint, sk::Transform::identity(), self.clips.last());
        }
    }

    fn push_layer(&mut self, _mode: CompositeMode) {
        let affordable = self.afford();
        let group = self
            .targets
            .first()
            .filter(|_| affordable && self.targets.len() < MAX_DEPTH && self.skipped == 0)
            .and_then(|canvas| sk::Pixmap::new(canvas.width(), canvas.height()));
        match group {
            Some(group) => self.targets.push(group),
            None => self.skipped += 1,
        }
    }

    fn pop_layer_with_mode(&mut self, mode: CompositeMode) {
        if self.skipped > 0 {
            self.skipped -= 1;
            return;
        }
        if self.targets.len() < 2 {
            return;
        }
        let Some(group) = self.targets.pop() else {
            return;
        };
        let paint = sk::PixmapPaint {
            blend_mode: blend(mode),
            ..Default::default()
        };
        if let Some(below) = self.targets.last_mut() {
            below.draw_pixmap(
                0,
                0,
                group.as_ref(),
                &paint,
                sk::Transform::identity(),
                None,
            );
        }
    }
}

fn blend(mode: CompositeMode) -> sk::BlendMode {
    use CompositeMode as C;
    use sk::BlendMode as B;
    match mode {
        C::Clear => B::Clear,
        C::Src => B::Source,
        C::Dest => B::Destination,
        C::DestOver => B::DestinationOver,
        C::SrcIn => B::SourceIn,
        C::DestIn => B::DestinationIn,
        C::SrcOut => B::SourceOut,
        C::DestOut => B::DestinationOut,
        C::SrcAtop => B::SourceAtop,
        C::DestAtop => B::DestinationAtop,
        C::Xor => B::Xor,
        C::Plus => B::Plus,
        C::Screen => B::Screen,
        C::Overlay => B::Overlay,
        C::Darken => B::Darken,
        C::Lighten => B::Lighten,
        C::ColorDodge => B::ColorDodge,
        C::ColorBurn => B::ColorBurn,
        C::HardLight => B::HardLight,
        C::SoftLight => B::SoftLight,
        C::Difference => B::Difference,
        C::Exclusion => B::Exclusion,
        C::Multiply => B::Multiply,
        C::HslHue => B::Hue,
        C::HslSaturation => B::Saturation,
        C::HslColor => B::Color,
        C::HslLuminosity => B::Luminosity,
        _ => B::SourceOver,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::{FixedSize, FontId, GlyphMode};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    const PLAIN: &[u8] = include_bytes!("../../../../assets/test-fonts/InterVariable.ttf");

    /// The test font with `COLR` version 0 and `CPAL` tables added: the glyph
    /// `base` is drawn as `layers` copies of itself.
    fn layered_font(base: u16, layers: u16) -> Vec<u8> {
        let mut colr = Vec::new();
        for v in [0u16, 1] {
            colr.extend(v.to_be_bytes());
        }
        colr.extend(14u32.to_be_bytes());
        colr.extend(20u32.to_be_bytes());
        for v in [layers, base, 0, layers] {
            colr.extend(v.to_be_bytes());
        }
        for _ in 0..layers {
            colr.extend(base.to_be_bytes());
            colr.extend(0u16.to_be_bytes());
        }
        // One palette of one opaque red.
        let mut cpal = Vec::new();
        for v in [0u16, 1, 1, 1] {
            cpal.extend(v.to_be_bytes());
        }
        cpal.extend(14u32.to_be_bytes());
        cpal.extend(0u16.to_be_bytes());
        cpal.extend([0, 0, 255, 255]);

        let count = usize::from(u16::from_be_bytes([PLAIN[4], PLAIN[5]]));
        let be32 =
            |at: usize| u32::from_be_bytes(PLAIN[at..at + 4].try_into().expect("four")) as usize;
        let mut tables: Vec<([u8; 4], Vec<u8>)> = (0..count)
            .map(|i| {
                let at = 12 + i * 16;
                let (offset, length) = (be32(at + 8), be32(at + 12));
                let tag = PLAIN[at..at + 4].try_into().expect("four");
                (tag, PLAIN[offset..offset + length].to_vec())
            })
            .filter(|(tag, _)| tag != b"COLR" && tag != b"CPAL")
            .collect();
        tables.push((*b"COLR", colr));
        tables.push((*b"CPAL", cpal));
        tables.sort_by_key(|(tag, _)| *tag);
        let mut font = PLAIN[..4].to_vec();
        font.extend((tables.len() as u16).to_be_bytes());
        font.extend([0; 6]);
        let mut offset = 12 + tables.len() * 16;
        for (tag, data) in &tables {
            font.extend(tag);
            font.extend([0; 4]);
            font.extend((offset as u32).to_be_bytes());
            font.extend((data.len() as u32).to_be_bytes());
            offset += data.len().next_multiple_of(4);
        }
        for (_, data) in &tables {
            font.extend(data);
            font.resize(font.len().next_multiple_of(4), 0);
        }
        font
    }

    fn draw(font: &[u8], glyph: u16, px: u32) -> Option<GlyphBitmap> {
        let face = FontRef::new(font).expect("a font");
        let key = GlyphKey {
            font: FontId(0),
            glyph: u32::from(glyph),
            size: FixedSize(px * 64),
            subpixel_x: 0,
            mode: GlyphMode::Gray,
            coords: Arc::from([]),
            skew: 0.0.into(),
            embolden: false,
        };
        rasterize(&face, GlyphId::new(u32::from(glyph)), &key, None)
    }

    #[test]
    fn a_glyph_of_endless_layers_is_given_up_on_quickly() {
        let face = FontRef::new(PLAIN).expect("a font");
        let glyph = face.charmap().map('H').expect("an H").to_u32() as u16;
        let honest = draw(&layered_font(glyph, 3), glyph, 64).expect("a color glyph");
        assert!(honest.data.chunks(4).any(|p| p == [0, 0, 255, 255]));

        // Under the bound of the sizing pass, so that painting has to stop it.
        let hostile = layered_font(glyph, 16_000);
        let start = Instant::now();
        let drawn = draw(&hostile, glyph, 1024);
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "{:?}",
            start.elapsed()
        );
        assert!(drawn.is_none(), "it has to fall back to the outline");
        assert!(draw(&layered_font(glyph, u16::MAX), glyph, 1024).is_none());
    }
}
