//! Reads back what a PDF file says, apart from the code that writes it, and refuses files
//! whose parts do not fit together.

use std::collections::BTreeMap;
use std::io::Read;

pub struct Reader {
    /// Each object without its frame, and its stream unpacked.
    objects: BTreeMap<u32, (String, Vec<u8>)>,
    trailer: String,
}

fn find(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    let rest = data.get(from..)?;
    Some(from + rest.windows(what.len()).position(|w| w == what)?)
}

/// What follows a name in a dictionary.
pub fn after<'a>(dictionary: &'a str, name: &str) -> Option<&'a str> {
    let at = dictionary.find(name)? + name.len();
    Some(dictionary[at..].trim_start())
}

fn number(text: &str) -> Option<u32> {
    let end = text.find(|c: char| !c.is_ascii_digit())?;
    text[..end].parse().ok()
}

/// The numbers of all objects that a text refers to.
fn references(text: &str) -> Vec<u32> {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || "[]<>/()".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    words
        .windows(3)
        .filter(|w| w[1] == "0" && w[2] == "R")
        .filter_map(|w| w[0].parse().ok())
        .collect()
}

impl Reader {
    pub fn new(data: &[u8]) -> Self {
        assert!(data.starts_with(b"%PDF-1.7\n"));
        assert!(data.ends_with(b"%%EOF\n"));
        let tail = String::from_utf8_lossy(&data[data.len() - 40..]).into_owned();
        let start: usize = after(&tail, "startxref\n")
            .and_then(|s| s.lines().next()?.parse().ok())
            .expect("start of the table");
        let table = std::str::from_utf8(&data[start..]).expect("plain table");
        let mut lines = table.lines();
        assert_eq!(lines.next(), Some("xref"));
        let count: usize = lines
            .next()
            .and_then(|l| l.strip_prefix("0 ")?.parse().ok())
            .expect("size of the table");
        let mut objects = BTreeMap::new();
        for (n, line) in lines.by_ref().take(count).enumerate().collect::<Vec<_>>() {
            assert_eq!(line.len(), 19, "{line:?}");
            if n == 0 {
                continue;
            }
            assert!(line.ends_with("00000 n "), "object {n} was never written");
            let at: usize = line[..10].parse().expect("offset");
            let frame = format!("{n} 0 obj\n");
            assert!(data[at..].starts_with(frame.as_bytes()), "object {n}");
            let from = at + frame.len();
            let end = find(data, b"endobj", from).expect("end of object");
            let stream = find(&data[..end], b">>\nstream\n", from);
            let Some(stream) = stream else {
                let body = String::from_utf8_lossy(&data[from..end]).into_owned();
                objects.insert(n as u32, (body, Vec::new()));
                continue;
            };
            let body = String::from_utf8_lossy(&data[from..stream + 2]).into_owned();
            let length = after(&body, "/Length ").and_then(number).expect("length") as usize;
            let bytes = &data[stream + 10..][..length];
            assert!(data[stream + 10 + length..].starts_with(b"\nendstream\nendobj\n"));
            let unpacked = if body.contains("/Filter/FlateDecode") {
                let mut out = Vec::new();
                flate2::read::ZlibDecoder::new(bytes)
                    .read_to_end(&mut out)
                    .expect("compressed stream");
                out
            } else {
                bytes.to_vec()
            };
            objects.insert(n as u32, (body, unpacked));
        }
        let trailer = lines.collect::<Vec<_>>().join("\n");
        let reader = Self { objects, trailer };
        for (body, _) in reader.objects.values() {
            for id in references(body) {
                assert!(reader.objects.contains_key(&id), "{id} in {body}");
            }
        }
        for page in 0..reader.pages().len() {
            reader.check_code(&reader.code(page));
        }
        for (body, code) in reader.objects.values() {
            if body.contains("/Subtype/Form") {
                reader.check_code(std::str::from_utf8(code).expect("plain code"));
            }
        }
        reader
    }

    fn check_code(&self, code: &str) {
        let (mut saved, mut text, mut marked) = (0, 0, 0);
        for word in code.split_ascii_whitespace() {
            match word {
                "q" => saved += 1,
                "Q" => saved -= 1,
                "BT" => text += 1,
                "ET" => text -= 1,
                "EMC" => marked -= 1,
                w if w.ends_with("BDC") => marked += 1,
                _ => {}
            }
            assert!(saved >= 0 && (0..=1).contains(&text) && (0..=1).contains(&marked));
        }
        assert_eq!((saved, text, marked), (0, 0, 0));
    }

    fn object(&self, id: u32) -> &str {
        &self.objects[&id].0
    }

    /// Dictionaries of all objects, for a look at single entries.
    pub fn bodies(&self) -> impl Iterator<Item = &str> {
        self.objects.values().map(|(body, _)| body.as_str())
    }

    pub fn streams(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.objects
            .values()
            .map(|(b, s)| (b.as_str(), s.as_slice()))
    }

    fn follow(&self, from: &str, name: &str) -> &str {
        let id = after(from, name).and_then(number).expect("reference");
        self.object(id)
    }

    pub fn catalog(&self) -> &str {
        self.follow(&self.trailer, "/Root ")
    }

    pub fn info(&self) -> &str {
        self.follow(&self.trailer, "/Info ")
    }

    pub fn pages(&self) -> Vec<&str> {
        let tree = self.follow(self.catalog(), "/Pages ");
        let kids = after(tree, "/Kids[").and_then(|k| k.split(']').next());
        let pages = references(kids.expect("kids"));
        let count = after(tree, "/Count ").and_then(number);
        assert_eq!(count, Some(pages.len() as u32));
        pages.into_iter().map(|id| self.object(id)).collect()
    }

    /// The drawing operators of a page.
    pub fn code(&self, page: usize) -> String {
        let body = self.pages()[page];
        let list = after(body, "/Contents[").and_then(|c| c.split(']').next());
        references(list.expect("contents"))
            .into_iter()
            .map(|id| String::from_utf8(self.objects[&id].1.clone()).expect("plain code"))
            .collect()
    }

    fn letters(&self, font: u32) -> BTreeMap<u16, String> {
        let id = after(self.object(font), "/ToUnicode ").and_then(number);
        let map = &self.objects[&id.expect("map")].1;
        std::str::from_utf8(map)
            .expect("plain map")
            .lines()
            .filter_map(|line| {
                let (code, text) = line
                    .strip_prefix('<')?
                    .strip_suffix('>')?
                    .split_once("><")?;
                (code.len() == 4 && !line.contains("FFFF"))
                    .then(|| Some((u16::from_str_radix(code, 16).ok()?, utf16(text))))?
            })
            .collect()
    }

    /// The text of a page in the order it is drawn, each run on a line of its own.
    pub fn text(&self, page: usize) -> String {
        let code = self.code(page);
        let mut out = String::new();
        self.text_of(&code, &mut out);
        out
    }

    fn text_of(&self, code: &str, out: &mut String) {
        let mut letters = BTreeMap::new();
        let mut instead = false;
        for line in code.lines() {
            if let Some(form) = line.strip_prefix("/X").and_then(|l| l.strip_suffix(" Do")) {
                let (body, code) = &self.objects[&form.parse().expect("object")];
                if body.contains("/Subtype/Form") {
                    self.text_of(std::str::from_utf8(code).expect("plain code"), out);
                }
            } else if line.ends_with(" Tf") {
                let font = line.strip_prefix("/F").and_then(number).expect("font");
                letters = self.letters(font);
            } else if let Some(text) = after(line, "/ActualText<FEFF") {
                out.push_str(&utf16(text.split('>').next().expect("text")));
                instead = true;
            } else if line == "EMC" {
                instead = false;
            } else if line == "ET" {
                out.push('\n');
            } else if line.ends_with("]TJ") && !instead {
                for part in line.split('<').skip(1) {
                    let codes = part.split('>').next().expect("codes");
                    for code in codes.as_bytes().chunks(4) {
                        let code = std::str::from_utf8(code).expect("digits");
                        let code = u16::from_str_radix(code, 16).expect("code");
                        out.push_str(letters.get(&code).map_or("\u{FFFD}", String::as_str));
                    }
                }
            }
        }
    }
}

fn utf16(digits: &str) -> String {
    let units: Vec<u16> = digits
        .as_bytes()
        .chunks(4)
        .map(|d| u16::from_str_radix(std::str::from_utf8(d).expect("digits"), 16).expect("unit"))
        .collect();
    String::from_utf16(&units).expect("valid text")
}
