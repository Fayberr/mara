//! A guided check of Mara on a real desktop: twelve things to try, each with a plain sentence, an
//! answer, and what the program measures by itself. The answers go into a text file beside the
//! program. Nothing is sent, and no setting is changed.
//!
//! The program runs twice: the first process only waits for the second, which has the window. If a
//! step ends the second one, the first notes that and starts it again at the same place.
//!
//! `--steps 1,2,5` asks only for those steps.

#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod frames;
#[path = "../model.rs"]
#[allow(dead_code)]
mod model;
mod record;
mod session;
mod shell;
mod steps;
#[cfg(test)]
mod tests;
mod win;

use frames::Frames;
use mara::prelude::*;
use record::{Record, asked, folders, keep_earlier, write};
use session::{Session, TITLE};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Set for the process with the window; the value says how it draws.
const WITH_WINDOW: &str = "MARA_CHECK_WINDOW";
/// The temporary folder of the first process. The second has one of its own, which goes with it.
const TEMPORARY: &str = "MARA_CHECK_TEMPORARY";
/// What the second process writes before a line for the first.
const STATE: &str = "state:";
const PANIC: &str = "panic:";
const READY: &str = "ready";
/// So often a step may end the program before the first process gives up.
const MOST_STARTS: usize = 20;

fn main() -> mara::Result<()> {
    if let Ok(card) = std::env::var(WITH_WINDOW) {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        let record = Record::unpack(line.trim_end_matches(['\r', '\n']));
        return show_window(record.unwrap_or_default(), card != "processor", true);
    }
    win::quiet_failures();
    let folders = folders();
    keep_earlier(&folders);
    let mut record = match asked(std::env::args().skip(1)) {
        Some(steps) => Record::of(steps),
        None => Record::default(),
    };
    let (mut card, mut unseen) = (true, 0);
    for _ in 0..MOST_STARTS {
        let Some(end) = guard(&mut record, card) else {
            // No second process: then everything in this one.
            return show_window(record, card, false);
        };
        win::unregister_app();
        if end.good {
            break;
        }
        if end.seen {
            unseen = 0;
            let step = record.current.min(record::STEPS - 1);
            record.steps[step].errors.push(end.why);
        } else {
            // It did not even show its window. Perhaps the graphics card is the reason.
            unseen += 1;
            card = false;
            record.set_fact("Start failed", end.why);
        }
        if record.begun() {
            let _ = write(&record.report(&steps::NAMES), &folders);
        }
        if unseen == 2 {
            let _ = write(&record.report(&steps::NAMES), &folders);
            break;
        }
    }
    if record.begun() {
        let _ = write(&record.report(&steps::NAMES), &folders);
    }
    Ok(())
}

struct End {
    good: bool,
    /// The window was there.
    seen: bool,
    why: String,
}

/// Starts the process with the window, keeps what it reports, and returns when it ends. `None` if
/// it cannot be started.
fn guard(record: &mut Record, card: bool) -> Option<End> {
    let temporary = std::env::temp_dir();
    // The web page keeps files while it is shown, and a program that ends cannot take them away.
    let own = temporary.join(format!("mara-desktop-check-{}", std::process::id()));
    std::fs::create_dir_all(&own).ok()?;
    let end = run_window(record, card, &temporary, &own);
    // The browser behind the page may need a moment to end.
    for _ in 0..50 {
        if std::fs::remove_dir_all(&own).is_ok() || !own.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    end
}

fn run_window(record: &mut Record, card: bool, temporary: &Path, own: &Path) -> Option<End> {
    let mut child = Command::new(std::env::current_exe().ok()?)
        .env(TEMPORARY, temporary)
        .envs(["TEMP", "TMP", "TMPDIR"].map(|name| (name, own)))
        .env(WITH_WINDOW, if card { "card" } else { "processor" })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    win::may_come_to_front(child.id());
    if let Some(mut input) = child.stdin.take() {
        let _ = writeln!(input, "{}", record.pack());
    }
    let (mut seen, mut panic) = (false, None);
    let output = BufReader::new(child.stdout.take()?);
    for line in output.lines().map_while(Result::ok) {
        if let Some(state) = line.strip_prefix(STATE) {
            *record = Record::unpack(state).unwrap_or_else(|| record.clone());
        } else if let Some(words) = line.strip_prefix(PANIC) {
            panic = Some(words.to_owned());
        } else if line == READY {
            seen = true;
        }
    }
    let status = child.wait().ok()?;
    let code = status.code().map(|code| format!("{code:#x}"));
    Some(End {
        good: status.success(),
        seen,
        why: panic.unwrap_or_else(|| {
            format!(
                "ended by itself, code {}",
                code.unwrap_or_else(|| "unknown".into())
            )
        }),
    })
}

/// A line for the first process. It may be gone; the window goes on without it.
fn tell(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

#[cfg(windows)]
thread_local! {
    static SNAP_MESSAGES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(windows)]
fn record_snap_message(name: &'static str) {
    SNAP_MESSAGES.with_borrow_mut(|messages| {
        if messages.len() < 128 {
            messages.push(format!("{} {name}", record::now()));
        }
    });
}

fn show_window(record: Record, card: bool, guarded: bool) -> mara::Result<()> {
    if guarded {
        std::panic::set_hook(Box::new(|panic| {
            let what = panic
                .payload_as_str()
                .unwrap_or("no words")
                .replace('\n', " ");
            // Only the file's name: the rest of the path is of the computer that built this.
            let at = panic.location().map_or(String::new(), |at| {
                let file = at.file().rsplit(['/', '\\']).next().unwrap_or_default();
                format!(" ({file}:{})", at.line())
            });
            tell(&format!("{PANIC}{what}{at}"));
        }));
    }
    #[cfg(windows)]
    let snap_variant = mara_platform::configure_snap_probe(
        &std::env::var("MARA_CHECK_SNAP").unwrap_or_default(),
        record_snap_message,
    );
    let (width, height) = win::room().map_or((1120.0, 780.0), |(w, h)| {
        ((w - 48.0).min(1120.0), (h - 48.0).min(780.0))
    });
    let frames = Frames::default();
    let count = frames.clone();
    let first = std::cell::Cell::new(true);
    let window = Window::new(TITLE)
        .size(width, height)
        .min_size(width.min(720.0), height.min(460.0))
        .frameless(true)
        .render_mode(if card {
            RenderMode::LowCpu
        } else {
            RenderMode::LowRam
        })
        .on_after_present(move |frame| {
            count.presented(frame);
            if first.replace(false) && guarded {
                tell(READY);
            }
        });
    App::new()
        .window(window, move |cx| {
            let session = Session::new(cx, record, folders());
            session.fact("Mara", version());
            session.fact("System", win::version());
            session.fact("Graphics cards", win::graphics_cards().join("; "));
            session.fact("Started at", record::now());
            #[cfg(windows)]
            {
                session.fact("Snap variant", snap_variant.into());
                session.fact("Snap mouse messages", "none received".into());
                let mut last = 0;
                cx.interval(std::time::Duration::from_millis(100), move || {
                    SNAP_MESSAGES.with_borrow(|messages| {
                        if messages.len() != last {
                            last = messages.len();
                            session.fact("Snap mouse messages", messages.join(" | "));
                        }
                    });
                });
            }
            if guarded {
                cx.effect(move || {
                    let state = session.record.with(Record::pack);
                    tell(&format!("{STATE}{state}"));
                });
            }
            let drawn = frames.clone();
            cx.timeout(std::time::Duration::from_millis(1500), move || {
                let by = match drawn.backend() {
                    Some(PresentBackend::Gpu) => "the graphics card",
                    Some(PresentBackend::Cpu) => "the processor",
                    None => "nothing yet",
                };
                session.fact("Drawn by", by.into());
            });
            cx.provide_context(frames);
            shell::view(cx, session)
        })
        .run()
}

fn version() -> String {
    // Whoever builds it for somebody else can say which commit it is.
    let commit = option_env!("MARA_COMMIT").map_or(String::new(), |c| format!(", commit {c}"));
    format!("{}{commit}", env!("CARGO_PKG_VERSION"))
}
