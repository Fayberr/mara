//! The line protocol between a running app and the supervisor: one message per
//! line, fields separated by tabs, with tabs and line breaks escaped.
//!
//! ```
//! use mara_dev::proto::{decode, encode};
//!
//! let line = encode(&["panic", "at main.rs:3\n\tboom"]);
//! assert!(!line.contains('\n'));
//! assert_eq!(decode(&line), ["panic", "at main.rs:3\n\tboom"]);
//! ```

/// Variable with the supervisor's `host:port`.
pub const ADDR_VAR: &str = "MARA_DEV_ADDR";
/// Variable with the secret that the app sends first.
pub const TOKEN_VAR: &str = "MARA_DEV_TOKEN";
/// Variable with the file holding the state of the previous process.
pub const STATE_VAR: &str = "MARA_DEV_STATE";

/// App to supervisor: `hello <token>`.
pub const HELLO: &str = "hello";
/// A kept value changed: `keep <name> <value>`.
pub const KEEP: &str = "keep";
/// A kept value is gone: `forget <name>`.
pub const FORGET: &str = "forget";
/// Scroll, focus and field contents of a window: `ui <window> <snapshot>`.
pub const UI: &str = "ui";
/// Where a window is: `window <window> <x> <y> <w> <h> <max> <min> <focused> <handle>`.
pub const WINDOW: &str = "window";
/// Every window has shown its first frame.
pub const READY: &str = "ready";
/// The app is panicking: `panic <message>`.
pub const PANIC: &str = "panic";
/// A tweak change was drawn: `tweaked`.
pub const TWEAKED: &str = "tweaked";
/// A tweak needs a restart to show: `restart`.
pub const RESTART: &str = "restart";

/// Supervisor to app: show a build error: `overlay <title> <body>`.
pub const OVERLAY: &str = "overlay";
/// Remove the build error.
pub const CLEAR: &str = "clear";
/// Read the tweak literals again.
pub const RELOAD: &str = "tweak";
/// Give focus to the new window and exit: `handoff <handle>...`.
pub const HANDOFF: &str = "handoff";

/// One line without its newline.
pub fn encode(fields: &[&str]) -> String {
    let mut out = String::new();
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push('\t');
        }
        for c in field.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\t' => out.push_str("\\t"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                c => out.push(c),
            }
        }
    }
    out
}

/// The fields of a line made by [`encode`].
pub fn decode(line: &str) -> Vec<String> {
    line.trim_end_matches(['\n', '\r'])
        .split('\t')
        .map(|field| {
            let mut out = String::with_capacity(field.len());
            let mut chars = field.chars();
            while let Some(c) = chars.next() {
                if c != '\\' {
                    out.push(c);
                    continue;
                }
                match chars.next() {
                    Some('t') => out.push('\t'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some(other) => out.push(other),
                    None => out.push('\\'),
                }
            }
            out
        })
        .collect()
}
