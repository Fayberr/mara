//! Deterministic JSON input script parser and executor.

use crate::json::{JsonValue, parse_json};
use crate::{HeadlessError, HeadlessSession};
use mara_testing::Query;
use mara_types::{ColorScheme, Modifiers, Point, Size};
use mara_ui::Role;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Target specifier inside a script step.
#[derive(Clone, Debug)]
pub enum ScriptTarget {
    Query(Query),
    Point(Point),
}

/// Key press specification inside a script step.
#[derive(Clone, Debug)]
pub enum ScriptKey {
    Shortcut(String),
    Named {
        name: String,
        cmd: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
        logo: bool,
    },
}

/// Action kind for one script step.
#[derive(Clone, Debug)]
pub enum ScriptAction {
    Tap {
        target: ScriptTarget,
    },
    DoubleClick {
        target: ScriptTarget,
    },
    RightClick {
        target: ScriptTarget,
    },
    Move {
        target: ScriptTarget,
    },
    Down {
        target: ScriptTarget,
    },
    Up {
        target: ScriptTarget,
    },
    Drag {
        from: ScriptTarget,
        to: ScriptTarget,
        steps: u32,
    },
    Scroll {
        target: ScriptTarget,
        dx: f32,
        dy: f32,
    },
    Type {
        text: String,
        every: Option<f64>,
    },
    Key {
        key: ScriptKey,
    },
    Paste {
        text: String,
    },
    ImePreedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
    ImeCommit {
        text: String,
    },
    Focus {
        target: ScriptTarget,
    },
    Wait {
        target: Option<ScriptTarget>,
        seconds: Option<f64>,
    },
    Settle,
    Resize {
        width: f32,
        height: f32,
    },
    Scale {
        scale: f32,
    },
    ColorScheme {
        scheme: ColorScheme,
    },
    Snap {
        path: PathBuf,
    },
    Tree {
        path: PathBuf,
        format: String,
    },
    Lint {
        json_path: Option<PathBuf>,
    },
    Mark {
        label: String,
    },
}

/// A single timestamped step in a JSON input script.
#[derive(Clone, Debug)]
pub struct ScriptStep {
    pub t: Option<f64>,
    pub wait_s: Option<f64>,
    pub window: Option<String>,
    pub action: ScriptAction,
}

/// A parsed JSON input script.
#[derive(Clone, Debug, Default)]
pub struct Script {
    pub steps: Vec<ScriptStep>,
}

impl Script {
    /// Parses a script JSON file from disk.
    pub fn load(path: &Path) -> Result<Self, HeadlessError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            HeadlessError::Io(format!("failed to read script {}: {e}", path.display()))
        })?;
        Self::parse(&text)
    }

    /// Parses a script JSON string (accepts `[...]` or `{"events": [...]}`).
    pub fn parse(input: &str) -> Result<Self, HeadlessError> {
        let root = parse_json(input).map_err(|e| HeadlessError::Script(e.to_string()))?;
        let items = match &root {
            JsonValue::Array(arr) => arr.as_slice(),
            JsonValue::Object(obj) => {
                obj.get("events")
                    .and_then(JsonValue::as_array)
                    .ok_or_else(|| {
                        HeadlessError::Script(
                            "script object must contain an \"events\" array".into(),
                        )
                    })?
            }
            _ => {
                return Err(HeadlessError::Script(
                    "script must be a JSON array or {\"events\": [...]}".into(),
                ));
            }
        };

        let mut steps = Vec::with_capacity(items.len());
        let mut last_t = -1.0f64;
        for (idx, item) in items.iter().enumerate() {
            let step = parse_step(item)
                .map_err(|e| HeadlessError::Script(format!("script step {idx}: {e}")))?;
            if let Some(t) = step.t {
                if t < 0.0 || !t.is_finite() {
                    return Err(HeadlessError::Script(format!(
                        "script step {idx}: timestamp t={t} must be finite and non-negative"
                    )));
                }
                if t + 1e-9 < last_t {
                    return Err(HeadlessError::Script(format!(
                        "script step {idx}: timestamp t={t} precedes previous step t={last_t}"
                    )));
                }
                last_t = t;
            }
            steps.push(step);
        }
        Ok(Self { steps })
    }
}

fn parse_step(val: &JsonValue) -> Result<ScriptStep, String> {
    if val.as_object().is_none() {
        return Err("expected object".into());
    }
    let t = val.get_f64("t");
    let wait_s = val.get_f64("wait_s");
    let window = val.get("window").map(|w| match w {
        JsonValue::String(s) => s.clone(),
        JsonValue::Number(n) => format!("{}", *n as usize),
        _ => String::new(),
    });
    let kind = val.get_str("type").unwrap_or("tap");
    let action = match kind {
        "tap" | "click" => ScriptAction::Tap {
            target: parse_target(val)?,
        },
        "double_click" => ScriptAction::DoubleClick {
            target: parse_target(val)?,
        },
        "right_click" => ScriptAction::RightClick {
            target: parse_target(val)?,
        },
        "move" | "hover" => ScriptAction::Move {
            target: parse_target(val)?,
        },
        "down" => ScriptAction::Down {
            target: parse_target(val)?,
        },
        "up" => ScriptAction::Up {
            target: parse_target(val)?,
        },
        "drag" => {
            let from = val
                .get("from")
                .map(parse_target)
                .transpose()?
                .unwrap_or(parse_target(val)?);
            let to = if let Some(to_val) = val.get("to") {
                parse_target(to_val)?
            } else if let (Some(x), Some(y)) = (val.get_f32("to_x"), val.get_f32("to_y")) {
                ScriptTarget::Point(Point::new(x, y))
            } else {
                return Err("drag step requires \"to\" or \"to_x\"/\"to_y\"".into());
            };
            let steps = val.get_u64("steps").unwrap_or(8).max(1) as u32;
            ScriptAction::Drag { from, to, steps }
        }
        "scroll" | "wheel" => {
            let target = parse_target_opt(val)?
                .unwrap_or(ScriptTarget::Point(Point::new(f32::NAN, f32::NAN)));
            let dx = val.get_f32("dx").unwrap_or(0.0);
            let dy = val
                .get_f32("dy")
                .or_else(|| val.get_f32("delta"))
                .unwrap_or(0.0);
            ScriptAction::Scroll { target, dx, dy }
        }
        "type" => {
            let text = val
                .get_str("text")
                .ok_or_else(|| "type step requires \"text\"".to_string())?
                .to_string();
            let every = val.get_f64("every");
            ScriptAction::Type { text, every }
        }
        "key" => {
            let key = if let Some(sc) = val.get_str("shortcut") {
                ScriptKey::Shortcut(sc.to_string())
            } else if let Some(name) = val.get_str("name") {
                ScriptKey::Named {
                    name: name.to_string(),
                    cmd: val.get_bool("cmd").unwrap_or(false),
                    ctrl: val.get_bool("ctrl").unwrap_or(false),
                    shift: val.get_bool("shift").unwrap_or(false),
                    alt: val.get_bool("alt").unwrap_or(false),
                    logo: val.get_bool("logo").unwrap_or(false),
                }
            } else if let Some(k) = val.get_str("key") {
                ScriptKey::Shortcut(k.to_string())
            } else {
                return Err("key step requires \"shortcut\" or \"name\"".into());
            };
            ScriptAction::Key { key }
        }
        "paste" => {
            let text = val
                .get_str("text")
                .ok_or_else(|| "paste step requires \"text\"".to_string())?
                .to_string();
            ScriptAction::Paste { text }
        }
        "ime_preedit" => {
            let text = val.get_str("text").unwrap_or("").to_string();
            let cursor = match (val.get_u64("cursor_start"), val.get_u64("cursor_end")) {
                (Some(s), Some(e)) => Some((s as usize, e as usize)),
                _ => None,
            };
            ScriptAction::ImePreedit { text, cursor }
        }
        "ime_commit" => {
            let text = val.get_str("text").unwrap_or("").to_string();
            ScriptAction::ImeCommit { text }
        }
        "focus" | "focus_key" => ScriptAction::Focus {
            target: parse_target(val)?,
        },
        "wait" => ScriptAction::Wait {
            target: parse_target_opt(val)?,
            seconds: val.get_f64("seconds").or_else(|| val.get_f64("s")),
        },
        "settle" => ScriptAction::Settle,
        "resize" => {
            let width = val
                .get_f32("width")
                .or_else(|| val.get_f32("w"))
                .ok_or_else(|| "resize step requires \"width\"".to_string())?;
            let height = val
                .get_f32("height")
                .or_else(|| val.get_f32("h"))
                .ok_or_else(|| "resize step requires \"height\"".to_string())?;
            ScriptAction::Resize { width, height }
        }
        "scale" => {
            let scale = val
                .get_f32("scale")
                .or_else(|| val.get_f32("value"))
                .ok_or_else(|| "scale step requires \"scale\"".to_string())?;
            ScriptAction::Scale { scale }
        }
        "color_scheme" => {
            let s = val
                .get_str("scheme")
                .or_else(|| val.get_str("value"))
                .ok_or_else(|| "color_scheme step requires \"scheme\"".to_string())?;
            let scheme = parse_color_scheme(s)?;
            ScriptAction::ColorScheme { scheme }
        }
        "snap" => {
            let path = val
                .get_str("path")
                .ok_or_else(|| "snap step requires \"path\"".to_string())?;
            ScriptAction::Snap {
                path: PathBuf::from(path),
            }
        }
        "tree" => {
            let path = val.get_str("path").unwrap_or("-");
            let format = val.get_str("format").unwrap_or("json").to_string();
            ScriptAction::Tree {
                path: PathBuf::from(path),
                format,
            }
        }
        "lint" => ScriptAction::Lint {
            json_path: val.get_str("path").map(PathBuf::from),
        },
        "mark" => {
            let label = val
                .get_str("label")
                .or_else(|| val.get_str("name"))
                .unwrap_or("")
                .to_string();
            ScriptAction::Mark { label }
        }
        other => return Err(format!("unknown step type {other:?}")),
    };
    Ok(ScriptStep {
        t,
        wait_s,
        window,
        action,
    })
}

fn parse_color_scheme(s: &str) -> Result<ColorScheme, String> {
    match s.to_ascii_lowercase().as_str() {
        "light" => Ok(ColorScheme::Light),
        "dark" => Ok(ColorScheme::Dark),
        other => Err(format!(
            "invalid color scheme {other:?} (expected light|dark)"
        )),
    }
}

fn parse_target(val: &JsonValue) -> Result<ScriptTarget, String> {
    parse_target_opt(val)?.ok_or_else(|| {
        "step requires a target (\"test_id\", \"key\", \"text\", \"text_contains\", \"role\", or \"x\"/\"y\")".into()
    })
}

fn parse_target_opt(val: &JsonValue) -> Result<Option<ScriptTarget>, String> {
    if let Some(tid) = val.get_str("test_id").or_else(|| val.get_str("key")) {
        return Ok(Some(ScriptTarget::Query(Query::test_id(tid))));
    }
    if let Some(text) = val.get_str("text") {
        return Ok(Some(ScriptTarget::Query(Query::text(text))));
    }
    if let Some(needle) = val.get_str("text_contains") {
        return Ok(Some(ScriptTarget::Query(Query::text_contains(needle))));
    }
    if let Some(role_name) = val.get_str("role") {
        let role = parse_role(role_name)?;
        let q = if let Some(name) = val.get_str("name") {
            Query::role_name(role, name)
        } else {
            Query::role(role)
        };
        return Ok(Some(ScriptTarget::Query(q)));
    }
    if let (Some(x), Some(y)) = (val.get_f32("x"), val.get_f32("y")) {
        return Ok(Some(ScriptTarget::Point(Point::new(x, y))));
    }
    Ok(None)
}

/// Parses a role name (case-insensitive) into [`mara_ui::Role`].
pub fn parse_role(name: &str) -> Result<Role, String> {
    match name.to_ascii_lowercase().replace(['_', '-'], "").as_str() {
        "button" => Ok(Role::Button),
        "checkbox" => Ok(Role::Checkbox),
        "radio" => Ok(Role::Radio),
        "radiogroup" => Ok(Role::RadioGroup),
        "switch" => Ok(Role::Switch),
        "slider" => Ok(Role::Slider),
        "table" => Ok(Role::Table),
        "row" => Ok(Role::Row),
        "cell" => Ok(Role::Cell),
        "columnheader" => Ok(Role::ColumnHeader),
        "separator" | "splitter" => Ok(Role::Separator),
        "spinbutton" => Ok(Role::SpinButton),
        "progress" | "progressbar" => Ok(Role::ProgressBar),
        "textinput" | "input" | "textbox" => Ok(Role::TextInput),
        "combobox" => Ok(Role::ComboBox),
        "listbox" => Ok(Role::ListBox),
        "listoption" | "option" => Ok(Role::ListOption),
        "menu" => Ok(Role::Menu),
        "menubar" => Ok(Role::MenuBar),
        "menuitem" => Ok(Role::MenuItem),
        "tab" => Ok(Role::Tab),
        "tablist" => Ok(Role::TabList),
        "dialog" => Ok(Role::Dialog),
        "alertdialog" => Ok(Role::AlertDialog),
        "link" => Ok(Role::Link),
        "heading" => Ok(Role::Heading),
        "image" | "img" => Ok(Role::Image),
        "status" => Ok(Role::Status),
        "list" => Ok(Role::List),
        "listitem" => Ok(Role::ListItem),
        "navigation" | "nav" => Ok(Role::Navigation),
        "group" => Ok(Role::Group),
        "main" => Ok(Role::Main),
        "search" => Ok(Role::Search),
        "tree" => Ok(Role::Tree),
        "treeitem" => Ok(Role::TreeItem),
        "log" => Ok(Role::Log),
        other => Err(format!("unknown role {other:?}")),
    }
}

/// Converts a [`ScriptKey`] into a shortcut string suitable for `mara_testing::keys::parse_shortcut`.
pub fn resolve_key_shortcut(key: &ScriptKey) -> String {
    match key {
        ScriptKey::Shortcut(s) => s.clone(),
        ScriptKey::Named {
            name,
            cmd,
            ctrl,
            shift,
            alt,
            logo,
        } => {
            let mut parts = Vec::new();
            let use_cmd_ctrl = *cmd && !cfg!(target_os = "macos");
            let use_cmd_logo = *cmd && cfg!(target_os = "macos");
            if *ctrl || use_cmd_ctrl {
                parts.push("Ctrl");
            }
            if *shift {
                parts.push("Shift");
            }
            if *alt {
                parts.push("Alt");
            }
            if *logo || use_cmd_logo {
                parts.push("Super");
            }
            parts.push(name.as_str());
            parts.join("+")
        }
    }
}

/// Computes `(modifiers, key_name)` helper if needed by overlays.
pub fn key_overlay_label(key: &ScriptKey) -> String {
    resolve_key_shortcut(key)
}

/// Executes a parsed [`Script`] against `session`.
pub fn run_script(
    session: &mut HeadlessSession,
    script: &Script,
    default_window: usize,
) -> Result<(), HeadlessError> {
    for (idx, step) in script.steps.iter().enumerate() {
        let win = match &step.window {
            Some(sel) => session.resolve_window(sel)?,
            None => default_window,
        };
        if let Some(t) = step.t {
            session.advance_to(Duration::from_secs_f64(t));
        }
        exec_step(session, win, step)
            .map_err(|e| HeadlessError::Script(format!("step {idx}: {e}")))?;
    }
    Ok(())
}

fn wait_for_target(
    session: &mut HeadlessSession,
    win: usize,
    target: &ScriptTarget,
    wait_s: Option<f64>,
) -> Result<Point, HeadlessError> {
    let query = match target {
        ScriptTarget::Point(p) => return Ok(*p),
        ScriptTarget::Query(q) => q,
    };
    let timeout = Duration::from_secs_f64(wait_s.unwrap_or(0.0).max(0.0));
    let start = session.now();
    let deadline = start + timeout;
    loop {
        if let Some(point) = session.try_target_center(win, query) {
            return Ok(point);
        }
        if session.now() >= deadline {
            return Err(HeadlessError::Query(format!(
                "timed out waiting for {query} in window {win}"
            )));
        }
        session.step_frame();
    }
}

fn exec_step(
    session: &mut HeadlessSession,
    win: usize,
    step: &ScriptStep,
) -> Result<(), HeadlessError> {
    match &step.action {
        ScriptAction::Tap { target } => {
            let p = wait_for_target(session, win, target, step.wait_s)?;
            session.click_at(win, p.x, p.y)?;
        }
        ScriptAction::DoubleClick { target } => {
            let p = wait_for_target(session, win, target, step.wait_s)?;
            session.double_click_at(win, p.x, p.y)?;
        }
        ScriptAction::RightClick { target } => {
            let p = wait_for_target(session, win, target, step.wait_s)?;
            session.right_click_at(win, p.x, p.y)?;
        }
        ScriptAction::Move { target } => {
            let p = wait_for_target(session, win, target, step.wait_s)?;
            session.move_to(win, p.x, p.y)?;
        }
        ScriptAction::Down { target } => {
            let p = wait_for_target(session, win, target, step.wait_s)?;
            session.pointer_down(win, p.x, p.y)?;
        }
        ScriptAction::Up { target } => {
            let p = wait_for_target(session, win, target, step.wait_s)?;
            session.pointer_up(win, p.x, p.y)?;
        }
        ScriptAction::Drag { from, to, steps } => {
            let start = wait_for_target(session, win, from, step.wait_s)?;
            let end = wait_for_target(session, win, to, step.wait_s)?;
            session.drag(win, start, end, *steps)?;
        }
        ScriptAction::Scroll { target, dx, dy } => {
            let p = match target {
                ScriptTarget::Point(pt) if pt.x.is_nan() || pt.y.is_nan() => {
                    session.pointer_pos(win)
                }
                other => wait_for_target(session, win, other, step.wait_s)?,
            };
            session.scroll_at(win, p.x, p.y, *dx, *dy)?;
        }
        ScriptAction::Type { text, every } => {
            if let Some(interval) = every
                && *interval > 0.0
            {
                let dt = Duration::from_secs_f64(*interval);
                for ch in text.chars() {
                    let mut buf = [0u8; 4];
                    let s = ch.encode_utf8(&mut buf);
                    session.type_text(win, s)?;
                    session.advance(dt);
                }
            } else {
                session.type_text(win, text)?;
            }
        }
        ScriptAction::Key { key } => {
            let shortcut = resolve_key_shortcut(key);
            session.key(win, &shortcut)?;
        }
        ScriptAction::Paste { text } => {
            session.paste(win, text)?;
        }
        ScriptAction::ImePreedit { text, cursor } => {
            session.ime_preedit(win, text, cursor.map(|(a, b)| a..b))?;
        }
        ScriptAction::ImeCommit { text } => {
            session.ime_commit(win, text)?;
        }
        ScriptAction::Focus { target } => {
            let p = wait_for_target(session, win, target, step.wait_s)?;
            session.click_at(win, p.x, p.y)?;
            let _ = Modifiers::NONE;
        }
        ScriptAction::Wait { target, seconds } => {
            if let Some(t) = target {
                wait_for_target(session, win, t, seconds.or(step.wait_s))?;
            } else if let Some(s) = seconds {
                session.advance(Duration::from_secs_f64((*s).max(0.0)));
            }
        }
        ScriptAction::Settle => {
            session.settle(win)?;
        }
        ScriptAction::Resize { width, height } => {
            session.resize(win, Size::new(*width, *height))?;
        }
        ScriptAction::Scale { scale } => {
            session.set_scale(win, *scale)?;
        }
        ScriptAction::ColorScheme { scheme } => {
            session.set_color_scheme(win, *scheme)?;
        }
        ScriptAction::Snap { path } => {
            session.save_png(win, path)?;
        }
        ScriptAction::Tree { path, format } => {
            let text = if format.eq_ignore_ascii_case("text") {
                session.tree_text(win)?
            } else {
                session.tree_json(win, true)?
            };
            if path.as_os_str() == "-" {
                println!("{text}");
            } else {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        HeadlessError::Io(format!("failed to create {}: {e}", parent.display()))
                    })?;
                }
                std::fs::write(path, text).map_err(|e| {
                    HeadlessError::Io(format!("failed to write {}: {e}", path.display()))
                })?;
            }
        }
        ScriptAction::Lint { json_path } => {
            let report = session.lint(win)?;
            if let Some(path) = json_path {
                let json = crate::tree_json::lint_to_json(&report, true);
                if path.as_os_str() == "-" {
                    println!("{json}");
                } else {
                    std::fs::write(path, json).map_err(|e| {
                        HeadlessError::Io(format!("failed to write {}: {e}", path.display()))
                    })?;
                }
            }
            if !report.is_clean() {
                return Err(HeadlessError::Lint(format!("{report}")));
            }
        }
        ScriptAction::Mark { label } => {
            session.record_mark(label.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_array_and_events_object() {
        let arr = Script::parse(
            r#"[
                {"t": 0.0, "type": "tap", "text": "Add"},
                {"t": 0.1, "type": "key", "name": "s", "cmd": true},
                {"t": 0.2, "type": "type", "text": "hi", "every": 0.05},
                {"t": 0.5, "type": "mark", "label": "done"}
            ]"#,
        )
        .expect("parse array");
        assert_eq!(arr.steps.len(), 4);

        let obj = Script::parse(r#"{"events": [{"key": "save"}]}"#).expect("parse obj");
        assert_eq!(obj.steps.len(), 1);
    }

    #[test]
    fn rejects_non_monotonic_timestamps() {
        let err = Script::parse(r#"[{"t": 1.0, "type": "settle"}, {"t": 0.5, "type": "settle"}]"#)
            .expect_err("must reject backwards t");
        assert!(err.to_string().contains("precedes"));
    }
}
