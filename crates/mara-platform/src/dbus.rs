//! The little of the D-Bus wire protocol the platform layer speaks itself, so
//! that asking the session bus a question needs no library.

use mara_types::Color;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};

pub(crate) const MSG_METHOD_CALL: u8 = 1;
pub(crate) const MSG_METHOD_RETURN: u8 = 2;
pub(crate) const MSG_ERROR: u8 = 3;
pub(crate) const MSG_SIGNAL: u8 = 4;

pub(crate) const HDR_PATH: u8 = 1;
pub(crate) const HDR_INTERFACE: u8 = 2;
pub(crate) const HDR_MEMBER: u8 = 3;
pub(crate) const HDR_REPLY_SERIAL: u8 = 5;
pub(crate) const HDR_DESTINATION: u8 = 6;
pub(crate) const HDR_SIGNATURE: u8 = 8;

pub(crate) fn connect_session_bus() -> std::io::Result<UnixStream> {
    if let Ok(raw) = std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        for entry in raw.split(';') {
            let Some(params) = entry.trim().strip_prefix("unix:") else {
                continue;
            };
            for pair in params.split(',') {
                if let Some(path) = pair.strip_prefix("path=")
                    && let Ok(addr) = SocketAddr::from_pathname(path)
                    && let Ok(stream) = UnixStream::connect_addr(&addr)
                {
                    return Ok(stream);
                }
                if let Some(abs) = pair.strip_prefix("abstract=")
                    && let Ok(addr) = SocketAddr::from_abstract_name(abs.as_bytes())
                    && let Ok(stream) = UnixStream::connect_addr(&addr)
                {
                    return Ok(stream);
                }
            }
        }
    }
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        let path = std::path::PathBuf::from(runtime).join("bus");
        if let Ok(stream) = UnixStream::connect(path) {
            return Ok(stream);
        }
    }
    Err(std::io::Error::new(
        ErrorKind::NotFound,
        "no D-Bus session bus",
    ))
}

fn current_uid_hex() -> String {
    let uid = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Uid:"))
                .and_then(|rest| rest.split_whitespace().next())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "1000".into());
    uid.bytes().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn sasl_auth(stream: &mut UnixStream) -> std::io::Result<()> {
    stream.write_all(b"\0")?;
    let cmd = format!("AUTH EXTERNAL {}\r\n", current_uid_hex());
    stream.write_all(cmd.as_bytes())?;
    stream.flush()?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    if !line.starts_with("OK ") {
        return Err(std::io::Error::new(
            ErrorKind::PermissionDenied,
            "D-Bus EXTERNAL auth rejected",
        ));
    }
    stream.write_all(b"BEGIN\r\n")?;
    stream.flush()
}

pub(crate) fn align8(n: usize) -> usize {
    (n + 7) & !7
}

pub(crate) fn align4(n: usize) -> usize {
    (n + 3) & !3
}

pub(crate) fn pad(buf: &mut Vec<u8>, align: usize) {
    let rem = buf.len() % align;
    if rem != 0 {
        buf.resize(buf.len() + (align - rem), 0);
    }
}

fn push_header_str(fields: &mut Vec<u8>, code: u8, sig: u8, val: &str) {
    pad(fields, 8);
    fields.push(code);
    fields.push(1);
    fields.push(sig);
    fields.push(0);
    if sig == b'g' {
        fields.push(val.len() as u8);
        fields.extend_from_slice(val.as_bytes());
        fields.push(0);
    } else {
        pad(fields, 4);
        fields.extend_from_slice(&(val.len() as u32).to_le_bytes());
        fields.extend_from_slice(val.as_bytes());
        fields.push(0);
    }
}

/// A method call whose arguments are all strings.
pub(crate) fn encode_call(
    serial: u32,
    path: &str,
    dest: &str,
    iface: &str,
    member: &str,
    args: &[&str],
) -> Vec<u8> {
    let mut body = Vec::new();
    for s in args {
        push_str(&mut body, s);
    }
    let signature = "s".repeat(args.len());
    encode_call_with(serial, path, dest, iface, member, (&signature, &body))
}

/// A method call with arguments of any kind: their signature and the finished body.
pub(crate) fn encode_call_with(
    serial: u32,
    path: &str,
    dest: &str,
    iface: &str,
    member: &str,
    (signature, body): (&str, &[u8]),
) -> Vec<u8> {
    let mut fields = Vec::new();
    push_header_str(&mut fields, HDR_PATH, b'o', path);
    push_header_str(&mut fields, HDR_DESTINATION, b's', dest);
    push_header_str(&mut fields, HDR_INTERFACE, b's', iface);
    push_header_str(&mut fields, HDR_MEMBER, b's', member);
    if !signature.is_empty() {
        push_header_str(&mut fields, HDR_SIGNATURE, b'g', signature);
    }

    let mut msg = Vec::with_capacity(16 + fields.len() + 8 + body.len());
    msg.extend_from_slice(&[b'l', MSG_METHOD_CALL, 0, 1]);
    msg.extend_from_slice(&(body.len() as u32).to_le_bytes());
    msg.extend_from_slice(&serial.to_le_bytes());
    msg.extend_from_slice(&(fields.len() as u32).to_le_bytes());
    msg.extend_from_slice(&fields);
    pad(&mut msg, 8);
    msg.extend_from_slice(body);
    msg
}

pub(crate) fn read_u32(bytes: &[u8], le: bool) -> u32 {
    let arr = [bytes[0], bytes[1], bytes[2], bytes[3]];
    if le {
        u32::from_le_bytes(arr)
    } else {
        u32::from_be_bytes(arr)
    }
}

pub(crate) fn read_str_at(buf: &[u8], pos: usize, le: bool) -> Option<(&str, usize)> {
    let pos = align4(pos);
    let len = read_u32(buf.get(pos..pos + 4)?, le) as usize;
    let start = pos + 4;
    let end = start.checked_add(len)?;
    let s = std::str::from_utf8(buf.get(start..end)?).ok()?;
    Some((s, end + 1))
}

pub(crate) fn parse_header_fields(fields: &[u8], le: bool) -> (Option<u32>, Option<String>) {
    let mut reply_serial = None;
    let mut member = None;
    let mut pos = 0usize;
    while pos < fields.len() {
        pos = align8(pos);
        if pos + 4 > fields.len() {
            break;
        }
        let code = fields[pos];
        let sig_len = fields[pos + 1] as usize;
        let sig_start = pos + 2;
        let sig_end = sig_start + sig_len;
        if sig_end + 1 > fields.len() {
            break;
        }
        let sig = &fields[sig_start..sig_end];
        pos = sig_end + 1;
        match (code, sig) {
            (HDR_REPLY_SERIAL, b"u") => {
                pos = align4(pos);
                if pos + 4 > fields.len() {
                    break;
                }
                reply_serial = Some(read_u32(&fields[pos..pos + 4], le));
                pos += 4;
            }
            (HDR_MEMBER, b"s") => {
                let Some((s, next)) = read_str_at(fields, pos, le) else {
                    break;
                };
                member = Some(s.to_owned());
                pos = next;
            }
            (_, b"s") | (_, b"o") => {
                let Some((_, next)) = read_str_at(fields, pos, le) else {
                    break;
                };
                pos = next;
            }
            (_, b"g") => {
                if pos >= fields.len() {
                    break;
                }
                let len = fields[pos] as usize;
                pos += 1 + len + 1;
            }
            _ => break,
        }
    }
    (reply_serial, member)
}

/// Removes the first whole message. `None` for bytes that are no message.
pub(crate) fn take_message(buf: &mut Vec<u8>) -> Option<Option<Vec<u8>>> {
    if buf.len() < 16 {
        return Some(None);
    }
    let le = match buf[0] {
        b'l' => true,
        b'B' => false,
        _ => return None,
    };
    let body = read_u32(&buf[4..8], le) as usize;
    let fields = read_u32(&buf[12..16], le) as usize;
    // Nothing that is asked for here is large.
    if body > 64 * 1024 || fields > 64 * 1024 {
        return None;
    }
    let total = align8(16 + fields) + body;
    if buf.len() < total {
        return Some(None);
    }
    Some(Some(buf.drain(..total).collect()))
}

#[derive(Clone, Copy)]
pub(crate) enum Value {
    Number(u32),
    Real(f64),
    Three([f64; 3]),
}

/// The value inside a variant, or inside a variant inside a variant.
pub(crate) fn variant(body: &[u8], pos: usize, le: bool) -> Option<Value> {
    let len = usize::from(*body.get(pos)?);
    let signature = body.get(pos + 1..pos + 1 + len)?;
    let value = pos + 2 + len;
    let real = |i: usize| {
        let at = align8(value) + 8 * i;
        let bytes = body.get(at..at + 8)?.try_into().ok()?;
        Some(if le {
            f64::from_le_bytes(bytes)
        } else {
            f64::from_be_bytes(bytes)
        })
    };
    match signature {
        b"v" => variant(body, value, le),
        b"u" => {
            let at = align4(value);
            Some(Value::Number(read_u32(body.get(at..at + 4)?, le)))
        }
        b"d" => real(0).map(Value::Real),
        b"(ddd)" => Some(Value::Three([real(0)?, real(1)?, real(2)?])),
        _ => None,
    }
}

/// Red, green and blue from 0 to 1. A part outside says that there is no color.
pub(crate) fn color_of(rgb: [f64; 3]) -> Option<Color> {
    rgb.iter().all(|part| (0.0..=1.0).contains(part)).then(|| {
        let [r, g, b] = rgb.map(|part| part as f32);
        Color::new(r, g, b, 1.0)
    })
}

/// A text as the body of a message holds it.
pub(crate) fn push_str(body: &mut Vec<u8>, text: &str) {
    pad(body, 4);
    body.extend_from_slice(&(text.len() as u32).to_le_bytes());
    body.extend_from_slice(text.as_bytes());
    body.push(0);
}

/// The object a message comes from.
pub(crate) fn path_of(message: &[u8]) -> Option<&str> {
    let le = *message.first()? == b'l';
    let len = read_u32(message.get(12..16)?, le) as usize;
    let fields = message.get(16..16 + len)?;
    let mut pos = 0;
    loop {
        pos = align8(pos);
        let code = *fields.get(pos)?;
        let kind = fields.get(pos + 1..pos + 4)?;
        pos += 4;
        match kind {
            [1, b's' | b'o', 0] => {
                let (text, next) = read_str_at(fields, pos, le)?;
                if code == HDR_PATH {
                    return Some(text);
                }
                pos = next;
            }
            [1, b'u', 0] => pos = align4(pos) + 4,
            [1, b'g', 0] => pos += usize::from(*fields.get(pos)?) + 2,
            _ => return None,
        }
    }
}
