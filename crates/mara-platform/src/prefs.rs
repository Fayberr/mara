//! The system's appearance settings while the app runs: what changed, told to
//! every window.

use mara_types::{ColorScheme, WindowEvent};
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a window asked for the accent color and its like, so that they are read again with
/// the other settings.
#[cfg(windows)]
static LOOK_WANTED: AtomicBool = AtomicBool::new(false);

/// Starts following the system's look. Returns what can be said at once; the rest arrives like
/// every change.
pub(crate) fn follow_look() -> Vec<WindowEvent> {
    #[cfg(windows)]
    {
        LOOK_WANTED.store(true, Ordering::Relaxed);
        look_changes(None, Some(crate::system::look()))
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "linux")]
        portal::follow_look();
        Vec::new()
    }
}

#[cfg(any(windows, test))]
fn look_changes(
    old: Option<crate::system::Look>,
    new: Option<crate::system::Look>,
) -> Vec<WindowEvent> {
    let Some(new) = new else {
        return Vec::new();
    };
    let mut events = Vec::new();
    if old.is_none_or(|old| old.accent != new.accent) {
        events.push(WindowEvent::AccentColorChanged(new.accent));
    }
    if old.is_none_or(|old| old.text_scale != new.text_scale) {
        events.push(WindowEvent::TextScaleChanged(new.text_scale));
    }
    if old.is_none_or(|old| old.less_transparency != new.less_transparency) {
        events.push(WindowEvent::LessTransparencyChanged(new.less_transparency));
    }
    events
}

/// The settings as they can be read directly, without asking a service.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Readable {
    pub color_scheme: Option<ColorScheme>,
    pub reduced_motion: bool,
    pub high_contrast: bool,
    /// Once a window asked for it.
    #[cfg(any(windows, test))]
    pub look: Option<crate::system::Look>,
}

impl Readable {
    pub fn now() -> Self {
        Self {
            color_scheme: crate::system::system_color_scheme(),
            reduced_motion: crate::system::prefers_reduced_motion(),
            high_contrast: crate::system::prefers_high_contrast(),
            #[cfg(windows)]
            look: LOOK_WANTED
                .load(Ordering::Relaxed)
                .then(crate::system::look),
            #[cfg(all(test, not(windows)))]
            look: None,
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
        #[cfg(any(windows, test))]
        events.extend(look_changes(self.look, new.look));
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
    use mara_types::{Color, ColorScheme, WindowEvent};
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::{Mutex, PoisonError};

    const APPEARANCE: &str = "org.freedesktop.appearance";
    /// GNOME keeps the text size among its own settings; the portal passes them on.
    const INTERFACE: &str = "org.gnome.desktop.interface";
    /// The first `ALWAYS` are read for every program, the others once a window asks.
    const KEYS: [(&str, &str); 5] = [
        (APPEARANCE, "color-scheme"),
        (APPEARANCE, "contrast"),
        (APPEARANCE, "reduced-motion"),
        (APPEARANCE, "accent-color"),
        (INTERFACE, "text-scaling-factor"),
    ];
    const ALWAYS: usize = 3;
    const SERIAL_HELLO: u32 = 1;
    const SERIAL_MATCH: u32 = 2;
    /// The reply to the read of `KEYS[i]` answers serial `FIRST_READ + i`.
    const FIRST_READ: u32 = 10;
    const RULE: &str = "type='signal',interface='org.freedesktop.portal.Settings',\
                        member='SettingChanged',path='/org/freedesktop/portal/desktop'";

    /// The connection, for windows that want to know more than every program asks for.
    struct Line {
        look_wanted: bool,
        stream: Option<UnixStream>,
    }

    static LINE: Mutex<Line> = Mutex::new(Line {
        look_wanted: false,
        stream: None,
    });

    /// Asks for the accent color and the text size too, over the connection that is there or as
    /// soon as it is. Never waits for an answer.
    pub(super) fn follow_look() {
        let mut line = LINE.lock().unwrap_or_else(PoisonError::into_inner);
        if !std::mem::replace(&mut line.look_wanted, true)
            && let Some(stream) = &mut line.stream
        {
            // A broken connection also ends the thread that reads.
            let _ = stream.write_all(&reads(ALWAYS..KEYS.len()));
        }
    }

    fn look_wanted() -> bool {
        LINE.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .look_wanted
    }

    fn reads(keys: std::ops::Range<usize>) -> Vec<u8> {
        keys.flat_map(|i| {
            let (namespace, key) = KEYS[i];
            encode_call(
                FIRST_READ + i as u32,
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Desktop",
                "org.freedesktop.portal.Settings",
                "Read",
                &[namespace, key],
            )
        })
        .collect()
    }

    /// Calls `send` with what the portal reports, now and on every change.
    /// Does nothing where there is no session bus or no portal.
    pub(crate) fn watch(send: impl Fn(WindowEvent) + Send + 'static) {
        let spawned = std::thread::Builder::new()
            .name("mara-settings".into())
            .stack_size(128 * 1024)
            .spawn(move || run(connect_session_bus().ok()?, send));
        if let Err(error) = spawned {
            eprintln!("mara: system settings are not followed: {error}");
        }
    }

    fn run(mut stream: UnixStream, send: impl Fn(WindowEvent)) -> Option<()> {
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
        calls.extend(reads(0..ALWAYS));
        stream.write_all(&calls).ok()?;
        {
            let mut line = LINE.lock().unwrap_or_else(PoisonError::into_inner);
            if line.look_wanted {
                stream.write_all(&reads(ALWAYS..KEYS.len())).ok()?;
            }
            line.stream = stream.try_clone().ok();
        }

        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let read = stream.read(&mut chunk).ok().filter(|&n| n > 0)?;
            buf.extend_from_slice(&chunk[..read]);
            while let Some(message) = take_message(&mut buf)? {
                if let Some(event) = understand(&message)
                    && (!is_look(&event) || look_wanted())
                {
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
                let (_, key) = KEYS.get(reply?.checked_sub(FIRST_READ)? as usize)?;
                setting(key, variant(body, 0, le)?)
            }
            MSG_SIGNAL if member.as_deref() == Some("SettingChanged") => {
                let (namespace, after) = read_str_at(body, 0, le)?;
                let (key, after) = read_str_at(body, after, le)?;
                KEYS.contains(&(namespace, key)).then_some(())?;
                setting(key, variant(body, after, le)?)
            }
            _ => None,
        }
    }

    #[derive(Clone, Copy)]
    enum Value {
        Number(u32),
        Real(f64),
        Three([f64; 3]),
    }

    /// The value inside a variant, or inside a variant inside a variant.
    fn variant(body: &[u8], pos: usize, le: bool) -> Option<Value> {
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

    fn is_look(event: &WindowEvent) -> bool {
        matches!(
            event,
            WindowEvent::AccentColorChanged(_) | WindowEvent::TextScaleChanged(_)
        )
    }

    fn setting(key: &str, value: Value) -> Option<WindowEvent> {
        match (key, value) {
            ("color-scheme", Value::Number(1)) => {
                Some(WindowEvent::ColorSchemeChanged(ColorScheme::Dark))
            }
            ("color-scheme", Value::Number(2)) => {
                Some(WindowEvent::ColorSchemeChanged(ColorScheme::Light))
            }
            ("contrast", Value::Number(value)) => {
                Some(WindowEvent::HighContrastChanged(value == 1))
            }
            ("reduced-motion", Value::Number(value)) => {
                Some(WindowEvent::ReducedMotionChanged(value == 1))
            }
            // A part outside 0 to 1 says that no color is set.
            ("accent-color", Value::Three(rgb)) => Some(WindowEvent::AccentColorChanged(
                rgb.iter().all(|part| (0.0..=1.0).contains(part)).then(|| {
                    let [r, g, b] = rgb.map(|part| part as f32);
                    Color::new(r, g, b, 1.0)
                }),
            )),
            ("text-scaling-factor", Value::Real(factor)) => (factor.is_finite() && factor > 0.0)
                .then_some(WindowEvent::TextScaleChanged(factor as f32)),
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

        fn reals_of(out: &mut Vec<u8>, signature: &[u8], values: &[f64]) {
            out.push(signature.len() as u8);
            out.extend_from_slice(signature);
            out.push(0);
            pad(out, 8);
            for value in values {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }

        fn changed(namespace: &str, key: &str, signature: &[u8], values: &[f64]) -> Vec<u8> {
            let mut body = Vec::new();
            string(&mut body, namespace);
            string(&mut body, key);
            reals_of(&mut body, signature, values);
            let mut member = 14u32.to_le_bytes().to_vec();
            member.extend_from_slice(b"SettingChanged\0");
            message(MSG_SIGNAL, 3, &member, &body)
        }

        /// The keys the next calls ask for, up to and with `last`.
        fn asked_until(bus: &mut UnixStream, last: &str) -> Vec<&'static str> {
            let (mut seen, mut chunk) = (Vec::new(), [0; 4096]);
            loop {
                let read = bus.read(&mut chunk).expect("the calls");
                assert!(read > 0, "the program hung up");
                seen.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&seen);
                if text.contains(&format!("{last}\0")) {
                    let keys = KEYS.iter().map(|(_, key)| *key);
                    return keys.filter(|key| text.contains(key)).collect();
                }
            }
        }

        #[test]
        fn the_look_is_read_only_after_a_window_asked_and_then_followed() {
            let (mut bus, program) = UnixStream::pair().expect("a connection");
            let wait = std::time::Duration::from_secs(20);
            bus.set_read_timeout(Some(wait)).expect("a time limit");
            let (told, hear) = std::sync::mpsc::channel();
            let reader = std::thread::spawn(move || run(program, move |e| drop(told.send(e))));
            bus.write_all(b"OK 1234\r\n").expect("the greeting");
            let keys = asked_until(&mut bus, "reduced-motion");
            assert_eq!(keys, ["color-scheme", "contrast", "reduced-motion"]);

            // Nobody asked, so this must not wake the program. The second one does.
            let accent = changed(APPEARANCE, "accent-color", b"(ddd)", &[0.0, 0.0, 1.0]);
            bus.write_all(&accent).expect("a signal");
            let mut body = Vec::new();
            variant_of(&mut body, true, 1);
            let reply = message(MSG_METHOD_RETURN, 5, &FIRST_READ.to_le_bytes(), &body);
            bus.write_all(&reply).expect("a reply");
            let dark = WindowEvent::ColorSchemeChanged(ColorScheme::Dark);
            assert_eq!(hear.recv_timeout(wait), Ok(dark));

            follow_look();
            follow_look();
            let keys = asked_until(&mut bus, "text-scaling-factor");
            assert_eq!(keys, ["accent-color", "text-scaling-factor"]);
            bus.write_all(&accent).expect("a signal");
            let blue = WindowEvent::AccentColorChanged(Some(Color::hex(0x0000ff)));
            assert_eq!(hear.recv_timeout(wait), Ok(blue));
            drop(bus);
            assert_eq!(reader.join().expect("no panic"), None);
        }

        #[test]
        fn the_accent_color_and_the_text_size_are_understood() {
            let accent = |rgb| understand(&changed(APPEARANCE, "accent-color", b"(ddd)", rgb));
            assert_eq!(
                accent(&[1.0, 0.5, 0.0]),
                Some(WindowEvent::AccentColorChanged(Some(Color::new(
                    1.0, 0.5, 0.0, 1.0
                ))))
            );
            assert_eq!(
                accent(&[-1.0, -1.0, -1.0]),
                Some(WindowEvent::AccentColorChanged(None)),
                "no color is set"
            );
            assert_eq!(accent(&[1.0]), None, "cut short");

            let size = changed(INTERFACE, "text-scaling-factor", b"d", &[1.25]);
            assert_eq!(understand(&size), Some(WindowEvent::TextScaleChanged(1.25)));
            let other = changed(INTERFACE, "cursor-size", b"d", &[24.0]);
            assert_eq!(understand(&other), None);
            let elsewhere = changed("com.example", "accent-color", b"(ddd)", &[0.0; 3]);
            assert_eq!(understand(&elsewhere), None);

            // `Read` wraps the value in a second variant.
            let mut body = vec![1, b'v', 0];
            reals_of(&mut body, b"d", &[2.0]);
            let reply = message(MSG_METHOD_RETURN, 5, &(FIRST_READ + 4).to_le_bytes(), &body);
            assert_eq!(understand(&reply), Some(WindowEvent::TextScaleChanged(2.0)));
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

    #[test]
    fn the_look_is_told_once_wanted_and_then_when_it_changes() {
        let look = crate::system::Look {
            accent: Some(mara_types::Color::hex(0x0078d4)),
            text_scale: 1.5,
            less_transparency: false,
        };
        let unasked = Readable::default();
        let asked = Readable {
            look: Some(look),
            ..unasked
        };
        assert_eq!(unasked.changes(asked).len(), 3);
        assert!(asked.changes(asked).is_empty());
        let plain = Readable {
            look: Some(crate::system::Look {
                less_transparency: true,
                ..look
            }),
            ..unasked
        };
        assert_eq!(
            asked.changes(plain),
            [WindowEvent::LessTransparencyChanged(true)]
        );
    }
}
