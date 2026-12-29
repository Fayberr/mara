//! Zero-dependency, zero-thread watcher for Linux `org.a11y.Status` on the
//! D-Bus session bus.
//!
//! Avoids starting `accesskit_unix` (which spawns `zbus` and `async-io` threads
//! and uses ~3 MiB RSS) until the session bus reports `IsEnabled` or
//! `ScreenReaderEnabled` as `true`. After the initial blocking check, the socket
//! stays non-blocking and is drained only on incoming UI events (zero extra
//! threads, zero idle wakeups).

use crate::dbus::{
    MSG_METHOD_RETURN, MSG_SIGNAL, align4, align8, connect_session_bus, encode_call,
    parse_header_fields, read_str_at, read_u32, sasl_auth,
};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

const SERIAL_HELLO: u32 = 1;
const SERIAL_GET_ALL: u32 = 2;
const SERIAL_ADD_MATCH: u32 = 3;

const A11Y_MATCH_RULE: &str = "type='signal',interface='org.freedesktop.DBus.Properties',\
member='PropertiesChanged',path='/org/a11y/bus',arg0='org.a11y.Status'";

/// Lightweight non-blocking listener for `org.a11y.Status` changes.
pub(crate) struct StatusWatcher {
    stream: Option<UnixStream>,
    buf: Vec<u8>,
    enabled: bool,
}

impl StatusWatcher {
    /// Connects to the session bus, queries `org.a11y.Status`, subscribes to
    /// `PropertiesChanged`, and switches the socket to non-blocking mode.
    ///
    /// Returns immediately with `enabled = false` if `NO_AT_BRIDGE=1` or if no
    /// session bus is available.
    pub(crate) fn connect() -> Self {
        if std::env::var_os("NO_AT_BRIDGE").is_some_and(|v| v == "1") {
            return Self::disabled();
        }
        let Ok(mut stream) = connect_session_bus() else {
            return Self::disabled();
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(40)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(40)));
        if sasl_auth(&mut stream).is_err() {
            return Self::disabled();
        }

        let hello = encode_call(
            SERIAL_HELLO,
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "org.freedesktop.DBus",
            "Hello",
            &[],
        );
        let get_all = encode_call(
            SERIAL_GET_ALL,
            "/org/a11y/bus",
            "org.a11y.Bus",
            "org.freedesktop.DBus.Properties",
            "GetAll",
            &["org.a11y.Status"],
        );
        let add_match = encode_call(
            SERIAL_ADD_MATCH,
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "org.freedesktop.DBus",
            "AddMatch",
            &[A11Y_MATCH_RULE],
        );
        if stream.write_all(&hello).is_err()
            || stream.write_all(&get_all).is_err()
            || stream.write_all(&add_match).is_err()
            || stream.flush().is_err()
        {
            return Self::disabled();
        }

        let mut watcher = Self {
            stream: Some(stream),
            buf: Vec::new(),
            enabled: false,
        };
        // Read the initial replies synchronously within the short timeout.
        watcher.drain_initial();
        if watcher.enabled {
            watcher.close();
        } else if let Some(s) = &watcher.stream {
            if s.set_nonblocking(true).is_err() {
                watcher.close();
            } else {
                watcher.buf.shrink_to_fit();
            }
        }
        watcher
    }

    fn disabled() -> Self {
        Self {
            stream: None,
            buf: Vec::new(),
            enabled: false,
        }
    }

    fn close(&mut self) {
        self.stream = None;
        self.buf = Vec::new();
    }

    /// Returns `true` once `IsEnabled` or `ScreenReaderEnabled` is reported true.
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Drains any pending D-Bus messages without blocking and returns `true` if
    /// an assistive tool is now enabled.
    pub(crate) fn poll_enabled(&mut self) -> bool {
        if self.enabled {
            return true;
        }
        let Some(mut stream) = self.stream.take() else {
            return false;
        };
        let mut chunk = [0u8; 512];
        let mut closed = false;
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => {
                    closed = true;
                    break;
                }
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    self.parse_messages();
                    if self.enabled {
                        closed = true;
                        break;
                    }
                    // Guard against runaway memory if the bus floods unrelated traffic.
                    if self.buf.len() > 16 * 1024 {
                        self.buf.clear();
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => {
                    closed = true;
                    break;
                }
            }
        }
        if closed {
            self.buf = Vec::new();
        } else {
            self.stream = Some(stream);
            if self.buf.is_empty() && self.buf.capacity() > 0 {
                self.buf = Vec::new();
            }
        }
        self.enabled
    }

    fn drain_initial(&mut self) {
        let Some(mut stream) = self.stream.take() else {
            return;
        };
        let mut chunk = [0u8; 512];
        let mut got_get_all = false;
        let mut got_match = false;
        let mut closed = false;
        while !(got_get_all && got_match) && !self.enabled {
            match stream.read(&mut chunk) {
                Ok(0) => {
                    closed = true;
                    break;
                }
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    let replies = self.parse_messages();
                    got_get_all |= replies.0;
                    got_match |= replies.1;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    break;
                }
                Err(_) => {
                    closed = true;
                    break;
                }
            }
        }
        if !closed && !self.enabled {
            self.stream = Some(stream);
        }
    }

    fn parse_messages(&mut self) -> (bool, bool) {
        let mut got_get_all = false;
        let mut got_match = false;
        loop {
            if self.buf.len() < 16 {
                break;
            }
            let le = match self.buf[0] {
                b'l' => true,
                b'B' => false,
                _ => {
                    self.buf.clear();
                    break;
                }
            };
            let body_len = read_u32(&self.buf[4..8], le) as usize;
            let fields_len = read_u32(&self.buf[12..16], le) as usize;
            let header_end = align8(16 + fields_len);
            let total = header_end.saturating_add(body_len);
            if self.buf.len() < total {
                break;
            }
            let msg = self.buf[..total].to_vec();
            self.buf.drain(..total);

            let (reply_serial, member) = parse_header_fields(&msg[16..16 + fields_len], le);
            let msg_type = msg[1];
            let body = &msg[header_end..total];
            if msg_type == MSG_METHOD_RETURN {
                if reply_serial == Some(SERIAL_GET_ALL) {
                    got_get_all = true;
                    if dict_has_enabled_true(body, 0, le) {
                        self.enabled = true;
                    }
                } else if reply_serial == Some(SERIAL_ADD_MATCH) {
                    got_match = true;
                }
            } else if msg_type == 3 && reply_serial == Some(SERIAL_GET_ALL) {
                got_get_all = true;
            } else if msg_type == 3 && reply_serial == Some(SERIAL_ADD_MATCH) {
                got_match = true;
            } else if msg_type == MSG_SIGNAL
                && member.as_deref() == Some("PropertiesChanged")
                && let Some((iface, after)) = read_str_at(body, 0, le)
                && iface == "org.a11y.Status"
                && dict_has_enabled_true(body, after, le)
            {
                self.enabled = true;
            }
        }
        (got_get_all, got_match)
    }
}

/// Scans a D-Bus `a{sv}` dictionary starting at `start` (relative to the 8-byte
/// aligned start of `body`) for `IsEnabled` or `ScreenReaderEnabled` == `true`.
fn dict_has_enabled_true(body: &[u8], start: usize, le: bool) -> bool {
    let arr_pos = align4(start);
    if arr_pos + 4 > body.len() {
        return false;
    }
    let arr_len = read_u32(&body[arr_pos..arr_pos + 4], le) as usize;
    let mut pos = align8(arr_pos + 4);
    let end = pos.saturating_add(arr_len).min(body.len());
    while pos < end {
        pos = align8(pos);
        if pos >= end {
            break;
        }
        let Some((key, after_key)) = read_str_at(body, pos, le) else {
            break;
        };
        if after_key >= end {
            break;
        }
        let sig_len = body[after_key] as usize;
        let sig_start = after_key + 1;
        let sig_end = sig_start + sig_len;
        if sig_end + 1 > end {
            break;
        }
        let sig = &body[sig_start..sig_end];
        let val_pos = sig_end + 1;
        match sig {
            b"b" => {
                let vp = align4(val_pos);
                if vp + 4 > end {
                    break;
                }
                let v = read_u32(&body[vp..vp + 4], le) != 0;
                if v && (key == "IsEnabled" || key == "ScreenReaderEnabled") {
                    return true;
                }
                pos = vp + 4;
            }
            b"s" | b"o" => {
                let Some((_, next)) = read_str_at(body, val_pos, le) else {
                    break;
                };
                pos = next;
            }
            b"u" | b"i" => pos = align4(val_pos) + 4,
            b"y" => pos = val_pos + 1,
            _ => break,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::{MSG_METHOD_CALL, pad};

    #[test]
    fn encodes_get_all_and_decodes_a11y_status_dict() {
        let call = encode_call(
            SERIAL_GET_ALL,
            "/org/a11y/bus",
            "org.a11y.Bus",
            "org.freedesktop.DBus.Properties",
            "GetAll",
            &["org.a11y.Status"],
        );
        assert_eq!(call[0], b'l');
        assert_eq!(call[1], MSG_METHOD_CALL);
        let fields_len = read_u32(&call[12..16], true) as usize;
        let (_, member) = parse_header_fields(&call[16..16 + fields_len], true);
        assert_eq!(member.as_deref(), Some("GetAll"));

        // Build a minimal little-endian `a{sv}` with IsEnabled = false, ScreenReaderEnabled = true.
        let mut entries = Vec::new();
        for (k, v) in [("IsEnabled", 0u32), ("ScreenReaderEnabled", 1u32)] {
            pad(&mut entries, 8);
            entries.extend_from_slice(&(k.len() as u32).to_le_bytes());
            entries.extend_from_slice(k.as_bytes());
            entries.push(0);
            entries.push(1);
            entries.push(b'b');
            entries.push(0);
            pad(&mut entries, 4);
            entries.extend_from_slice(&v.to_le_bytes());
        }
        let mut dict = Vec::new();
        dict.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        pad(&mut dict, 8);
        dict.extend_from_slice(&entries);
        assert!(dict_has_enabled_true(&dict, 0, true));

        // Simulate a real `PropertiesChanged` body: `"org.a11y.Status"` ends at byte 20
        // (4-byte aligned, NOT 8-byte aligned), so `arr_len` sits at 20 and element 0 at 24.
        let mut body = Vec::new();
        let iface = "org.a11y.Status";
        body.extend_from_slice(&(iface.len() as u32).to_le_bytes());
        body.extend_from_slice(iface.as_bytes());
        body.push(0);
        assert_eq!(body.len(), 20);
        body.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        assert_eq!(body.len(), 24);
        body.extend_from_slice(&entries);
        assert!(dict_has_enabled_true(&body, 20, true));
    }
}
