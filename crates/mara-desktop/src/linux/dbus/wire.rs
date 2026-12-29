//! Minimal D-Bus v1 little-endian wire encoder/decoder.

use crate::{DesktopError, Result};

/// A D-Bus message body value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Byte(u8),
    Bool(bool),
    Int16(i16),
    Uint16(u16),
    Int32(i32),
    Uint32(u32),
    Int64(i64),
    Uint64(u64),
    Double(f64),
    String(String),
    ObjectPath(String),
    Signature(String),
    Array {
        elem_sig: String,
        items: Vec<Value>,
    },
    Struct(Vec<Value>),
    Dict {
        key_sig: String,
        val_sig: String,
        entries: Vec<(Value, Value)>,
    },
    Variant(Box<Value>),
}

impl Value {
    pub fn signature(&self) -> String {
        match self {
            Self::Byte(_) => "y".into(),
            Self::Bool(_) => "b".into(),
            Self::Int16(_) => "n".into(),
            Self::Uint16(_) => "q".into(),
            Self::Int32(_) => "i".into(),
            Self::Uint32(_) => "u".into(),
            Self::Int64(_) => "x".into(),
            Self::Uint64(_) => "t".into(),
            Self::Double(_) => "d".into(),
            Self::String(_) => "s".into(),
            Self::ObjectPath(_) => "o".into(),
            Self::Signature(_) => "g".into(),
            Self::Array { elem_sig, .. } => format!("a{elem_sig}"),
            Self::Struct(fields) => {
                let mut s = String::from("(");
                for f in fields {
                    s.push_str(&f.signature());
                }
                s.push(')');
                s
            }
            Self::Dict {
                key_sig, val_sig, ..
            } => format!("a{{{key_sig}{val_sig}}}"),
            Self::Variant(_) => "v".into(),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) | Self::ObjectPath(s) | Self::Signature(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::Uint32(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Self::Int32(v) => Some(*v),
            _ => None,
        }
    }
}

/// D-Bus message type codes.
pub(crate) const MSG_METHOD_CALL: u8 = 1;
pub(crate) const MSG_METHOD_RETURN: u8 = 2;
pub(crate) const MSG_ERROR: u8 = 3;
pub(crate) const MSG_SIGNAL: u8 = 4;

/// Header field codes.
pub(crate) const HDR_PATH: u8 = 1;
pub(crate) const HDR_INTERFACE: u8 = 2;
pub(crate) const HDR_MEMBER: u8 = 3;
pub(crate) const HDR_ERROR_NAME: u8 = 4;
pub(crate) const HDR_REPLY_SERIAL: u8 = 5;
pub(crate) const HDR_DESTINATION: u8 = 6;
pub(crate) const HDR_SENDER: u8 = 7;
pub(crate) const HDR_SIGNATURE: u8 = 8;

/// Decoded D-Bus message.
#[derive(Clone, Debug)]
pub(crate) struct Message {
    pub msg_type: u8,
    pub flags: u8,
    pub serial: u32,
    pub path: Option<String>,
    pub interface: Option<String>,
    pub member: Option<String>,
    pub error_name: Option<String>,
    pub reply_serial: Option<u32>,
    pub destination: Option<String>,
    pub sender: Option<String>,
    pub body: Vec<Value>,
}

impl Message {
    pub fn body_signature(&self) -> String {
        let mut s = String::new();
        for v in &self.body {
            s.push_str(&v.signature());
        }
        s
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut body = Encoder::new();
        for val in &self.body {
            body.write_value(val)?;
        }
        let body_bytes = body.buf;
        let sig = self.body_signature();

        let mut hdr_fields: Vec<(u8, Value)> = Vec::new();
        if let Some(p) = &self.path {
            hdr_fields.push((HDR_PATH, Value::ObjectPath(p.clone())));
        }
        if let Some(i) = &self.interface {
            hdr_fields.push((HDR_INTERFACE, Value::String(i.clone())));
        }
        if let Some(m) = &self.member {
            hdr_fields.push((HDR_MEMBER, Value::String(m.clone())));
        }
        if let Some(e) = &self.error_name {
            hdr_fields.push((HDR_ERROR_NAME, Value::String(e.clone())));
        }
        if let Some(r) = self.reply_serial {
            hdr_fields.push((HDR_REPLY_SERIAL, Value::Uint32(r)));
        }
        if let Some(d) = &self.destination {
            hdr_fields.push((HDR_DESTINATION, Value::String(d.clone())));
        }
        if let Some(s) = &self.sender {
            hdr_fields.push((HDR_SENDER, Value::String(s.clone())));
        }
        if !sig.is_empty() {
            hdr_fields.push((HDR_SIGNATURE, Value::Signature(sig)));
        }

        let mut enc = Encoder::new();
        enc.write_u8(b'l');
        enc.write_u8(self.msg_type);
        enc.write_u8(self.flags);
        enc.write_u8(1); // Protocol version 1.
        enc.write_u32(body_bytes.len() as u32);
        enc.write_u32(self.serial);

        let arr_items: Vec<Value> = hdr_fields
            .into_iter()
            .map(|(code, val)| {
                Value::Struct(vec![Value::Byte(code), Value::Variant(Box::new(val))])
            })
            .collect();
        enc.write_value(&Value::Array {
            elem_sig: "(yv)".into(),
            items: arr_items,
        })?;
        enc.align(8);
        enc.buf.extend_from_slice(&body_bytes);
        Ok(enc.buf)
    }

    pub fn decode(header_prefix: &[u8; 16], rest_header: &[u8], body_bytes: &[u8]) -> Result<Self> {
        if header_prefix[0] != b'l' {
            return Err(DesktopError::Protocol(
                "only little-endian D-Bus supported".into(),
            ));
        }
        let msg_type = header_prefix[1];
        let flags = header_prefix[2];
        let serial = u32::from_le_bytes([
            header_prefix[8],
            header_prefix[9],
            header_prefix[10],
            header_prefix[11],
        ]);
        let arr_len = u32::from_le_bytes([
            header_prefix[12],
            header_prefix[13],
            header_prefix[14],
            header_prefix[15],
        ]) as usize;

        if arr_len > rest_header.len() {
            return Err(DesktopError::Protocol(
                "truncated D-Bus header array".into(),
            ));
        }
        // Header array payload starts at offset 16, which is already 8-byte aligned.
        let mut hdec = Decoder::new(&rest_header[..arr_len]);
        let mut fields = Vec::new();
        while hdec.pos < arr_len {
            fields.push(hdec.read_value("(yv)")?);
        }

        let mut path = None;
        let mut interface = None;
        let mut member = None;
        let mut error_name = None;
        let mut reply_serial = None;
        let mut destination = None;
        let mut sender = None;
        let mut body_sig = String::new();

        for item in fields {
            if let Value::Struct(mut parts) = item
                && parts.len() == 2
            {
                let val = parts.pop();
                let code = parts.pop();
                if let (Some(Value::Byte(code)), Some(Value::Variant(inner))) = (code, val) {
                    match code {
                        HDR_PATH => path = inner.as_str().map(str::to_owned),
                        HDR_INTERFACE => interface = inner.as_str().map(str::to_owned),
                        HDR_MEMBER => member = inner.as_str().map(str::to_owned),
                        HDR_ERROR_NAME => error_name = inner.as_str().map(str::to_owned),
                        HDR_REPLY_SERIAL => reply_serial = inner.as_u32(),
                        HDR_DESTINATION => destination = inner.as_str().map(str::to_owned),
                        HDR_SENDER => sender = inner.as_str().map(str::to_owned),
                        HDR_SIGNATURE => {
                            if let Some(s) = inner.as_str() {
                                body_sig = s.to_owned();
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        let mut bdec = Decoder::new(body_bytes);
        let mut body = Vec::new();
        for sig in split_signatures(&body_sig)? {
            body.push(bdec.read_value(sig)?);
        }

        Ok(Self {
            msg_type,
            flags,
            serial,
            path,
            interface,
            member,
            error_name,
            reply_serial,
            destination,
            sender,
            body,
        })
    }
}

/// Returns the alignment of a single D-Bus complete type signature.
fn sig_align(sig: &str) -> usize {
    match sig.as_bytes().first().copied().unwrap_or(b'y') {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'b' | b'i' | b'u' | b's' | b'o' | b'a' | b'h' => 4,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 1,
    }
}

/// Splits a concatenated D-Bus signature string into complete single-type slices.
pub(crate) fn split_signatures(sig: &str) -> Result<Vec<&str>> {
    // The specification's limit, which also bounds the recursion below.
    if sig.len() > 255 {
        return Err(DesktopError::Protocol("D-Bus signature too long".into()));
    }
    let bytes = sig.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        i = next_complete_end(bytes, i)?;
        out.push(&sig[start..i]);
    }
    Ok(out)
}

fn next_complete_end(bytes: &[u8], mut i: usize) -> Result<usize> {
    let Some(&ch) = bytes.get(i) else {
        return Err(DesktopError::Protocol("unexpected end of signature".into()));
    };
    i += 1;
    match ch {
        b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b's' | b'o' | b'g'
        | b'v' | b'h' => Ok(i),
        b'a' => next_complete_end(bytes, i),
        b'(' => {
            while bytes.get(i).copied() != Some(b')') {
                i = next_complete_end(bytes, i)?;
            }
            Ok(i + 1)
        }
        b'{' => {
            i = next_complete_end(bytes, i)?;
            i = next_complete_end(bytes, i)?;
            if bytes.get(i).copied() != Some(b'}') {
                return Err(DesktopError::Protocol("unclosed dict signature".into()));
            }
            Ok(i + 1)
        }
        other => Err(DesktopError::Protocol(format!(
            "unsupported D-Bus signature byte: {}",
            other as char
        ))),
    }
}

pub(crate) struct Encoder {
    pub buf: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn align(&mut self, boundary: usize) {
        let rem = self.buf.len() % boundary;
        if rem != 0 {
            self.buf.resize(self.buf.len() + (boundary - rem), 0);
        }
    }

    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn write_u32(&mut self, v: u32) {
        self.align(4);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_value(&mut self, value: &Value) -> Result<()> {
        match value {
            Value::Byte(v) => self.write_u8(*v),
            Value::Bool(v) => self.write_u32(u32::from(*v)),
            Value::Int16(v) => {
                self.align(2);
                self.buf.extend_from_slice(&v.to_le_bytes());
            }
            Value::Uint16(v) => {
                self.align(2);
                self.buf.extend_from_slice(&v.to_le_bytes());
            }
            Value::Int32(v) => {
                self.align(4);
                self.buf.extend_from_slice(&v.to_le_bytes());
            }
            Value::Uint32(v) => self.write_u32(*v),
            Value::Int64(v) => {
                self.align(8);
                self.buf.extend_from_slice(&v.to_le_bytes());
            }
            Value::Uint64(v) => {
                self.align(8);
                self.buf.extend_from_slice(&v.to_le_bytes());
            }
            Value::Double(v) => {
                self.align(8);
                self.buf.extend_from_slice(&v.to_le_bytes());
            }
            Value::String(s) | Value::ObjectPath(s) => {
                // A D-Bus string cannot hold NUL: the bus disconnects the whole
                // client for one. Text shown to the user may come from anywhere.
                let clean;
                let s: &str = if s.contains('\0') {
                    clean = s.replace('\0', "");
                    &clean
                } else {
                    s
                };
                self.write_u32(s.len() as u32);
                self.buf.extend_from_slice(s.as_bytes());
                self.buf.push(0);
            }
            Value::Signature(s) => {
                if s.len() > 255 {
                    return Err(DesktopError::Protocol(
                        "signature longer than 255 bytes".into(),
                    ));
                }
                self.write_u8(s.len() as u8);
                self.buf.extend_from_slice(s.as_bytes());
                self.buf.push(0);
            }
            Value::Struct(fields) => {
                self.align(8);
                for f in fields {
                    self.write_value(f)?;
                }
            }
            Value::Array { elem_sig, items } => {
                self.align(4);
                let len_pos = self.buf.len();
                self.buf.extend_from_slice(&0u32.to_le_bytes());
                self.align(sig_align(elem_sig));
                let start = self.buf.len();
                for item in items {
                    self.write_value(item)?;
                }
                let byte_len = (self.buf.len() - start) as u32;
                self.buf[len_pos..len_pos + 4].copy_from_slice(&byte_len.to_le_bytes());
            }
            Value::Dict { entries, .. } => {
                self.align(4);
                let len_pos = self.buf.len();
                self.buf.extend_from_slice(&0u32.to_le_bytes());
                self.align(8);
                let start = self.buf.len();
                for (k, v) in entries {
                    self.align(8);
                    self.write_value(k)?;
                    self.write_value(v)?;
                }
                let byte_len = (self.buf.len() - start) as u32;
                self.buf[len_pos..len_pos + 4].copy_from_slice(&byte_len.to_le_bytes());
            }
            Value::Variant(inner) => {
                let sig = inner.signature();
                self.write_value(&Value::Signature(sig))?;
                self.write_value(inner)?;
            }
        }
        Ok(())
    }
}

pub(crate) struct Decoder<'a> {
    buf: &'a [u8],
    pos: usize,
    depth: u8,
}

/// Containers inside containers, as the specification allows them.
const MAX_DEPTH: u8 = 64;

impl<'a> Decoder<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            depth: 0,
        }
    }

    fn align(&mut self, boundary: usize) -> Result<()> {
        let rem = self.pos % boundary;
        if rem != 0 {
            let next = self.pos + (boundary - rem);
            if next > self.buf.len() {
                return Err(DesktopError::Protocol(
                    "truncated D-Bus alignment padding".into(),
                ));
            }
            self.pos = next;
        }
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| DesktopError::Protocol("D-Bus length overflow".into()))?;
        let slice = self
            .buf
            .get(self.pos..end)
            .ok_or_else(|| DesktopError::Protocol("truncated D-Bus message".into()))?;
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32> {
        self.align(4)?;
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_array_of_sig(&mut self, elem_sig: &str) -> Result<Vec<Value>> {
        let byte_len = self.read_u32()? as usize;
        self.align(sig_align(elem_sig))?;
        let end = self
            .pos
            .checked_add(byte_len)
            .ok_or_else(|| DesktopError::Protocol("D-Bus array overflow".into()))?;
        if end > self.buf.len() {
            return Err(DesktopError::Protocol("truncated D-Bus array".into()));
        }
        let mut items = Vec::new();
        while self.pos < end {
            items.push(self.read_value(elem_sig)?);
        }
        Ok(items)
    }

    pub fn read_value(&mut self, sig: &str) -> Result<Value> {
        // Each variant may hold another: without a limit the stack runs out.
        if self.depth == MAX_DEPTH {
            return Err(DesktopError::Protocol("D-Bus value nested too deep".into()));
        }
        self.depth += 1;
        let value = self.read_one(sig);
        self.depth -= 1;
        value
    }

    fn read_one(&mut self, sig: &str) -> Result<Value> {
        let first = sig.as_bytes().first().copied().unwrap_or(0);
        match first {
            b'y' => Ok(Value::Byte(self.read_u8()?)),
            b'b' => Ok(Value::Bool(self.read_u32()? != 0)),
            b'n' => {
                self.align(2)?;
                let b = self.take(2)?;
                Ok(Value::Int16(i16::from_le_bytes([b[0], b[1]])))
            }
            b'q' => {
                self.align(2)?;
                let b = self.take(2)?;
                Ok(Value::Uint16(u16::from_le_bytes([b[0], b[1]])))
            }
            b'i' => {
                self.align(4)?;
                let b = self.take(4)?;
                Ok(Value::Int32(i32::from_le_bytes([b[0], b[1], b[2], b[3]])))
            }
            b'u' | b'h' => Ok(Value::Uint32(self.read_u32()?)),
            b'x' => {
                self.align(8)?;
                let b = self.take(8)?;
                Ok(Value::Int64(i64::from_le_bytes([
                    b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
                ])))
            }
            b't' => {
                self.align(8)?;
                let b = self.take(8)?;
                Ok(Value::Uint64(u64::from_le_bytes([
                    b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
                ])))
            }
            b'd' => {
                self.align(8)?;
                let b = self.take(8)?;
                Ok(Value::Double(f64::from_le_bytes([
                    b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
                ])))
            }
            b's' | b'o' => {
                let len = self.read_u32()? as usize;
                let bytes = self.take(len)?;
                let _nul = self.read_u8()?;
                let s = std::str::from_utf8(bytes)
                    .map_err(|e| DesktopError::Protocol(format!("invalid UTF-8 string: {e}")))?
                    .to_owned();
                if first == b's' {
                    Ok(Value::String(s))
                } else {
                    Ok(Value::ObjectPath(s))
                }
            }
            b'g' => {
                let len = self.read_u8()? as usize;
                let bytes = self.take(len)?;
                let _nul = self.read_u8()?;
                let s = std::str::from_utf8(bytes)
                    .map_err(|e| DesktopError::Protocol(format!("invalid UTF-8 sig: {e}")))?
                    .to_owned();
                Ok(Value::Signature(s))
            }
            b'(' => {
                self.align(8)?;
                let inner = sig
                    .strip_prefix('(')
                    .and_then(|s| s.strip_suffix(')'))
                    .ok_or_else(|| DesktopError::Protocol("invalid struct signature".into()))?;
                let parts = split_signatures(inner)?;
                // An empty struct takes no bytes, so an array of them would
                // never reach its end.
                if parts.is_empty() {
                    return Err(DesktopError::Protocol("empty struct".into()));
                }
                let mut fields = Vec::new();
                for part in parts {
                    fields.push(self.read_value(part)?);
                }
                Ok(Value::Struct(fields))
            }
            b'a' => {
                let elem_sig = &sig[1..];
                if let Some(inner) = elem_sig.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                    let parts = split_signatures(inner)?;
                    if parts.len() != 2 {
                        return Err(DesktopError::Protocol(
                            "invalid dict entry signature".into(),
                        ));
                    }
                    let byte_len = self.read_u32()? as usize;
                    self.align(8)?;
                    let end = self
                        .pos
                        .checked_add(byte_len)
                        .ok_or_else(|| DesktopError::Protocol("D-Bus dict overflow".into()))?;
                    if end > self.buf.len() {
                        return Err(DesktopError::Protocol("truncated D-Bus dict".into()));
                    }
                    let mut entries = Vec::new();
                    while self.pos < end {
                        self.align(8)?;
                        let k = self.read_value(parts[0])?;
                        let v = self.read_value(parts[1])?;
                        entries.push((k, v));
                    }
                    Ok(Value::Dict {
                        key_sig: parts[0].to_owned(),
                        val_sig: parts[1].to_owned(),
                        entries,
                    })
                } else {
                    let items = self.read_array_of_sig(elem_sig)?;
                    Ok(Value::Array {
                        elem_sig: elem_sig.to_owned(),
                        items,
                    })
                }
            }
            b'v' => {
                let inner_sig = match self.read_value("g")? {
                    Value::Signature(s) => s,
                    _ => return Err(DesktopError::Protocol("expected variant signature".into())),
                };
                Ok(Value::Variant(Box::new(self.read_value(&inner_sig)?)))
            }
            _ => Err(DesktopError::Protocol(format!(
                "unsupported D-Bus type signature: {sig}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests;
