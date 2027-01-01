//! `PickColor` of the desktop portal.

use crate::dbus::{
    MSG_ERROR, MSG_SIGNAL, Value, align4, align8, color_of, connect_session_bus, encode_call,
    encode_call_with, pad, parse_header_fields, path_of, push_str, read_str_at, read_u32,
    sasl_auth, take_message, variant,
};
use mara_types::Color;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

const RULE: &str = "type='signal',interface='org.freedesktop.portal.Request',member='Response'";
const PICK: u32 = 3;

/// Asks the portal and waits for the user.
pub(super) fn pick() -> Option<Color> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_nanos());
    // Names the request among those of this program.
    let token = format!("mara{}_{now}", std::process::id());
    ask(connect_session_bus().ok()?, &token)
}

fn ask(mut stream: UnixStream, token: &str) -> Option<Color> {
    sasl_auth(&mut stream).ok()?;
    let (bus, bus_path) = ("org.freedesktop.DBus", "/org/freedesktop/DBus");
    let mut calls = encode_call(1, bus_path, bus, bus, "Hello", &[]);
    // Before the question, so that no answer is missed.
    calls.extend(encode_call(2, bus_path, bus, bus, "AddMatch", &[RULE]));
    calls.extend(encode_call_with(
        PICK,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Desktop",
        "org.freedesktop.portal.Screenshot",
        "PickColor",
        ("sa{sv}", &question(token)),
    ));
    stream.write_all(&calls).ok()?;

    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).ok().filter(|&n| n > 0)?;
        buf.extend_from_slice(&chunk[..read]);
        while let Some(message) = take_message(&mut buf)? {
            if let Some(answer) = understand(&message, token) {
                return answer;
            }
        }
    }
}

/// No parent window, and the token as the only option.
fn question(token: &str) -> Vec<u8> {
    let mut options = Vec::new();
    push_str(&mut options, "handle_token");
    options.extend_from_slice(&[1, b's', 0]);
    push_str(&mut options, token);
    let mut body = Vec::new();
    push_str(&mut body, "");
    pad(&mut body, 4);
    body.extend_from_slice(&(options.len() as u32).to_le_bytes());
    pad(&mut body, 8);
    body.extend(options);
    body
}

/// The answer a message carries: a color, or that there is none. `None` for other messages.
fn understand(message: &[u8], token: &str) -> Option<Option<Color>> {
    let le = *message.first()? == b'l';
    let fields = read_u32(message.get(12..16)?, le) as usize;
    let (reply, member) = parse_header_fields(message.get(16..16 + fields)?, le);
    match *message.get(1)? {
        // No portal, or one that cannot do this.
        MSG_ERROR if reply == Some(PICK) => Some(None),
        MSG_SIGNAL if member.as_deref() == Some("Response") => {
            (path_of(message)?.rsplit('/').next() == Some(token)).then_some(())?;
            Some(answer(message.get(align8(16 + fields)..)?, le))
        }
        _ => None,
    }
}

/// Reads `(ua{sv})`: whether the user picked one, and the results.
fn answer(body: &[u8], le: bool) -> Option<Color> {
    (read_u32(body.get(..4)?, le) == 0).then_some(())?;
    let length = read_u32(body.get(4..8)?, le) as usize;
    let results = body.get(8..8 + length)?;
    let mut pos = 0;
    loop {
        // Counted from the start of the body, which is 8 bytes earlier and so aligned alike.
        let (key, value) = read_str_at(results, align8(pos), le)?;
        if key == "color" {
            return match variant(results, value, le)? {
                Value::Three(rgb) => color_of(rgb),
                _ => None,
            };
        }
        pos = after_simple(results, value, le)?;
    }
}

/// Where a variant with a simple value ends.
fn after_simple(body: &[u8], pos: usize, le: bool) -> Option<usize> {
    match body.get(pos..pos + 3)? {
        [1, b's' | b'o', 0] => read_str_at(body, pos + 3, le).map(|(_, end)| end),
        [1, b'u' | b'i' | b'b', 0] => Some(align4(pos + 3) + 4),
        [1, b'd' | b'x' | b't', 0] => Some(align8(pos + 3) + 8),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::{MSG_METHOD_RETURN, read_u32};

    const TOKEN: &str = "mara1_2";

    fn field(out: &mut Vec<u8>, code: u8, kind: u8, value: &str) {
        pad(out, 8);
        out.extend_from_slice(&[code, 1, kind, 0]);
        push_str(out, value);
    }

    fn message(kind: u8, fields: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = vec![b'l', kind, 0, 1];
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&7u32.to_le_bytes());
        out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
        out.extend_from_slice(fields);
        pad(&mut out, 8);
        out.extend_from_slice(body);
        out
    }

    fn response(token: &str, code: u32, rgb: [f64; 3]) -> Vec<u8> {
        let mut results = Vec::new();
        push_str(&mut results, "uri");
        results.extend_from_slice(&[1, b's', 0]);
        push_str(&mut results, "something else");
        pad(&mut results, 8);
        push_str(&mut results, "color");
        results.extend_from_slice(&[5, b'(', b'd', b'd', b'd', b')', 0]);
        pad(&mut results, 8);
        for part in rgb {
            results.extend_from_slice(&part.to_le_bytes());
        }
        let mut body = code.to_le_bytes().to_vec();
        body.extend_from_slice(&(results.len() as u32).to_le_bytes());
        body.extend(results);
        let mut fields = Vec::new();
        let path = format!("/org/freedesktop/portal/desktop/request/1_9/{token}");
        field(&mut fields, 1, b'o', &path);
        field(&mut fields, 3, b's', "Response");
        message(MSG_SIGNAL, &fields, &body)
    }

    /// What `pick` says when the bus sends `answers` after the question.
    fn picked(answers: &[Vec<u8>]) -> Option<Color> {
        let (mut bus, program) = UnixStream::pair().expect("a connection");
        let wait = std::time::Duration::from_secs(20);
        bus.set_read_timeout(Some(wait)).expect("a time limit");
        let asking = std::thread::spawn(move || ask(program, TOKEN));
        bus.write_all(b"OK 1234\r\n").expect("the greeting");
        let (mut seen, mut chunk) = (Vec::new(), [0; 4096]);
        while !String::from_utf8_lossy(&seen).contains(&format!("{TOKEN}\0")) {
            let read = bus.read(&mut chunk).expect("the calls");
            assert!(read > 0, "the program hung up");
            seen.extend_from_slice(&chunk[..read]);
        }
        let text = String::from_utf8_lossy(&seen);
        assert!(text.find("AddMatch") < text.find("PickColor"));
        for answer in answers {
            // It may have its answer and be gone.
            let _ = bus.write_all(answer);
        }
        drop(bus);
        asking.join().expect("no panic")
    }

    #[test]
    fn the_color_the_user_clicked_arrives() {
        let red = [1.0, 0.0, 0.0];
        let blue = response(TOKEN, 0, [0.0, 0.0, 1.0]);
        let other = response("somebody_else", 0, red);
        assert_eq!(picked(&[other, blue]), Some(Color::hex(0x0000ff)));
    }

    #[test]
    fn canceled_refused_and_gone_are_no_color() {
        let white = [1.0; 3];
        assert_eq!(picked(&[response(TOKEN, 1, white)]), None);
        assert_eq!(picked(&[response(TOKEN, 0, [2.0, 0.0, f64::NAN])]), None);
        let mut answered = vec![5, 1, b'u', 0];
        answered.extend_from_slice(&PICK.to_le_bytes());
        let picked_later = response(TOKEN, 0, white);
        let refused = message(MSG_ERROR, &answered, &[]);
        assert_eq!(picked(&[refused, picked_later]), None);
        assert_eq!(picked(&[]), None, "the bus went away");
        // Cut off anywhere, it is not read past its end.
        let whole = response(TOKEN, 0, white);
        for length in 0..whole.len() {
            understand(&whole[..length], TOKEN);
        }
    }

    #[test]
    fn the_handle_that_comes_first_is_not_the_answer() {
        let mut answered = vec![5, 1, b'u', 0];
        answered.extend_from_slice(&PICK.to_le_bytes());
        let handle = message(MSG_METHOD_RETURN, &answered, &[]);
        let green = response(TOKEN, 0, [0.0, 1.0, 0.0]);
        assert_eq!(picked(&[handle, green]), Some(Color::hex(0x00ff00)));
    }

    #[test]
    fn the_question_is_laid_out_as_the_bus_wants_it() {
        let body = question(TOKEN);
        // An empty text, then the length of the options, which start at a multiple of 8.
        assert_eq!(body[..5], [0; 5]);
        let length = read_u32(&body[8..12], true) as usize;
        assert_eq!(body.len(), 16 + length);
        let (key, value) = read_str_at(&body, 16, true).expect("a key");
        assert_eq!(key, "handle_token");
        assert_eq!(body[value..value + 3], [1, b's', 0]);
        assert_eq!(read_str_at(&body, value + 3, true).expect("text").0, TOKEN);
    }
}
