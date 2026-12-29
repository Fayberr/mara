//! The system's appearance settings while the app runs: what changed, told to
//! every window.

use mara_types::{ColorScheme, WindowEvent};

/// The settings as they can be read directly, without asking a service.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Readable {
    pub color_scheme: Option<ColorScheme>,
    pub reduced_motion: bool,
    pub high_contrast: bool,
}

impl Readable {
    pub fn now() -> Self {
        Self {
            color_scheme: crate::system::system_color_scheme(),
            reduced_motion: crate::system::prefers_reduced_motion(),
            high_contrast: crate::system::prefers_high_contrast(),
        }
    }

    /// What to tell windows that know `self`, now that `new` holds.
    pub fn changes(self, new: Self) -> Vec<WindowEvent> {
        let mut events = Vec::new();
        if let Some(scheme) = new.color_scheme
            && self.color_scheme != Some(scheme)
        {
            events.push(WindowEvent::ColorSchemeChanged(scheme));
        }
        if self.reduced_motion != new.reduced_motion {
            events.push(WindowEvent::ReducedMotionChanged(new.reduced_motion));
        }
        if self.high_contrast != new.high_contrast {
            events.push(WindowEvent::HighContrastChanged(new.high_contrast));
        }
        events
    }
}

/// What the XDG desktop portal says, on a thread that sleeps until it says more.
#[cfg(target_os = "linux")]
pub(crate) mod portal {
    use crate::dbus::{
        MSG_METHOD_RETURN, MSG_SIGNAL, align4, align8, connect_session_bus, encode_call,
        parse_header_fields, read_str_at, read_u32, sasl_auth,
    };
    use mara_types::{ColorScheme, WindowEvent};
    use std::io::{Read, Write};

    const APPEARANCE: &str = "org.freedesktop.appearance";
    const KEYS: [&str; 3] = ["color-scheme", "contrast", "reduced-motion"];
    const SERIAL_HELLO: u32 = 1;
    const SERIAL_MATCH: u32 = 2;
    /// The reply to the read of `KEYS[i]` answers serial `FIRST_READ + i`.
    const FIRST_READ: u32 = 10;
    const RULE: &str = "type='signal',interface='org.freedesktop.portal.Settings',\
                        member='SettingChanged',path='/org/freedesktop/portal/desktop'";

    /// Calls `send` with what the portal reports, now and on every change.
    /// Does nothing where there is no session bus or no portal.
    pub(crate) fn watch(send: impl Fn(WindowEvent) + Send + 'static) {
        let spawned = std::thread::Builder::new()
            .name("mara-settings".into())
            .stack_size(128 * 1024)
            .spawn(move || run(send));
        if let Err(error) = spawned {
            eprintln!("mara: system settings are not followed: {error}");
        }
    }

    fn run(send: impl Fn(WindowEvent)) -> Option<()> {
        let mut stream = connect_session_bus().ok()?;
        sasl_auth(&mut stream).ok()?;
        let bus = "org.freedesktop.DBus";
        let mut calls = encode_call(
            SERIAL_HELLO,
            "/org/freedesktop/DBus",
            bus,
            bus,
            "Hello",
            &[],
        );
        calls.extend(encode_call(
            SERIAL_MATCH,
            "/org/freedesktop/DBus",
            bus,
            bus,
            "AddMatch",
            &[RULE],
        ));
        for (i, key) in KEYS.iter().enumerate() {
            calls.extend(encode_call(
                FIRST_READ + i as u32,
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Desktop",
                "org.freedesktop.portal.Settings",
                "Read",
                &[APPEARANCE, key],
            ));
        }
        stream.write_all(&calls).ok()?;

        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let read = stream.read(&mut chunk).ok().filter(|&n| n > 0)?;
            buf.extend_from_slice(&chunk[..read]);
            while let Some(message) = take_message(&mut buf)? {
                if let Some(event) = understand(&message) {
                    send(event);
                }
            }
        }
    }

    /// Removes the first whole message. `None` for bytes that are no message.
    fn take_message(buf: &mut Vec<u8>) -> Option<Option<Vec<u8>>> {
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
        // Nothing about settings is large.
        if body > 64 * 1024 || fields > 64 * 1024 {
            return None;
        }
        let total = align8(16 + fields) + body;
        if buf.len() < total {
            return Some(None);
        }
        Some(Some(buf.drain(..total).collect()))
    }

    /// The setting a message carries, if it carries one.
    pub(super) fn understand(message: &[u8]) -> Option<WindowEvent> {
        let le = *message.first()? == b'l';
        let fields = read_u32(message.get(12..16)?, le) as usize;
        let (reply, member) = parse_header_fields(message.get(16..16 + fields)?, le);
        let body = message.get(align8(16 + fields)..)?;
        match *message.get(1)? {
            MSG_METHOD_RETURN => {
                let key = KEYS.get(reply?.checked_sub(FIRST_READ)? as usize)?;
                setting(key, variant(body, 0, le)?)
            }
            MSG_SIGNAL if member.as_deref() == Some("SettingChanged") => {
                let (namespace, after) = read_str_at(body, 0, le)?;
                let (key, after) = read_str_at(body, after, le)?;
                (namespace == APPEARANCE).then_some(())?;
                setting(key, variant(body, after, le)?)
            }
            _ => None,
        }
    }

    /// The number inside a variant, or inside a variant inside a variant.
    fn variant(body: &[u8], pos: usize, le: bool) -> Option<u32> {
        let len = usize::from(*body.get(pos)?);
        let signature = body.get(pos + 1..pos + 1 + len)?;
        let value = pos + 2 + len;
        match signature {
            b"v" => variant(body, value, le),
            b"u" => {
                let at = align4(value);
                Some(read_u32(body.get(at..at + 4)?, le))
            }
            _ => None,
        }
    }

    fn setting(key: &str, value: u32) -> Option<WindowEvent> {
        match key {
            "color-scheme" => match value {
                1 => Some(WindowEvent::ColorSchemeChanged(ColorScheme::Dark)),
                2 => Some(WindowEvent::ColorSchemeChanged(ColorScheme::Light)),
                _ => None,
            },
            "contrast" => Some(WindowEvent::HighContrastChanged(value == 1)),
            "reduced-motion" => Some(WindowEvent::ReducedMotionChanged(value == 1)),
            _ => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::dbus::pad;

        /// A message with one header field: a member name or the serial answered.
        fn message(kind: u8, field: u8, value: &[u8], body: &[u8]) -> Vec<u8> {
            let mut fields = vec![field, 1, if field == 5 { b'u' } else { b's' }, 0];
            fields.extend_from_slice(value);
            let mut out = vec![b'l', kind, 0, 1];
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&7u32.to_le_bytes());
            out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
            out.extend(fields);
            pad(&mut out, 8);
            out.extend_from_slice(body);
            out
        }

        fn string(out: &mut Vec<u8>, s: &str) {
            pad(out, 4);
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }

        fn variant_of(out: &mut Vec<u8>, nested: bool, value: u32) {
            if nested {
                out.extend_from_slice(&[1, b'v', 0]);
            }
            out.extend_from_slice(&[1, b'u', 0]);
            pad(out, 4);
            out.extend_from_slice(&value.to_le_bytes());
        }

        #[test]
        fn a_change_signal_and_a_read_reply_are_understood() {
            let mut body = Vec::new();
            string(&mut body, APPEARANCE);
            string(&mut body, "contrast");
            variant_of(&mut body, false, 1);
            let mut member = 14u32.to_le_bytes().to_vec();
            member.extend_from_slice(b"SettingChanged\0");
            let signal = message(MSG_SIGNAL, 3, &member, &body);
            assert_eq!(
                understand(&signal),
                Some(WindowEvent::HighContrastChanged(true))
            );

            // `Read` wraps the value twice. Serial 10 asked for the color scheme.
            let mut body = Vec::new();
            variant_of(&mut body, true, 1);
            let reply = message(MSG_METHOD_RETURN, 5, &FIRST_READ.to_le_bytes(), &body);
            assert_eq!(
                understand(&reply),
                Some(WindowEvent::ColorSchemeChanged(ColorScheme::Dark))
            );

            let mut buf = [signal.clone(), signal[..9].to_vec()].concat();
            assert_eq!(take_message(&mut buf), Some(Some(signal)));
            assert_eq!(take_message(&mut buf), Some(None), "the rest is not whole");
            assert_eq!(understand(&[b'l', 9, 9]), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_told() {
        let before = Readable::default();
        assert!(before.changes(before).is_empty());
        let after = Readable {
            color_scheme: Some(ColorScheme::Dark),
            high_contrast: true,
            ..before
        };
        assert_eq!(
            before.changes(after),
            [
                WindowEvent::ColorSchemeChanged(ColorScheme::Dark),
                WindowEvent::HighContrastChanged(true),
            ]
        );
    }
}
