//! The fonts of a file: one per face and instance, with the glyphs that were used. They are
//! written last, when those are known.

use super::Error;
use super::cff::{self, Outline};
use super::file::{File, Num, Ref, hex16};
use crate::text::TextSystem;
use mara_scene::{FontId, Path};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

/// Codes have two bytes. Few documents need a second font for the same face.
const MOST_GLYPHS: usize = 65_000;

/// One code of a font: a glyph that stands for certain characters. A glyph used for several
/// has several codes, so that each can be copied as what it was.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Used {
    glyph: u32,
    text: Box<str>,
    /// Only there to be found and copied. What is seen is drawn in another way.
    blank: bool,
}

struct Font {
    id: Ref,
    face: FontId,
    coords: Arc<[i16]>,
    codes: HashMap<Used, u16>,
    /// In the order of the codes, which start at 1, with their widths.
    used: Vec<(Used, i32)>,
}

/// The code of a glyph.
#[derive(Clone, Copy)]
pub(super) struct Code {
    pub font: Ref,
    pub code: u16,
    /// In thousandths of the font size.
    pub width: i32,
}

#[derive(Default)]
pub(super) struct Fonts {
    list: Vec<Font>,
    /// The font that still takes glyphs.
    open: HashMap<(FontId, Arc<[i16]>), usize>,
    /// What characters glyphs show by themselves.
    characters: HashMap<FontId, HashMap<u32, char>>,
}

impl Fonts {
    /// The code for a glyph of `face`, which is the id all runs of a font share.
    pub fn code(
        &mut self,
        file: &mut File<'_>,
        system: &TextSystem,
        (face, coords): (FontId, &Arc<[i16]>),
        (glyph, text, blank): (u32, &str, bool),
    ) -> Code {
        let key = (face, coords.clone());
        let full = |font: &Font| font.used.len() >= MOST_GLYPHS;
        let at = match self.open.get(&key) {
            Some(&at) if !full(&self.list[at]) => at,
            _ => {
                self.list.push(Font {
                    id: file.reserve(),
                    face,
                    coords: coords.clone(),
                    codes: HashMap::new(),
                    used: Vec::new(),
                });
                self.open.insert(key, self.list.len() - 1);
                self.list.len() - 1
            }
        };
        let font = &mut self.list[at];
        let used = Used {
            glyph,
            text: text.into(),
            blank,
        };
        let code = match font.codes.get(&used) {
            Some(&code) => code,
            None => {
                let width = system
                    .font_face(face)
                    .map_or(0.0, |f| f.advance(glyph, coords));
                let code = font.used.len() as u16 + 1;
                font.used
                    .push((used.clone(), width.clamp(0.0, 32000.0).round() as i32));
                font.codes.insert(used, code);
                code
            }
        };
        Code {
            font: font.id,
            code,
            width: font.used[usize::from(code) - 1].1,
        }
    }

    /// The character a glyph shows by itself, for text of which nothing else is known.
    pub fn character(&mut self, system: &TextSystem, face: FontId, glyph: u32) -> Option<char> {
        let map = self.characters.entry(face).or_insert_with(|| {
            let mut map = HashMap::new();
            if let Some(face) = system.font_face(face) {
                for (c, glyph) in face.characters() {
                    map.entry(glyph).or_insert(c);
                }
            }
            map
        });
        map.get(&glyph).copied()
    }

    pub fn write(&self, file: &mut File<'_>, system: &TextSystem) -> Result<(), Error> {
        for (n, font) in self.list.iter().enumerate() {
            font.write(file, system, n)?;
        }
        Ok(())
    }
}

impl Font {
    fn write(&self, file: &mut File<'_>, system: &TextSystem, n: usize) -> Result<(), Error> {
        let Some(face) = system.font_face(self.face) else {
            return file.object(self.id, "null");
        };
        // The font program names missing glyphs first.
        let mut outlines = vec![Outline {
            advance: 0,
            path: Path::new(),
        }];
        outlines.extend(self.used.iter().map(|(used, width)| Outline {
            advance: *width,
            path: if used.blank {
                Path::new()
            } else {
                face.outline(used.glyph, &self.coords)
            },
        }));
        let name = subset_name(n, &face.name());
        let program = file.reserve();
        let data = cff::font(&name, &outlines);
        file.stream(program, "/Subtype/CIDFontType0C", &data)?;

        let m = face.metrics(&self.coords);
        let mut area = [0.0_f32, 0.0, 0.0, 0.0];
        for r in outlines.iter().filter_map(|o| o.path.bounds()) {
            area[0] = area[0].min(r.x);
            area[1] = area[1].min(-r.bottom());
            area[2] = area[2].max(r.right());
            area[3] = area[3].max(-r.y);
        }
        let [left, bottom, right, top] = area.map(Num);
        // Symbolic, since the glyphs are numbered and not named after letters.
        let flags = 4 | i32::from(m.fixed_pitch) | i32::from(m.italic_angle != 0.0) << 6;
        let descriptor = file.add(&format!(
            "<</Type/FontDescriptor/FontName/{name}/Flags {flags}\
             /FontBBox[{left} {bottom} {right} {top}]/ItalicAngle {}/Ascent {}/Descent {}\
             /CapHeight {}/StemV 80/FontFile3 {program}>>",
            Num(m.italic_angle),
            Num(m.ascent),
            Num(m.descent),
            Num(m.cap_height),
        ))?;
        let mut widths = String::new();
        for (_, width) in &self.used {
            let _ = write!(widths, "{width} ");
        }
        let descendant = file.add(&format!(
            "<</Type/Font/Subtype/CIDFontType0/BaseFont/{name}\
             /CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>\
             /DW 0/W[1[{}]]/FontDescriptor {descriptor}>>",
            widths.trim_end(),
        ))?;
        let letters = file.reserve();
        file.stream(letters, "", self.letters().as_bytes())?;
        file.object(
            self.id,
            &format!(
                "<</Type/Font/Subtype/Type0/BaseFont/{name}/Encoding/Identity-H\
                 /DescendantFonts[{descendant}]/ToUnicode {letters}>>"
            ),
        )
    }

    /// Leads from codes to characters.
    fn letters(&self) -> String {
        let known: Vec<_> = self
            .used
            .iter()
            .enumerate()
            .filter(|(_, (used, _))| !used.text.is_empty())
            .collect();
        let mut out = String::from(
            "/CIDInit/ProcSet findresource begin\n12 dict begin\nbegincmap\n\
             /CIDSystemInfo<</Registry(Adobe)/Ordering(UCS)/Supplement 0>>def\n\
             /CMapName/Adobe-Identity-UCS def\n/CMapType 2 def\n\
             1 begincodespacerange\n<0000><FFFF>\nendcodespacerange\n",
        );
        // A block holds at most this many.
        for block in known.chunks(100) {
            let _ = writeln!(out, "{} beginbfchar", block.len());
            for (n, (used, _)) in block {
                let _ = write!(out, "<{:04X}><", n + 1);
                hex16(&used.text, &mut out);
                out.push_str(">\n");
            }
            out.push_str("endbfchar\n");
        }
        out.push_str("endcmap\nCMapName currentdict/CMap defineresource pop\nend\nend\n");
        out
    }
}

/// The name of a font of which only a part is there: six letters that tell parts of the same
/// font apart, and its own name.
fn subset_name(mut n: usize, name: &str) -> String {
    let mut out: Vec<u8> = (0..6)
        .map(|_| {
            let letter = b'A' + (n % 26) as u8;
            n /= 26;
            letter
        })
        .collect();
    out.reverse();
    out.push(b'+');
    let plain = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    let before = out.len();
    out.extend(name.bytes().filter(plain).take(100));
    if out.len() == before {
        out.extend(b"Font");
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::subset_name;

    #[test]
    fn names_are_plain_and_differ() {
        assert_eq!(subset_name(0, "Inter-Regular"), "AAAAAA+Inter-Regular");
        assert_eq!(subset_name(27, "A (b)/c"), "AAAABB+Abc");
        assert_eq!(subset_name(1, "字体"), "AAAAAB+Font");
    }
}
