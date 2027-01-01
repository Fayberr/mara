//! The container of a file and the numbers in its buffers. Every read is checked against the
//! bytes that are there, and everything made from them is charged to a budget first.

use super::error::{ModelError, Result, broken, too_large, unsupported};
use super::json::{self, Value};
use std::cell::Cell;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Of the file itself and of each one it names.
const MAX_FILE: u64 = 1 << 30;
/// Bytes a model may make of its buffers: at least this, and this many times what it has.
const LEAST: u64 = 64 << 20;
const TIMES: u64 = 24;
const MOST: u64 = 3 << 30;

/// A file taken apart.
pub(super) struct Source {
    pub json: Value,
    buffers: Vec<Arc<[u8]>>,
    folder: Option<PathBuf>,
    /// Bytes that may still be made.
    left: Cell<u64>,
}

pub(super) fn read_file(path: &Path) -> Result<Arc<[u8]>> {
    let wrong = |e: std::io::Error| ModelError::File(format!("{}: {e}", path.display()).into());
    let file = std::fs::File::open(path).map_err(wrong)?;
    let mut bytes = Vec::new();
    // Counted while reading: what the system says of a size is not true for every file.
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(wrong)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(too_large(format!("{} is over 1 GiB", path.display())));
    }
    Ok(bytes.into())
}

/// Where four bytes start, as a number.
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// The JSON and the binary chunk of a `.glb`, or a `.gltf` as it is.
fn chunks(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>)> {
    if !bytes.starts_with(b"glTF") {
        return Ok((bytes, None));
    }
    match word(bytes, 4) {
        Some(2) => {}
        Some(version) => {
            return Err(unsupported(format!("glTF {version}, only 2 is read")));
        }
        None => return Err(broken("it ends in its header")),
    }
    let (mut at, mut text, mut binary) = (12, None, None);
    while at < bytes.len() {
        let (Some(length), Some(kind)) = (word(bytes, at), word(bytes, at + 4)) else {
            return Err(broken("it ends in the header of a chunk"));
        };
        let end = (at + 8).checked_add(length as usize);
        let chunk = end
            .and_then(|end| bytes.get(at + 8..end))
            .ok_or_else(|| broken("it ends inside a chunk"))?;
        match kind {
            0x4e4f_534a if text.is_none() => text = Some(chunk),
            0x004e_4942 if binary.is_none() => binary = Some(chunk),
            _ => {}
        }
        at += 8 + chunk.len();
    }
    let text = text.ok_or_else(|| broken("it has no JSON"))?;
    Ok((text, binary))
}

/// What follows `data:...;base64,`.
fn base64(text: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0_u32, 0);
    for byte in text.trim_end_matches('=').bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err(broken("data inside the file is no base64")),
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Ok(out)
}

/// `%20` and the like in the name of a file.
fn plain(uri: &str) -> Option<String> {
    let mut out = Vec::with_capacity(uri.len());
    let mut bytes = uri.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let mut digit = || char::from(bytes.next()?).to_digit(16);
        out.push((digit()? * 16 + digit()?) as u8);
    }
    String::from_utf8(out).ok()
}

impl Source {
    pub fn open(bytes: &[u8], folder: Option<PathBuf>) -> Result<Self> {
        let (text, binary) = chunks(bytes)?;
        let json = json::parse(text)?;
        let version = json.get("asset").and_then(|a| a.text("version"));
        match version {
            Some(v) if v.starts_with("2.") => {}
            Some(v) => return Err(unsupported(format!("glTF {v}, only 2 is read"))),
            None => return Err(broken("it does not say that it is glTF")),
        }
        let mut this = Self {
            buffers: Vec::new(),
            folder,
            left: Cell::new(0),
            json,
        };
        let mut total = bytes.len() as u64;
        for index in 0..this.json.list("buffers").len() {
            let buffer = &this.json.list("buffers")[index];
            let bytes = match buffer.text("uri") {
                Some(uri) => this.named(uri)?,
                // The binary chunk, which is the first buffer.
                None => binary.filter(|_| index == 0).unwrap_or_default().into(),
            };
            let length = buffer.index("byteLength")?.unwrap_or(0);
            if bytes.len() < length {
                return Err(broken(format!(
                    "buffer {index} has {} bytes and not {length}",
                    bytes.len()
                )));
            }
            total += bytes.len() as u64;
            if total > MAX_FILE * 2 {
                return Err(too_large("its buffers are over 2 GiB"));
            }
            this.buffers.push(bytes);
        }
        this.left.set((total * TIMES).clamp(LEAST, MOST));
        Ok(this)
    }

    /// The bytes behind a `uri`: in the text itself, or in a file beside the model.
    pub fn named(&self, uri: &str) -> Result<Arc<[u8]>> {
        if let Some(data) = uri.strip_prefix("data:") {
            let data = data.split_once(";base64,").map(|(_, data)| data);
            let data = data.ok_or_else(|| unsupported("data in the file other than base64"))?;
            return Ok(base64(data)?.into());
        }
        let Some(folder) = &self.folder else {
            return Err(ModelError::File(
                format!("it needs the file `{uri}`, so load it from its path").into(),
            ));
        };
        let name = plain(uri).ok_or_else(|| broken(format!("`{uri}` is no file name")))?;
        let path = Path::new(&name);
        let inside = |c: Component<'_>| matches!(c, Component::Normal(_) | Component::CurDir);
        if name.contains([':', '\\']) || !path.components().all(inside) {
            return Err(unsupported(format!(
                "the file `{uri}`, which is not in the folder of the model"
            )));
        }
        read_file(&folder.join(path))
    }

    /// Charges what is about to be made.
    pub fn charge(&self, bytes: u64) -> Result<()> {
        let left = self.left.get().checked_sub(bytes).ok_or_else(|| {
            too_large("what is made of its buffers takes more memory than its size allows")
        })?;
        self.left.set(left);
        Ok(())
    }

    fn view(&self, index: usize) -> Result<(&[u8], usize)> {
        let views = self.json.list("bufferViews");
        let view = views
            .get(index)
            .ok_or_else(|| broken(format!("there is no buffer view {index}")))?;
        if let Some(extensions) = view.get("extensions")
            && ["EXT_meshopt_compression", "KHR_meshopt_compression"]
                .iter()
                .any(|name| extensions.get(name).is_some())
        {
            return Err(unsupported("meshes compressed with meshopt"));
        }
        let buffer = view.index("buffer")?.and_then(|b| self.buffers.get(b));
        let buffer = buffer.ok_or_else(|| broken(format!("buffer view {index} has no buffer")))?;
        let start = view.index("byteOffset")?.unwrap_or(0);
        let length = view.index("byteLength")?.unwrap_or(0);
        let bytes = start
            .checked_add(length)
            .and_then(|end| buffer.get(start..end))
            .ok_or_else(|| broken(format!("buffer view {index} is outside of its buffer")))?;
        Ok((bytes, view.index("byteStride")?.unwrap_or(0)))
    }

    pub fn view_bytes(&self, index: usize) -> Result<&[u8]> {
        Ok(self.view(index)?.0)
    }

    /// The numbers of an accessor: `wide` for each element.
    pub fn floats(&self, index: usize, wide: usize) -> Result<Vec<f32>> {
        let accessor = self.accessor(index, Some(wide))?;
        let count = accessor.count * wide;
        self.charge(count as u64 * 4)?;
        let mut out = vec![0.0; count];
        if let Some(elements) = accessor.elements()? {
            for (out, element) in out.chunks_exact_mut(wide).zip(elements) {
                for (out, bytes) in out
                    .iter_mut()
                    .zip(element.chunks_exact(accessor.kind.size()))
                {
                    *out = accessor.kind.float(bytes, accessor.normalized);
                }
            }
        }
        if let Some((places, values)) = accessor.sparse()? {
            let values = values.chunks_exact(accessor.kind.size() * wide);
            for (place, element) in places.zip(values) {
                let to = out.get_mut(place * wide..(place + 1) * wide);
                let to = to.ok_or_else(|| {
                    broken(format!("accessor {index} replaces what it does not have"))
                })?;
                for (to, bytes) in to
                    .iter_mut()
                    .zip(element.chunks_exact(accessor.kind.size()))
                {
                    *to = accessor.kind.float(bytes, accessor.normalized);
                }
            }
        }
        if out.iter().any(|v| !v.is_finite()) {
            return Err(broken(format!("accessor {index} has what is no number")));
        }
        Ok(out)
    }

    /// How many elements an accessor has, and how many numbers each.
    pub fn shape(&self, index: usize) -> Result<(usize, usize)> {
        let accessor = self.accessor(index, None)?;
        Ok((accessor.count, accessor.wide))
    }

    /// Indices of vertices.
    pub fn indices(&self, index: usize) -> Result<Vec<u32>> {
        let accessor = self.accessor(index, Some(1))?;
        self.charge(accessor.count as u64 * 4)?;
        if matches!(accessor.kind, Kind::I8 | Kind::I16 | Kind::F32) {
            return Err(broken(format!("accessor {index} has no indices")));
        }
        let elements = accessor.elements()?;
        let elements = elements
            .filter(|_| accessor.json.get("sparse").is_none())
            .ok_or_else(|| unsupported("indices that are left out or replaced"))?;
        Ok(elements.map(|bytes| accessor.kind.whole(bytes)).collect())
    }

    fn accessor(&self, index: usize, wide: Option<usize>) -> Result<Accessor<'_>> {
        let json = self
            .json
            .list("accessors")
            .get(index)
            .ok_or_else(|| broken(format!("there is no accessor {index}")))?;
        let wrong = |what: &str| broken(format!("accessor {index} {what}"));
        let has = match json.text("type") {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            _ => return Err(wrong("has an unknown type")),
        };
        if wide.is_some_and(|wide| wide != has) {
            return Err(wrong("does not fit its use"));
        }
        let kind = json.index("componentType")?.and_then(Kind::from);
        let count = json.index("count")?.unwrap_or(0);
        // Far over what the budget allows, and small enough to count with.
        if count > 1 << 31 {
            return Err(too_large(format!("accessor {index} has {count} elements")));
        }
        Ok(Accessor {
            source: self,
            json,
            index,
            kind: kind.ok_or_else(|| wrong("has unknown numbers"))?,
            normalized: json.flag("normalized"),
            wide: has,
            count,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    I8,
    U8,
    I16,
    U16,
    U32,
    F32,
}

impl Kind {
    fn from(code: usize) -> Option<Self> {
        Some(match code {
            5120 => Self::I8,
            5121 => Self::U8,
            5122 => Self::I16,
            5123 => Self::U16,
            5125 => Self::U32,
            5126 => Self::F32,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::U32 | Self::F32 => 4,
        }
    }

    /// `bytes` are as many as [`size`](Self::size) says.
    fn float(self, bytes: &[u8], normalized: bool) -> f32 {
        let (value, most) = match (self, bytes) {
            (Self::I8, &[a]) => (f32::from(a as i8), 127.0),
            (Self::U8, &[a]) => (f32::from(a), 255.0),
            (Self::I16, &[a, b]) => (f32::from(i16::from_le_bytes([a, b])), 32767.0),
            (Self::U16, &[a, b]) => (f32::from(u16::from_le_bytes([a, b])), 65535.0),
            (Self::U32, &[a, b, c, d]) => (u32::from_le_bytes([a, b, c, d]) as f32, 1.0),
            (Self::F32, &[a, b, c, d]) => (f32::from_le_bytes([a, b, c, d]), 1.0),
            _ => (0.0, 1.0),
        };
        if normalized {
            (value / most).max(-1.0)
        } else {
            value
        }
    }

    fn whole(self, bytes: &[u8]) -> u32 {
        match *bytes {
            [a] => u32::from(a),
            [a, b] => u32::from(u16::from_le_bytes([a, b])),
            [a, b, c, d] => u32::from_le_bytes([a, b, c, d]),
            _ => 0,
        }
    }
}

struct Accessor<'a> {
    source: &'a Source,
    json: &'a Value,
    index: usize,
    kind: Kind,
    normalized: bool,
    wide: usize,
    count: usize,
}

impl<'a> Accessor<'a> {
    /// The bytes of each element, or `None` if all are zero.
    fn elements(&self) -> Result<Option<impl Iterator<Item = &'a [u8]> + use<'a>>> {
        let Some(view) = self.json.index("bufferView")? else {
            return Ok(None);
        };
        let (bytes, step) = self.source.view(view)?;
        let size = self.kind.size() * self.wide;
        let step = if step == 0 { size } else { step };
        let start = self.json.index("byteOffset")?.unwrap_or(0);
        let end = self
            .count
            .saturating_sub(1)
            .checked_mul(step)
            .and_then(|last| last.checked_add(size)?.checked_add(start));
        let inside = self.count == 0 || end.is_some_and(|end| end <= bytes.len());
        if !inside || step < size {
            return Err(broken(format!(
                "accessor {} reads outside of its buffer view",
                self.index
            )));
        }
        let bytes = bytes.get(start..).unwrap_or_default();
        Ok(Some(
            (0..self.count).map(move |i| &bytes[i * step..][..size]),
        ))
    }

    /// Elements that are replaced: which, and the bytes of their values.
    fn sparse(&self) -> Result<Option<(impl Iterator<Item = usize> + use<'a>, &'a [u8])>> {
        let Some(sparse) = self.json.get("sparse") else {
            return Ok(None);
        };
        let wrong = || broken(format!("accessor {} replaces wrongly", self.index));
        let count = sparse.index("count")?.unwrap_or(0);
        let part = |name: &str, size: usize| -> Result<&'a [u8]> {
            let part = sparse.get(name).ok_or_else(wrong)?;
            let view = part.index("bufferView")?.ok_or_else(wrong)?;
            let start = part.index("byteOffset")?.unwrap_or(0);
            let end = count.checked_mul(size).and_then(|n| n.checked_add(start));
            let bytes = self.source.view_bytes(view)?;
            end.and_then(|end| bytes.get(start..end)).ok_or_else(wrong)
        };
        let places = sparse.get("indices").ok_or_else(wrong)?;
        let kind = places.index("componentType")?.and_then(Kind::from);
        let kind = kind
            .filter(|k| matches!(k, Kind::U8 | Kind::U16 | Kind::U32))
            .ok_or_else(wrong)?;
        let places = part("indices", kind.size())?.chunks_exact(kind.size());
        let values = part("values", self.kind.size() * self.wide)?;
        Ok(Some((places.map(move |p| kind.whole(p) as usize), values)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file whose only buffer is `bytes`, with `rest` beside it.
    fn source(bytes: &[u8], rest: &str) -> Result<Source> {
        let text = format!(
            r#"{{"asset": {{"version": "2.0"}}, "buffers": [{{"byteLength": {}}}], {rest}}}"#,
            bytes.len()
        );
        let mut file = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
        for (kind, chunk) in [(b"JSON", text.as_bytes()), (b"BIN\0", bytes)] {
            file.extend((chunk.len() as u32).to_le_bytes());
            file.extend(kind);
            file.extend(chunk);
        }
        Source::open(&file, None)
    }

    #[test]
    fn numbers_of_every_kind_are_read_with_steps_and_replacements() {
        let bytes = [255, 0, 9, 9, 128, 127, 9, 9, 1, 0, 51, 102];
        let source = source(
            &bytes,
            r#""bufferViews": [
                {"buffer": 0, "byteLength": 8, "byteStride": 4},
                {"buffer": 0, "byteOffset": 8, "byteLength": 4}],
            "accessors": [
                {"bufferView": 0, "componentType": 5121, "normalized": true, "count": 2, "type": "VEC2"},
                {"bufferView": 0, "componentType": 5120, "normalized": true, "count": 2, "type": "VEC2"},
                {"bufferView": 0, "componentType": 5123, "count": 2, "type": "SCALAR"},
                {"componentType": 5121, "count": 3, "type": "VEC2", "sparse": {"count": 1,
                    "indices": {"bufferView": 1, "componentType": 5121},
                    "values": {"bufferView": 1, "byteOffset": 2}}},
                {"bufferView": 0, "componentType": 5121, "count": 3, "type": "VEC2"},
                {"componentType": 5126, "count": 900000000, "type": "VEC4"}]"#,
        )
        .expect("opens");
        let half = 128.0 / 255.0;
        assert_eq!(source.floats(0, 2), Ok(vec![1.0, 0.0, half, 127.0 / 255.0]));
        assert_eq!(
            source.floats(1, 2),
            Ok(vec![-1.0 / 127.0, 0.0, -1.0, 1.0]),
            "-128 is -1 as well"
        );
        assert_eq!(source.indices(2), Ok(vec![255, 128 + 127 * 256]));
        assert_eq!(
            source.floats(3, 2),
            Ok(vec![0.0, 0.0, 51.0, 102.0, 0.0, 0.0])
        );
        let text = |r: Result<Vec<f32>>| r.expect_err("refused").to_string();
        assert!(text(source.floats(4, 2)).contains("outside"));
        assert!(text(source.floats(5, 4)).contains("too large"));
        assert!(text(source.floats(0, 3)).contains("fit"));
    }

    #[test]
    fn data_and_names_in_the_text_are_read_and_no_file_outside_the_folder() {
        assert_eq!(base64("TWFyYQ==").as_deref(), Ok(&b"Mara"[..]));
        assert!(base64("TW*y").is_err());
        assert_eq!(plain("a%20b.png").as_deref(), Some("a b.png"));
        assert_eq!(plain("a%2"), None);
        let mut source = source(&[], r#""nodes": []"#).expect("opens");
        let error = |s: &Source, uri| s.named(uri).expect_err("refused");
        assert!(matches!(error(&source, "a.bin"), ModelError::File(_)));
        source.folder = Some(std::env::temp_dir());
        for uri in [
            "../a.bin",
            "/etc/passwd",
            "a/%2e%2e/%2e%2e/b",
            "C:x",
            "a\\..\\b",
            "http://x/y",
        ] {
            assert!(
                matches!(error(&source, uri), ModelError::Unsupported(_)),
                "{uri}"
            );
        }
        assert!(matches!(
            error(&source, "not-there.bin"),
            ModelError::File(_)
        ));
    }
}
