//! The app's side: what a previous process left behind, and the connection to
//! the supervisor.

use crate::proto::{self, decode, encode};
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

/// Where one window was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowPlace {
    /// Outer position in physical pixels.
    pub x: i32,
    pub y: i32,
    /// Content size in physical pixels.
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub minimized: bool,
    pub focused: bool,
    /// The native window of the process that wrote this, `0` if unknown.
    pub handle: u64,
}

impl WindowPlace {
    fn fields(&self) -> [String; 8] {
        [
            self.x.to_string(),
            self.y.to_string(),
            self.width.to_string(),
            self.height.to_string(),
            u8::from(self.maximized).to_string(),
            u8::from(self.minimized).to_string(),
            u8::from(self.focused).to_string(),
            self.handle.to_string(),
        ]
    }

    fn parse(fields: &[String]) -> Option<Self> {
        let [x, y, w, h, max, min, focused, handle] = fields else {
            return None;
        };
        Some(WindowPlace {
            x: x.parse().ok()?,
            y: y.parse().ok()?,
            width: w.parse().ok()?,
            height: h.parse().ok()?,
            maximized: max == "1",
            minimized: min == "1",
            focused: focused == "1",
            handle: handle.parse().ok()?,
        })
    }
}

/// Everything that carries over from one process to the next. Windows are
/// numbered in the order the app declares them, from 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Kept values by name, each in the app's own encoding.
    pub values: BTreeMap<String, String>,
    /// Scroll offsets, focus and field contents per window.
    pub ui: BTreeMap<u32, String>,
    pub windows: BTreeMap<u32, WindowPlace>,
    /// A panic of the previous process, to be shown by this one.
    pub notice: Option<String>,
}

impl State {
    /// Applies one message of a running app. Returns whether it was about state.
    pub fn apply(&mut self, message: &[String]) -> bool {
        match message {
            [kind, name, value] if kind == proto::KEEP => {
                self.values.insert(name.clone(), value.clone());
            }
            [kind, name] if kind == proto::FORGET => {
                self.values.remove(name);
            }
            [kind, window, snapshot] if kind == proto::UI => {
                let Ok(window) = window.parse() else {
                    return false;
                };
                self.ui.insert(window, snapshot.clone());
            }
            [kind, window, rest @ ..] if kind == proto::WINDOW => {
                let (Ok(window), Some(place)) = (window.parse(), WindowPlace::parse(rest)) else {
                    return false;
                };
                self.windows.insert(window, place);
            }
            _ => return false,
        }
        true
    }

    /// The state as a list of protocol lines.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let mut line = |fields: &[&str]| {
            out.push_str(&encode(fields));
            out.push('\n');
        };
        for (name, value) in &self.values {
            line(&[proto::KEEP, name, value]);
        }
        for (window, snapshot) in &self.ui {
            line(&[proto::UI, &window.to_string(), snapshot]);
        }
        for (window, place) in &self.windows {
            let mut fields = vec![proto::WINDOW.to_string(), window.to_string()];
            fields.extend(place.fields());
            let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
            line(&fields);
        }
        if let Some(notice) = &self.notice {
            line(&[proto::PANIC, notice]);
        }
        out
    }

    /// Reads [`to_text`](Self::to_text) back, skipping what it does not know.
    pub fn from_text(text: &str) -> State {
        let mut state = State::default();
        for line in text.lines() {
            let message = decode(line);
            match message.as_slice() {
                [kind, notice] if kind == proto::PANIC => state.notice = Some(notice.clone()),
                message => {
                    state.apply(message);
                }
            }
        }
        state
    }

    /// Writes the state for the next process to read.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        std::fs::write(path, self.to_text())
    }

    /// The state named by [`proto::STATE_VAR`], if any.
    pub fn from_env() -> State {
        std::env::var_os(proto::STATE_VAR)
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|text| State::from_text(&text))
            .unwrap_or_default()
    }
}

/// The sending half of the connection to the supervisor. Cheap to clone.
#[derive(Clone, Debug)]
pub struct Link {
    stream: Arc<Mutex<TcpStream>>,
}

/// The receiving half; give it to a thread.
#[derive(Debug)]
pub struct Commands {
    lines: BufReader<TcpStream>,
}

impl Link {
    /// Connects to the supervisor named by the environment. `None` when the app
    /// was not started by one.
    pub fn from_env() -> Option<(Link, Commands)> {
        let addr = std::env::var(proto::ADDR_VAR).ok()?;
        let token = std::env::var(proto::TOKEN_VAR).unwrap_or_default();
        match Link::connect(&addr, &token) {
            Ok(pair) => Some(pair),
            Err(err) => {
                eprintln!("mara-dev: cannot reach the supervisor at {addr}: {err}");
                None
            }
        }
    }

    /// Connects and introduces itself with `token`.
    pub fn connect(addr: &str, token: &str) -> io::Result<(Link, Commands)> {
        let stream = TcpStream::connect(addr)?;
        stream.set_nodelay(true)?;
        let lines = BufReader::new(stream.try_clone()?);
        let link = Link {
            stream: Arc::new(Mutex::new(stream)),
        };
        link.send(&[proto::HELLO, token]);
        Ok((link, Commands { lines }))
    }

    /// Sends one message. A supervisor that is gone is not an error: the app
    /// simply runs on.
    pub fn send(&self, fields: &[&str]) {
        let mut line = encode(fields);
        line.push('\n');
        let mut stream = self.stream.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = stream.write_all(line.as_bytes());
    }

    /// Sends where a window is.
    pub fn send_window(&self, window: u32, place: &WindowPlace) {
        let mut fields = vec![proto::WINDOW.to_string(), window.to_string()];
        fields.extend(place.fields());
        let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
        self.send(&fields);
    }
}

impl Iterator for Commands {
    type Item = Vec<String>;

    /// Blocks for the next message; `None` once the supervisor is gone.
    fn next(&mut self) -> Option<Vec<String>> {
        let mut line = String::new();
        match self.lines.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(decode(&line)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_survives_the_file_format() {
        let mut state = State::default();
        state.values.insert("draft".into(), "\"a\tb\nc\"".into());
        state.ui.insert(1, "scroll list 0 0 40".into());
        state.windows.insert(
            0,
            WindowPlace {
                x: -8,
                y: 31,
                width: 800,
                height: 600,
                focused: true,
                handle: 0x1234,
                ..WindowPlace::default()
            },
        );
        state.notice = Some("panicked at src/main.rs:3\nboom".into());
        assert_eq!(State::from_text(&state.to_text()), state);
    }

    #[test]
    fn forgetting_removes_a_value() {
        let mut state = State::default();
        let message = |fields: &[&str]| fields.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(state.apply(&message(&["keep", "n", "3"])));
        assert_eq!(state.values["n"], "3");
        assert!(state.apply(&message(&["forget", "n"])));
        assert!(state.values.is_empty());
        assert!(!state.apply(&message(&["ready"])));
    }
}
