//! Interactive JSONL daemon mode, atomic `--control` file polling, and `--snap-on-patch` loop.

use crate::json::{JsonValue, JsonWriter, parse_json};
use crate::script::parse_role;
use crate::tree_json::lint_to_json;
use crate::{HeadlessError, HeadlessSession, Query};
use mara_types::{ColorScheme, Point, Size};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Outcome of executing a single JSON daemon command.
#[derive(Clone, Debug)]
pub struct DaemonReply {
    pub json: String,
    pub quit: bool,
}

/// Runs the interactive JSONL daemon reading stdin and writing stdout.
pub fn run_daemon(
    session: &mut HeadlessSession,
    default_win: usize,
    control_path: Option<&Path>,
) -> Result<(), HeadlessError> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let reader = stdin.lock();
    let writer = stdout.lock();
    run_daemon_io(session, default_win, reader, writer, control_path)
}

/// Testable daemon loop operating over generic `BufRead` and `Write`.
pub fn run_daemon_io<R: BufRead, W: Write>(
    session: &mut HeadlessSession,
    default_win: usize,
    mut reader: R,
    mut writer: W,
    control_path: Option<&Path>,
) -> Result<(), HeadlessError> {
    let mut last_control: Option<String> = None;
    let mut line = String::new();
    loop {
        if let Some(ctrl) = control_path {
            let quit =
                poll_control_file(ctrl, &mut last_control, session, default_win, &mut writer)?;
            if quit {
                return Ok(());
            }
        }
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| HeadlessError::Io(format!("daemon stdin read failed: {e}")))?;
        if n == 0 {
            return Ok(());
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let reply = exec_command_line(session, default_win, trimmed);
        writeln!(writer, "{}", reply.json)
            .and_then(|_| writer.flush())
            .map_err(|e| HeadlessError::Io(format!("daemon stdout write failed: {e}")))?;
        if reply.quit {
            return Ok(());
        }
    }
}

/// Re-renders `snap_path` and `<snap_path>.tree.json` whenever `mara-dev` reports
/// a reload/tweak change or an optional `--control` JSON file updates.
pub fn run_snap_on_patch(
    session: &mut HeadlessSession,
    default_win: usize,
    snap_path: &Path,
    control_path: Option<&Path>,
) -> Result<(), HeadlessError> {
    let tree_path = tree_sidecar_path(snap_path);
    write_patch_outputs(session, default_win, snap_path, &tree_path)?;
    let mut last_control: Option<String> = None;
    let mut sink = std::io::stderr();
    loop {
        let mut dirty = session.poll_dev();
        if let Some(ctrl) = control_path {
            let before = last_control.clone();
            let quit = poll_control_file(ctrl, &mut last_control, session, default_win, &mut sink)?;
            if quit {
                return Ok(());
            }
            if last_control != before {
                dirty = true;
            }
        }
        if dirty {
            session.render_all()?;
            write_patch_outputs(session, default_win, snap_path, &tree_path)?;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn tree_sidecar_path(snap_path: &Path) -> PathBuf {
    let name = snap_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("snap");
    let mut p = snap_path.to_path_buf();
    p.set_file_name(format!("{name}.tree.json"));
    p
}

fn write_patch_outputs(
    session: &mut HeadlessSession,
    win: usize,
    snap_path: &Path,
    tree_path: &Path,
) -> Result<(), HeadlessError> {
    let tmp_png = snap_path.with_extension("png.tmp");
    session.save_png(win, &tmp_png)?;
    std::fs::rename(&tmp_png, snap_path).map_err(|e| {
        HeadlessError::Io(format!(
            "failed to rename {} -> {}: {e}",
            tmp_png.display(),
            snap_path.display()
        ))
    })?;
    let tree_json = session.tree_json(win, true)?;
    let tmp_tree = tree_path.with_extension("json.tmp");
    std::fs::write(&tmp_tree, tree_json)
        .map_err(|e| HeadlessError::Io(format!("failed to write {}: {e}", tmp_tree.display())))?;
    std::fs::rename(&tmp_tree, tree_path).map_err(|e| {
        HeadlessError::Io(format!(
            "failed to rename {} -> {}: {e}",
            tmp_tree.display(),
            tree_path.display()
        ))
    })?;
    Ok(())
}

fn poll_control_file<W: Write>(
    path: &Path,
    last_content: &mut Option<String>,
    session: &mut HeadlessSession,
    default_win: usize,
    writer: &mut W,
) -> Result<bool, HeadlessError> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(false);
    };
    let trimmed = text.trim();
    if trimmed.is_empty() || last_content.as_deref() == Some(trimmed) {
        return Ok(false);
    }
    *last_content = Some(trimmed.to_string());
    let val = match parse_json(trimmed) {
        Ok(v) => v,
        Err(e) => {
            let reply = err_reply(None, &e.to_string());
            let _ = writeln!(writer, "{reply}").and_then(|_| writer.flush());
            return Ok(false);
        }
    };
    let cmds: &[JsonValue] = if let Some(arr) = val.as_array() {
        arr
    } else {
        std::slice::from_ref(&val)
    };
    for cmd in cmds {
        let reply = exec_command(session, default_win, cmd);
        let _ = writeln!(writer, "{}", reply.json).and_then(|_| writer.flush());
        if reply.quit {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Parses and executes one JSON command line, returning a compact JSON reply.
pub fn exec_command_line(
    session: &mut HeadlessSession,
    default_win: usize,
    line: &str,
) -> DaemonReply {
    match parse_json(line) {
        Ok(val) => exec_command(session, default_win, &val),
        Err(e) => DaemonReply {
            json: err_reply(None, &e.to_string()),
            quit: false,
        },
    }
}

/// Executes one parsed JSON daemon command.
pub fn exec_command(
    session: &mut HeadlessSession,
    default_win: usize,
    cmd: &JsonValue,
) -> DaemonReply {
    let id = cmd.get("id");
    let op = cmd
        .get_str("cmd")
        .or_else(|| cmd.get_str("type"))
        .unwrap_or("");
    let win = match cmd.get("window") {
        Some(JsonValue::String(s)) => match session.resolve_window(s) {
            Ok(i) => i,
            Err(e) => {
                return DaemonReply {
                    json: err_reply(id, &e.to_string()),
                    quit: false,
                };
            }
        },
        Some(JsonValue::Number(n)) => *n as usize,
        _ => default_win,
    };

    let result = match op {
        "quit" | "exit" => {
            let mut w = ok_writer(id);
            w.key("quit");
            w.bool(true);
            w.end_object();
            return DaemonReply {
                json: w.finish(),
                quit: true,
            };
        }
        "snap" => (|| {
            let path = cmd
                .get_str("path")
                .ok_or_else(|| HeadlessError::InvalidArg("snap requires \"path\"".into()))?;
            session.save_png(win, Path::new(path))?;
            let mut w = ok_writer(id);
            w.key("path");
            w.str(path);
            w.key("frame");
            w.u64(session.frame_count(win));
            w.key("time_ms");
            w.f64((session.elapsed_ms() * 1000.0).round() / 1000.0);
            w.end_object();
            Ok(w.finish())
        })(),
        "tree" => (|| {
            let format = cmd.get_str("format").unwrap_or("json");
            let mut w = ok_writer(id);
            if format.eq_ignore_ascii_case("text") {
                w.key("tree");
                w.str(&session.tree_text(win)?);
            } else {
                let raw = session.tree_json(win, false)?;
                let parsed = parse_json(&raw).map_err(|e| HeadlessError::Io(e.to_string()))?;
                w.key("tree");
                w.value(&parsed);
            }
            w.end_object();
            Ok(w.finish())
        })(),
        "lint" => (|| {
            let report = session.lint(win)?;
            let raw = lint_to_json(&report, false);
            let parsed = parse_json(&raw).map_err(|e| HeadlessError::Io(e.to_string()))?;
            let mut w = ok_writer(id);
            w.key("lint");
            w.value(&parsed);
            w.end_object();
            Ok(w.finish())
        })(),
        "list_windows" => {
            let mut w = ok_writer(id);
            w.key("windows");
            w.begin_array();
            for (idx, wid, title, size, scale) in session.list_windows() {
                w.begin_object();
                w.key("index");
                w.u64(idx as u64);
                w.key("id");
                w.u64(wid);
                w.key("title");
                w.str(&title);
                w.key("width");
                w.f32(size.width);
                w.key("height");
                w.f32(size.height);
                w.key("scale");
                w.f32(scale);
                w.end_object();
            }
            w.end_array();
            w.end_object();
            Ok(w.finish())
        }
        "tap" | "click" => (|| {
            let p = resolve_cmd_point(session, win, cmd)?;
            session.click_at(win, p.x, p.y)?;
            Ok(simple_ok(id, session, win))
        })(),
        "double_click" => (|| {
            let p = resolve_cmd_point(session, win, cmd)?;
            session.double_click_at(win, p.x, p.y)?;
            Ok(simple_ok(id, session, win))
        })(),
        "right_click" => (|| {
            let p = resolve_cmd_point(session, win, cmd)?;
            session.right_click_at(win, p.x, p.y)?;
            Ok(simple_ok(id, session, win))
        })(),
        "move" | "hover" => (|| {
            let p = resolve_cmd_point(session, win, cmd)?;
            session.move_to(win, p.x, p.y)?;
            Ok(simple_ok(id, session, win))
        })(),
        "drag" => (|| {
            let from = if let Some(f) = cmd.get("from") {
                resolve_cmd_point(session, win, f)?
            } else {
                resolve_cmd_point(session, win, cmd)?
            };
            let to = if let Some(t) = cmd.get("to") {
                resolve_cmd_point(session, win, t)?
            } else if let (Some(x), Some(y)) = (cmd.get_f32("to_x"), cmd.get_f32("to_y")) {
                Point::new(x, y)
            } else {
                return Err(HeadlessError::InvalidArg(
                    "drag requires \"to\" or \"to_x\"/\"to_y\"".into(),
                ));
            };
            let steps = cmd.get_u64("steps").unwrap_or(8).max(1) as u32;
            session.drag(win, from, to, steps)?;
            Ok(simple_ok(id, session, win))
        })(),
        "scroll" | "wheel" => (|| {
            let p =
                resolve_cmd_point(session, win, cmd).unwrap_or_else(|_| session.pointer_pos(win));
            let dx = cmd.get_f32("dx").unwrap_or(0.0);
            let dy = cmd
                .get_f32("dy")
                .or_else(|| cmd.get_f32("delta"))
                .unwrap_or(0.0);
            session.scroll_at(win, p.x, p.y, dx, dy)?;
            Ok(simple_ok(id, session, win))
        })(),
        "type" => (|| {
            let text = cmd
                .get_str("text")
                .ok_or_else(|| HeadlessError::InvalidArg("type requires \"text\"".into()))?;
            session.type_text(win, text)?;
            Ok(simple_ok(id, session, win))
        })(),
        "key" => (|| {
            let sc = cmd
                .get_str("shortcut")
                .or_else(|| cmd.get_str("key"))
                .or_else(|| cmd.get_str("name"))
                .ok_or_else(|| {
                    HeadlessError::InvalidArg("key requires \"shortcut\" or \"name\"".into())
                })?;
            session.key(win, sc)?;
            Ok(simple_ok(id, session, win))
        })(),
        "paste" => (|| {
            let text = cmd
                .get_str("text")
                .ok_or_else(|| HeadlessError::InvalidArg("paste requires \"text\"".into()))?;
            session.paste(win, text)?;
            Ok(simple_ok(id, session, win))
        })(),
        "advance" => {
            let ms = cmd
                .get_f64("ms")
                .or_else(|| cmd.get_f64("seconds").map(|s| s * 1000.0))
                .or_else(|| cmd.get_f64("s").map(|s| s * 1000.0))
                .unwrap_or(16.667);
            session.advance(Duration::from_secs_f64((ms / 1000.0).max(0.0)));
            Ok(simple_ok(id, session, win))
        }
        "settle" => (|| {
            session.settle(win)?;
            Ok(simple_ok(id, session, win))
        })(),
        "resize" => (|| {
            let w = cmd
                .get_f32("width")
                .or_else(|| cmd.get_f32("w"))
                .ok_or_else(|| HeadlessError::InvalidArg("resize requires \"width\"".into()))?;
            let h = cmd
                .get_f32("height")
                .or_else(|| cmd.get_f32("h"))
                .ok_or_else(|| HeadlessError::InvalidArg("resize requires \"height\"".into()))?;
            session.resize(win, Size::new(w, h))?;
            Ok(simple_ok(id, session, win))
        })(),
        "scale" => (|| {
            let s = cmd
                .get_f32("scale")
                .or_else(|| cmd.get_f32("value"))
                .ok_or_else(|| HeadlessError::InvalidArg("scale requires \"scale\"".into()))?;
            session.set_scale(win, s)?;
            Ok(simple_ok(id, session, win))
        })(),
        "color_scheme" => (|| {
            let s = cmd
                .get_str("scheme")
                .or_else(|| cmd.get_str("value"))
                .ok_or_else(|| {
                    HeadlessError::InvalidArg("color_scheme requires \"scheme\"".into())
                })?;
            let scheme = match s.to_ascii_lowercase().as_str() {
                "light" => ColorScheme::Light,
                "dark" => ColorScheme::Dark,
                other => {
                    return Err(HeadlessError::InvalidArg(format!(
                        "invalid color_scheme {other:?}"
                    )));
                }
            };
            session.set_color_scheme(win, scheme)?;
            Ok(simple_ok(id, session, win))
        })(),
        other => Err(HeadlessError::InvalidArg(format!(
            "unknown daemon command {other:?}"
        ))),
    };

    let _ = Instant::now();
    match result {
        Ok(json) => DaemonReply { json, quit: false },
        Err(e) => DaemonReply {
            json: err_reply(id, &e.to_string()),
            quit: false,
        },
    }
}

fn resolve_cmd_point(
    session: &HeadlessSession,
    win: usize,
    cmd: &JsonValue,
) -> Result<Point, HeadlessError> {
    if let Some(tid) = cmd.get_str("test_id").or_else(|| cmd.get_str("key")) {
        return session.target_center(win, &Query::test_id(tid));
    }
    if let Some(text) = cmd.get_str("text") {
        return session.target_center(win, &Query::text(text));
    }
    if let Some(needle) = cmd.get_str("text_contains") {
        return session.target_center(win, &Query::text_contains(needle));
    }
    if let Some(r) = cmd.get_str("role") {
        let role = parse_role(r).map_err(HeadlessError::InvalidArg)?;
        let q = match cmd.get_str("name") {
            Some(n) => Query::role_name(role, n),
            None => Query::role(role),
        };
        return session.target_center(win, &q);
    }
    if let (Some(x), Some(y)) = (cmd.get_f32("x"), cmd.get_f32("y")) {
        return Ok(Point::new(x, y));
    }
    Err(HeadlessError::InvalidArg(
        "command requires target (test_id, key, text, text_contains, role, or x/y)".into(),
    ))
}

fn ok_writer(id: Option<&JsonValue>) -> JsonWriter {
    let mut w = JsonWriter::compact();
    w.begin_object();
    if let Some(v) = id {
        w.key("id");
        w.value(v);
    }
    w.key("ok");
    w.bool(true);
    w
}

fn simple_ok(id: Option<&JsonValue>, session: &HeadlessSession, win: usize) -> String {
    let mut w = ok_writer(id);
    w.key("frame");
    w.u64(session.frame_count(win));
    w.key("time_ms");
    w.f64((session.elapsed_ms() * 1000.0).round() / 1000.0);
    w.key("windows");
    w.u64(session.window_count() as u64);
    w.end_object();
    w.finish()
}

fn err_reply(id: Option<&JsonValue>, msg: &str) -> String {
    let mut w = JsonWriter::compact();
    w.begin_object();
    if let Some(v) = id {
        w.key("id");
        w.value(v);
    }
    w.key("ok");
    w.bool(false);
    w.key("error");
    w.str(msg);
    w.end_object();
    w.finish()
}
