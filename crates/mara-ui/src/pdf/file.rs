//! The objects of a PDF file, written one after the other. Only their offsets are kept.

use super::Error;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use mara_types::{Affine, Color};
use std::fmt::Write as _;
use std::io::Write;

/// The number of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Ref(pub u32);

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} 0 R", self.0)
    }
}

/// An offset in the cross-reference table has ten digits.
const MOST_BYTES: u64 = 9_999_999_999;

pub(super) struct File<'a> {
    out: &'a mut dyn Write,
    at: u64,
    /// Where each object starts, 0 for one that is still to come.
    offsets: Vec<u64>,
    /// Two running hashes of everything written, which name the file.
    hash: [u64; 2],
}

impl<'a> File<'a> {
    pub fn new(out: &'a mut dyn Write) -> Result<Self, Error> {
        let mut file = Self {
            out,
            at: 0,
            offsets: Vec::new(),
            hash: [0xcbf2_9ce4_8422_2325, 0x6c62_272e_07bb_0142],
        };
        // The second line tells programs that the file is not text.
        file.put(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n")?;
        Ok(file)
    }

    fn put(&mut self, bytes: &[u8]) -> Result<(), Error> {
        for &b in bytes {
            self.hash[0] = (self.hash[0] ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
            self.hash[1] =
                (self.hash[1].rotate_left(5) ^ u64::from(b)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
        self.at += bytes.len() as u64;
        if self.at > MOST_BYTES {
            return Err(Error::TooLarge);
        }
        self.out.write_all(bytes).map_err(Error::Io)
    }

    /// A number for an object that is written later.
    pub fn reserve(&mut self) -> Ref {
        self.offsets.push(0);
        Ref(self.offsets.len() as u32)
    }

    pub fn object(&mut self, id: Ref, body: &str) -> Result<(), Error> {
        self.begin(id)?;
        self.put(body.as_bytes())?;
        self.put(b"\nendobj\n")
    }

    /// Writes an object under a new number.
    pub fn add(&mut self, body: &str) -> Result<Ref, Error> {
        let id = self.reserve();
        self.object(id, body)?;
        Ok(id)
    }

    fn begin(&mut self, id: Ref) -> Result<(), Error> {
        self.offsets[id.0 as usize - 1] = self.at;
        self.put(format!("{} 0 obj\n", id.0).as_bytes())
    }

    /// Writes a stream as it is. `entries` are those of its dictionary besides the length.
    pub fn raw_stream(&mut self, id: Ref, entries: &str, data: &[u8]) -> Result<(), Error> {
        self.begin(id)?;
        self.put(format!("<<{entries}/Length {}>>\nstream\n", data.len()).as_bytes())?;
        self.put(data)?;
        self.put(b"\nendstream\nendobj\n")
    }

    /// Writes a compressed stream.
    pub fn stream(&mut self, id: Ref, entries: &str, data: &[u8]) -> Result<(), Error> {
        let mut zip = ZlibEncoder::new(Vec::new(), Compression::default());
        zip.write_all(data).map_err(Error::Io)?;
        let data = zip.finish().map_err(Error::Io)?;
        self.raw_stream(id, &format!("{entries}/Filter/FlateDecode"), &data)
    }

    /// Writes the table of objects and the end of the file.
    pub fn finish(mut self, catalog: Ref, info: Ref) -> Result<(), Error> {
        let start = self.at;
        let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", self.offsets.len() + 1);
        for offset in &self.offsets {
            // An object nobody wrote is a free one, and a reference to it means nothing.
            let _ = match offset {
                0 => writeln!(table, "0000000000 00000 f "),
                offset => writeln!(table, "{offset:010} 00000 n "),
            };
        }
        let [a, b] = self.hash;
        let _ = write!(
            table,
            "trailer\n<</Size {}/Root {catalog}/Info {info}/ID[<{a:016x}{b:016x}><{a:016x}{b:016x}>]>>\n\
             startxref\n{start}\n%%EOF\n",
            self.offsets.len() + 1,
        );
        self.put(table.as_bytes())?;
        self.out.flush().map_err(Error::Io)
    }
}

/// A number as PDF knows it: no exponent, and only as many digits as can be seen.
#[derive(Clone, Copy)]
pub(super) struct Num(pub f32);

impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        digits(f64::from(self.0), 3, f)
    }
}

/// The same with more digits, for what is multiplied by large numbers.
#[derive(Clone, Copy)]
pub(super) struct Fine(pub f64);

impl std::fmt::Display for Fine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        digits(self.0, 7, f)
    }
}

fn digits(value: f64, places: usize, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    if !value.is_finite() {
        return f.write_str("0");
    }
    let text = format!("{:.places$}", value.clamp(-1e9, 1e9));
    let text = text.trim_end_matches('0').trim_end_matches('.');
    f.write_str(if matches!(text, "" | "-0") { "0" } else { text })
}

/// The six numbers of a matrix.
pub(super) fn matrix(m: Affine) -> String {
    let [a, b, c, d, e, f] = m.0;
    let fine = |v: f32| Fine(f64::from(v));
    format!(
        "{} {} {} {} {} {}",
        fine(a),
        fine(b),
        fine(c),
        fine(d),
        Num(e),
        Num(f)
    )
}

pub(super) fn rgb(color: Color) -> String {
    let part = |v: f32| Num(v.clamp(0.0, 1.0));
    format!("{} {} {}", part(color.r), part(color.g), part(color.b))
}

/// A text string in UTF-16, which holds every character.
pub(super) fn text(value: &str) -> String {
    let mut out = String::from("<FEFF");
    hex16(value, &mut out);
    out.push('>');
    out
}

pub(super) fn hex16(value: &str, out: &mut String) {
    for unit in value.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
}

/// A string of bytes, for addresses and language tags.
pub(super) fn ascii(value: &str) -> String {
    let mut out = String::from("(");
    for b in value.bytes() {
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(char::from(b));
            }
            0x20..=0x7E => out.push(char::from(b)),
            // Addresses write other bytes this way.
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out.push(')');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_no_exponent_and_no_needless_digits() {
        let num = |v: f32| Num(v).to_string();
        assert_eq!(num(1.0), "1");
        assert_eq!(num(-0.25), "-0.25");
        assert_eq!(num(1e-9), "0");
        assert_eq!(num(-1e-9), "0");
        assert_eq!(num(100.0), "100");
        assert_eq!(num(f32::NAN), "0");
        assert_eq!(num(f32::MAX), "1000000000");
        assert_eq!(Fine(0.000_244_1).to_string(), "0.0002441");
    }

    #[test]
    fn strings_cannot_end_early() {
        assert_eq!(ascii("a(b)\\é"), "(a\\(b\\)\\\\%C3%A9)");
        assert_eq!(text("é😀"), "<FEFF00E9D83DDE00>");
    }
}
