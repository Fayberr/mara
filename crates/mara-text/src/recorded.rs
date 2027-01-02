//! What a file with real text needs beyond the glyphs of a scene: the characters that the
//! glyphs of a run stand for, and the shapes, widths and permissions of its font.

use crate::TextSystem;
use crate::shape::Ink;
use crate::source::{BoxMap, Cuts};
use crate::types::{Affinity, TextPosition};
use mara_scene::{FontId, Glyph, Path};
use parley::GlyphRun as ParleyRun;
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::raw::TableProvider;
use skrifa::string::StringId;
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// The characters behind the glyphs of one painted run, from left to right.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunText {
    glyphs: Vec<u32>,
    text: String,
    /// Where each cluster ends, in glyphs and in bytes.
    ends: Vec<(usize, usize)>,
}

impl RunText {
    /// Glyphs that belong together and the characters they show. No characters means that they
    /// are not known.
    pub fn clusters(&self) -> impl Iterator<Item = (&[u32], &str)> {
        let starts = std::iter::once((0, 0)).chain(self.ends.iter().copied());
        starts.zip(&self.ends).map(|((glyph, byte), &(g, b))| {
            (
                self.glyphs.get(glyph..g).unwrap_or_default(),
                self.text.get(byte..b).unwrap_or_default(),
            )
        })
    }

    /// Whether these are the glyphs of the whole run.
    pub fn is_of(&self, glyphs: &[Glyph]) -> bool {
        self.glyphs.iter().copied().eq(glyphs.iter().map(|g| g.id))
    }
}

/// Every recorded run has a font id of its own, which leads to its text.
#[derive(Debug, Default)]
pub(crate) struct Recording {
    runs: HashMap<FontId, (FontId, Arc<RunText>)>,
    /// For the next run that asks for a font id.
    pub pending: Option<RunText>,
}

impl Recording {
    pub fn insert(&mut self, id: FontId, font: FontId, text: Arc<RunText>) {
        self.runs.insert(id, (font, text));
    }

    pub fn get(&self, id: FontId) -> Option<&(FontId, Arc<RunText>)> {
        self.runs.get(&id)
    }

    pub fn ids(&self) -> impl Iterator<Item = FontId> {
        self.runs.keys().copied()
    }
}

/// How the shaped text leads back to the text that was passed in.
#[derive(Clone, Copy)]
pub(crate) struct Words<'a> {
    pub boxes: &'a BoxMap,
    pub cuts: &'a Cuts,
}

impl Words<'_> {
    fn range(&self, shown: Range<usize>) -> Range<usize> {
        if self.cuts.in_mark(shown.start) {
            return 0..0;
        }
        let user = |index, affinity| {
            let full = self.cuts.to_full(TextPosition::new(index, affinity));
            self.boxes.to_user(full.index)
        };
        user(shown.start, Affinity::Downstream)..user(shown.end, Affinity::Upstream)
    }
}

/// How many glyphs of a run of the line were painted by earlier glyph runs.
#[derive(Default)]
pub(crate) struct Taken {
    run: Option<usize>,
    glyphs: usize,
}

/// The text of a glyph run that is about to be painted.
pub(crate) fn words(
    glyph_run: &ParleyRun<'_, Ink>,
    text: &str,
    words: Option<Words<'_>>,
    taken: &mut Taken,
) -> RunText {
    let run = glyph_run.run();
    if taken.run != Some(run.index()) {
        *taken = Taken {
            run: Some(run.index()),
            glyphs: 0,
        };
    }
    // The letters of a ligature belong to the first of them, which has the glyphs.
    let mut atoms: Vec<(Range<usize>, Vec<u32>)> = Vec::new();
    for cluster in run.clusters() {
        let range = cluster.text_range();
        match atoms.last_mut() {
            Some(atom) if cluster.is_ligature_continuation() => {
                atom.0.end = atom.0.end.max(range.end);
            }
            _ => atoms.push((range, cluster.glyphs().map(|g| g.id).collect())),
        }
    }
    if run.is_rtl() {
        atoms.reverse();
    }
    let count = glyph_run.glyphs().count();
    let wanted = taken.glyphs..taken.glyphs + count;
    taken.glyphs = wanted.end;
    let mut out = RunText::default();
    let mut at = 0;
    for (range, glyphs) in atoms {
        let start = at;
        at += glyphs.len();
        if glyphs.is_empty() || start < wanted.start || at > wanted.end {
            continue;
        }
        let range = words.map_or(range.clone(), |words| words.range(range));
        out.text.push_str(text.get(range).unwrap_or_default());
        // Glyph 0 is drawn as a box.
        out.glyphs.extend(glyphs.iter().filter(|&&id| id != 0));
        out.ends.push((out.glyphs.len(), out.text.len()));
    }
    out
}

/// Sizes of a font in thousandths of its em, with y up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub cap_height: f32,
    pub italic_angle: f32,
    pub fixed_pitch: bool,
}

/// One font that a layout used, for writing it into a file.
pub struct FontFace<'a> {
    font: FontRef<'a>,
    monochrome: bool,
}

impl std::fmt::Debug for FontFace<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontFace")
            .field("name", &self.name())
            .finish_non_exhaustive()
    }
}

const EM: f32 = 1000.0;

fn location(coords: &[i16]) -> Vec<NormalizedCoord> {
    coords
        .iter()
        .map(|&c| NormalizedCoord::from_bits(c))
        .collect()
}

impl FontFace<'_> {
    /// The PostScript name, or nothing if the font has none.
    pub fn name(&self) -> String {
        self.font
            .localized_strings(StringId::POSTSCRIPT_NAME)
            .english_or_first()
            .map(|name| name.chars().collect())
            .unwrap_or_default()
    }

    /// Whether the font allows a part of its outlines in a document, by the flags of its
    /// `OS/2` table. Where several are set, the most generous counts.
    pub fn may_embed(&self) -> bool {
        const USAGE: u16 = 0x000E;
        const RESTRICTED: u16 = 0x0002;
        const WHOLE_OR_BITMAPS_ONLY: u16 = 0x0300;
        let Ok(os2) = self.font.os2() else {
            return true;
        };
        let flags = os2.fs_type();
        flags & USAGE != RESTRICTED && flags & WHOLE_OR_BITMAPS_ONLY == 0
    }

    pub fn metrics(&self, coords: &[i16]) -> FaceMetrics {
        let coords = location(coords);
        let m = self.font.metrics(Size::new(EM), LocationRef::new(&coords));
        FaceMetrics {
            ascent: m.ascent,
            descent: m.descent,
            cap_height: m.cap_height.unwrap_or(m.ascent),
            italic_angle: m.italic_angle,
            fixed_pitch: m.is_monospace,
        }
    }

    /// Advance width in thousandths of the em.
    pub fn advance(&self, glyph: u32, coords: &[i16]) -> f32 {
        let coords = location(coords);
        self.font
            .glyph_metrics(Size::new(EM), LocationRef::new(&coords))
            .advance_width(GlyphId::new(glyph))
            .unwrap_or(0.0)
    }

    /// Whether the glyph has colors of its own.
    pub fn is_color(&self, glyph: u32) -> bool {
        let id = GlyphId::new(glyph);
        !self.monochrome
            && (self.font.color_glyphs().get(id).is_some()
                || self
                    .font
                    .bitmap_strikes()
                    .glyph_for_size(Size::new(EM), id)
                    .is_some())
    }

    /// The outline in thousandths of the em, with the origin on the baseline and y down. It is
    /// empty for a space and for glyphs that are pictures.
    pub fn outline(&self, glyph: u32, coords: &[i16]) -> Path {
        crate::outline::unhinted(&self.font, glyph, EM, coords)
    }

    /// The glyph the font shows for a character by itself.
    pub fn glyph_of(&self, c: char) -> Option<u32> {
        self.font.charmap().map(c).map(|id| id.to_u32())
    }

    /// All characters of the font with their glyphs, in order of the characters.
    pub fn characters(&self) -> impl Iterator<Item = (char, u32)> {
        self.font
            .charmap()
            .mappings()
            .filter_map(|(c, id)| Some((char::from_u32(c)?, id.to_u32())))
            .collect::<Vec<_>>()
            .into_iter()
    }
}

impl TextSystem {
    /// From now on, every run that is laid out gets a font id of its own, which
    /// [`run_text`](Self::run_text) turns into its characters. The runs take memory until
    /// [`forget_runs`](Self::forget_runs).
    ///
    /// ```
    /// use mara_scene::{Op, Scene};
    /// use mara_text::{TextStyle, TextSystem};
    /// use mara_types::{Color, Point};
    /// let mut system = TextSystem::new();
    /// system.record_runs();
    /// let layout = system.layout(&"ab".into(), &TextStyle::default(), Default::default());
    /// let mut scene = Scene::new((40, 40), Color::WHITE);
    /// layout.paint(Point::ZERO, &mut scene);
    /// let Some(Op::Glyphs(run)) = scene.ops().first() else { return };
    /// let text = system.run_text(run.font).expect("recorded");
    /// assert_eq!(text.clusters().map(|(_, c)| c).collect::<String>(), "ab");
    /// ```
    pub fn record_runs(&mut self) {
        self.forget_layouts();
        self.registry.recording.get_or_insert_default();
    }

    /// Runs recorded since they were last forgotten.
    pub fn recorded_runs(&self) -> usize {
        let recording = self.registry.recording.as_ref();
        recording.map_or(0, |r| r.runs.len())
    }

    /// Frees the recorded runs. Scenes and layouts made so far cannot be drawn afterwards.
    pub fn forget_runs(&mut self) {
        self.forget_layouts();
        self.registry.forget_runs();
    }

    /// The characters of a recorded run.
    pub fn run_text(&self, font: FontId) -> Option<Arc<RunText>> {
        Some(self.registry.recording.as_ref()?.get(font)?.1.clone())
    }

    /// The font id that all runs of the same font share.
    pub fn shared_font(&self, font: FontId) -> FontId {
        let recording = self.registry.recording.as_ref();
        recording.and_then(|r| r.get(font)).map_or(font, |r| r.0)
    }

    /// A font that a layout of this system used.
    pub fn font_face(&self, font: FontId) -> Option<FontFace<'_>> {
        let face = self.registry.face(font)?;
        Some(FontFace {
            font: FontRef::from_index(face.font.data.as_ref(), face.font.index).ok()?,
            monochrome: face.appearance.as_ref().is_some_and(|a| a.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Constraints, TextStyle, TextSystem};
    use mara_scene::{Op, Scene};
    use mara_types::{Color, Point};

    /// Glyph counts and characters of all clusters of a text.
    fn clusters(system: &mut TextSystem, text: &str, width: f32) -> Vec<(usize, String)> {
        let style = TextStyle {
            ellipsis: true,
            max_lines: Some(1),
            ..TextStyle::default()
        };
        let layout = system.layout(&text.to_owned().into(), &style, Constraints::width(width));
        let mut scene = Scene::new((400, 40), Color::WHITE);
        layout.paint(Point::ZERO, &mut scene);
        let mut out = Vec::new();
        for op in scene.ops() {
            if let Op::Glyphs(run) = op {
                let text = system.run_text(run.font).expect("recorded");
                assert!(text.is_of(&run.glyphs));
                out.extend(text.clusters().map(|(g, c)| (g.len(), c.to_owned())));
            }
        }
        out
    }

    #[test]
    fn runs_know_their_characters_until_they_are_forgotten() {
        let font = |name: &str| {
            let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/test-fonts/");
            std::fs::read(format!("{folder}{name}")).expect("test font")
        };
        let mut system = TextSystem::with_fonts_only(vec![
            font("Inter-Regular.ttf"),
            font("NotoSansHebrew-Regular.ttf"),
        ]);
        system.record_runs();
        let one = |c: &str| (1, c.to_owned());
        assert_eq!(
            clusters(&mut system, "ax\u{301}", 300.0),
            [one("a"), (2, "x\u{301}".to_owned())]
        );
        // From left to right, as the glyphs are.
        assert_eq!(
            clusters(&mut system, "\u{5D0}\u{5D1}", 300.0),
            [one("\u{5D1}"), one("\u{5D0}")]
        );
        // The dots stand for no characters of the text.
        let cut = clusters(&mut system, "abcdefghijklmnop", 60.0);
        assert_eq!(cut.last(), Some(&one("")));
        assert!(cut.len() > 2 && cut[0] == one("a"), "{cut:?}");

        assert!(system.recorded_runs() >= 3);
        system.forget_runs();
        assert_eq!(system.recorded_runs(), 0);
        assert_eq!(clusters(&mut system, "a", 300.0), [one("a")]);
    }
}
