//! Writes the outlines of some glyphs as a font program in the Compact Font Format, with
//! glyphs named by number (Adobe Technical Notes 5176 and 5177).
//!
//! Every kind of font ends up in this one format: curves of TrueType fonts are raised to
//! cubic ones, and a variable font is written as the instance that was used.

use mara_scene::{Path, PathVerb};
use mara_types::Point;

/// One glyph in thousandths of the em, with y down as paths have it.
pub(super) struct Outline {
    pub advance: i32,
    pub path: Path,
}

/// A font program whose glyph numbers are the places in `glyphs`. The first one stands for
/// glyphs that do not exist.
pub(super) fn font(name: &str, glyphs: &[Outline]) -> Vec<u8> {
    let header = [1, 0, 4, 4];
    let names = index(&[name.as_bytes().to_vec()]);
    let strings = index(&[b"Adobe".to_vec(), b"Identity".to_vec()]);
    let global = index(&[]);
    let programs: Vec<Vec<u8>> = glyphs.iter().map(program).collect();
    let programs = index(&programs);
    let count = glyphs.len() as u16;
    // All glyphs after the first, numbered one after the other.
    let charset = match count {
        0 | 1 => vec![0],
        n => [&[2][..], &1_u16.to_be_bytes(), &(n - 2).to_be_bytes()].concat(),
    };
    // All glyphs use the only private dictionary there is.
    let select = [&[3, 0, 1, 0, 0, 0][..], &count.to_be_bytes()].concat();
    // Widths are given with each glyph.
    let private: Vec<u8> = [operand(0), vec![20], operand(0), vec![21]].concat();
    let top = |at: [usize; 5]| {
        let [charset, select, programs, fonts, _] = at;
        let mut d = Vec::new();
        // Registry and ordering are the first strings that are not predefined.
        for v in [391, 392, 0] {
            d.extend(operand(v));
        }
        d.extend([12, 30]);
        d.extend(operand(i32::from(count)));
        d.extend([12, 34]);
        for (at, operator) in [
            (charset, &[15][..]),
            (select, &[12, 37]),
            (programs, &[17]),
            (fonts, &[12, 36]),
        ] {
            d.extend(wide(at as i32));
            d.extend(operator);
        }
        index(&[d])
    };
    let fonts = |private_at: usize| {
        let mut d = operand(private.len() as i32);
        d.extend(wide(private_at as i32));
        d.push(18);
        index(&[d])
    };
    // Offsets always take the same room, so the sizes are known before the places.
    let mut at = [0; 5];
    let mut next = header.len() + names.len() + top(at).len() + strings.len() + global.len();
    let sizes = [
        charset.len(),
        select.len(),
        programs.len(),
        fonts(0).len(),
        private.len(),
    ];
    for (at, size) in at.iter_mut().zip(sizes) {
        *at = next;
        next += size;
    }
    [
        &header[..],
        &names,
        &top(at),
        &strings,
        &global,
        &charset,
        &select,
        &programs,
        &fonts(at[4]),
        &private,
    ]
    .concat()
}

/// A list of byte strings with their offsets.
fn index(items: &[Vec<u8>]) -> Vec<u8> {
    let mut out = (items.len() as u16).to_be_bytes().to_vec();
    if items.is_empty() {
        return out;
    }
    let total = 1 + items.iter().map(Vec::len).sum::<usize>() as u32;
    let width = (4 - total.leading_zeros() as usize / 8).max(1);
    out.push(width as u8);
    let mut at = 1_u32;
    for size in std::iter::once(0).chain(items.iter().map(Vec::len)) {
        at += size as u32;
        out.extend(&at.to_be_bytes()[4 - width..]);
    }
    for item in items {
        out.extend(item);
    }
    out
}

/// A whole number in a dictionary, in the fewest bytes.
fn operand(v: i32) -> Vec<u8> {
    match v {
        -107..=107 => vec![(v + 139) as u8],
        108..=1131 => vec![((v - 108) >> 8) as u8 + 247, (v - 108) as u8],
        -1131..=-108 => vec![((-v - 108) >> 8) as u8 + 251, (-v - 108) as u8],
        -32768..=32767 => [&[28][..], &(v as i16).to_be_bytes()].concat(),
        _ => wide(v),
    }
}

/// A whole number that always takes five bytes.
fn wide(v: i32) -> Vec<u8> {
    [&[29][..], &v.to_be_bytes()].concat()
}

/// Draws one glyph relative to where the last step ended.
struct Program {
    code: Vec<u8>,
    at: (i32, i32),
}

impl Program {
    fn number(&mut self, v: i32) {
        // Numbers of this size are the same here as in a dictionary.
        self.code.extend(operand(v.clamp(-32000, 32000)));
    }

    fn step(&mut self, p: Point) {
        // Rounded from the outline itself, so that errors do not add up.
        let place = |v: f32| v.clamp(-16000.0, 16000.0).round() as i32;
        let to = (place(p.x), place(-p.y));
        self.number(to.0 - self.at.0);
        self.number(to.1 - self.at.1);
        self.at = to;
    }

    fn curve(&mut self, a: Point, b: Point, to: Point) {
        for p in [a, b, to] {
            self.step(p);
        }
        self.code.push(8);
    }
}

fn program(glyph: &Outline) -> Vec<u8> {
    let mut p = Program {
        code: Vec::new(),
        at: (0, 0),
    };
    p.number(glyph.advance);
    let mut last = Point::ZERO;
    let mut first = Point::ZERO;
    for verb in glyph.path.verbs() {
        match *verb {
            PathVerb::MoveTo(to) => {
                p.step(to);
                p.code.push(21);
                (first, last) = (to, to);
            }
            PathVerb::LineTo(to) => {
                p.step(to);
                p.code.push(5);
                last = to;
            }
            PathVerb::QuadTo(c, to) => {
                let (a, b) = raise(last, c, to);
                p.curve(a, b, to);
                last = to;
            }
            PathVerb::CubicTo(a, b, to) => {
                p.curve(a, b, to);
                last = to;
            }
            // Contours close by themselves.
            PathVerb::Close => last = first,
        }
    }
    p.code.push(14);
    p.code
}

/// The control points of the cubic curve that equals a quadratic one.
pub(super) fn raise(from: Point, c: Point, to: Point) -> (Point, Point) {
    let near = |p: Point| Point::new(p.x + (c.x - p.x) * 2.0 / 3.0, p.y + (c.y - p.y) * 2.0 / 3.0);
    (near(from), near(to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_the_fewest_bytes() {
        assert_eq!(operand(0), [139]);
        assert_eq!(operand(-107), [32]);
        assert_eq!(operand(108), [247, 0]);
        assert_eq!(operand(1131), [250, 255]);
        assert_eq!(operand(-108), [251, 0]);
        assert_eq!(operand(-1131), [254, 255]);
        assert_eq!(operand(1132), [28, 4, 108]);
        assert_eq!(operand(40000), [29, 0, 0, 156, 64]);
    }

    #[test]
    fn offsets_lead_to_the_parts() {
        let box_path = Path::rect(mara_types::Rect::new(100.0, -700.0, 400.0, 700.0));
        let glyphs = [
            Outline {
                advance: 500,
                path: Path::new(),
            },
            Outline {
                advance: 600,
                path: box_path,
            },
        ];
        let data = font("Test", &glyphs);
        // Header, name index with one name of four letters, then the top dictionary.
        assert_eq!(&data[..4], &[1, 0, 4, 4]);
        assert_eq!(&data[9..13], b"Test");
        let top = &data[18..];
        let find = |operator: &[u8]| {
            let at = top
                .windows(operator.len() + 5)
                .position(|w| w[0] == 29 && w.ends_with(operator))
                .expect("operator");
            i32::from_be_bytes(top[at + 1..at + 5].try_into().expect("four bytes")) as usize
        };
        assert_eq!(&data[find(&[15])..][..5], &[2, 0, 1, 0, 0]);
        assert_eq!(&data[find(&[12, 37])..][..8], &[3, 0, 1, 0, 0, 0, 0, 2]);
        // Two programs; the second moves to the top left corner of the box first.
        let programs = &data[find(&[17])..];
        assert_eq!(&programs[..3], &[0, 2, 1]);
        let second = &programs[3 + 3 + usize::from(programs[4]) - 1..];
        let start: Vec<u8> = [operand(600), operand(100), operand(700), vec![21]].concat();
        assert!(second.starts_with(&start), "{second:?}");
    }
}
