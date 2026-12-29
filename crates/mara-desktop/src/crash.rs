//! Panic hook and readable crash report storage.
//!
//! Writes small plain-text reports containing version, OS, architecture, thread,
//! panic location/message, and backtrace (no user content or environment dump).
//! On the next launch, apps call [`pending_reports`] to offer sending or
//! clearing them.
//!
//! Note: POSIX fatal signals (`SIGSEGV`, `SIGABRT`, ...) are not formatted with
//! `std::backtrace::Backtrace` because backtrace capture and heap allocation
//! are not async-signal-safe.

use crate::Result;
use std::backtrace::Backtrace;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Configuration for [`install_hook`].
#[derive(Clone, Debug)]
pub struct CrashConfig {
    /// Human-readable application name.
    pub app_name: String,
    /// Application version string (for example `env!("CARGO_PKG_VERSION")`).
    pub version: String,
    /// Directory where crash reports are stored.
    pub dir: PathBuf,
    /// Maximum number of retained reports; oldest are pruned after writing.
    pub max_reports: usize,
}

impl CrashConfig {
    /// Creates a config with sensible defaults (`max_reports = 10`).
    pub fn new(
        app_name: impl Into<String>,
        version: impl Into<String>,
        dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            app_name: app_name.into(),
            version: version.into(),
            dir: dir.into(),
            max_reports: 10,
        }
    }
}

/// A saved crash report loaded on the next launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashReport {
    /// Path to the report file on disk.
    pub path: PathBuf,
    /// Full human-readable report contents.
    pub contents: String,
}

/// Metadata captured for a single crash report.
#[derive(Clone, Debug)]
pub struct CrashRecord<'a> {
    /// Application name.
    pub app_name: &'a str,
    /// Application version.
    pub version: &'a str,
    /// Thread name where the panic happened.
    pub thread: &'a str,
    /// Optional `file:line:column` location.
    pub location: Option<String>,
    /// Panic message text.
    pub message: &'a str,
    /// Captured backtrace text.
    pub backtrace: &'a str,
    /// Unix epoch timestamp in seconds.
    pub timestamp_secs: u64,
}

static ACTIVE_CONFIG: OnceLock<Arc<CrashConfig>> = OnceLock::new();

/// Formats a readable crash report containing no user content, no environment
/// variables, and with the user's home directory shortened to `~`.
pub fn format_report(record: &CrashRecord<'_>) -> String {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|h| h.to_string_lossy().into_owned());
    let shorten = |s: &str| -> String {
        match &home {
            Some(h) if !h.is_empty() && h != "/" => shorten_home(s, h),
            _ => s.to_string(),
        }
    };
    let loc = shorten(record.location.as_deref().unwrap_or("unknown"));
    let msg = shorten(record.message);
    let bt = shorten(record.backtrace);
    format!(
        "Crash report\n\
         App: {app}\n\
         Version: {ver}\n\
         OS: {os} ({arch})\n\
         Timestamp: {ts}\n\
         Thread: {thread}\n\
         Location: {loc}\n\
         Message: {msg}\n\n\
         Backtrace:\n{bt}\n",
        app = record.app_name,
        ver = record.version,
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        ts = record.timestamp_secs,
        thread = record.thread,
    )
}

/// Replaces occurrences of `home` prefix (both `/` and `\` variants) with `~`.
pub fn shorten_home(text: &str, home: &str) -> String {
    let trimmed = home.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return text.to_string();
    }
    let out = text.replace(trimmed, "~");
    let alt = trimmed.replace('\\', "/");
    if alt != trimmed {
        out.replace(&alt, "~")
    } else {
        out
    }
}

/// Installs the global panic hook while preserving any previous hook.
///
/// Calling this more than once updates no hook state after the first install.
pub fn install_hook(config: CrashConfig) {
    let cfg = Arc::new(config);
    if ACTIVE_CONFIG.set(Arc::clone(&cfg)).is_err() {
        return;
    }
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let bt = Backtrace::force_capture().to_string();
        let record = CrashRecord {
            app_name: &cfg.app_name,
            version: &cfg.version,
            thread: &thread,
            location,
            message: &message,
            backtrace: &bt,
            timestamp_secs: now_secs(),
        };
        let _ = write_report(&cfg, &record);
        prev(info);
    }));
}

/// Writes a crash report atomically into `config.dir` and prunes old reports.
pub fn write_report(config: &CrashConfig, record: &CrashRecord<'_>) -> Result<PathBuf> {
    fs::create_dir_all(&config.dir)?;
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let file_name = format!("crash-{}-{pid}-{nanos:09}.txt", record.timestamp_secs);
    let final_path = config.dir.join(file_name);
    let tmp_path = final_path.with_extension("txt.tmp");
    let body = format_report(record);
    fs::write(&tmp_path, body)?;
    fs::rename(&tmp_path, &final_path)?;
    prune_reports(&config.dir, config.max_reports)?;
    Ok(final_path)
}

/// Returns all pending crash reports in `dir`, newest first.
pub fn pending_reports(dir: &Path) -> Result<Vec<CrashReport>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        if path.extension().and_then(|e| e.to_str()) != Some("txt") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if !name.starts_with("crash-") {
            continue;
        }
        let contents = fs::read_to_string(&path)?;
        entries.push(CrashReport { path, contents });
    }
    entries.sort_by(|a, b| b.path.cmp(&a.path));
    Ok(entries)
}

/// Deletes a single crash report after the user accepts or dismisses it.
pub fn dismiss_report(report: &CrashReport) -> Result<()> {
    match fs::remove_file(&report.path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Removes all crash reports in `dir`.
pub fn clear_reports(dir: &Path) -> Result<()> {
    for report in pending_reports(dir)? {
        dismiss_report(&report)?;
    }
    Ok(())
}

fn prune_reports(dir: &Path, max_reports: usize) -> Result<()> {
    let reports = pending_reports(dir)?;
    if max_reports == 0 {
        for r in reports {
            dismiss_report(&r)?;
        }
        return Ok(());
    }
    for r in reports.into_iter().skip(max_reports) {
        dismiss_report(&r)?;
    }
    Ok(())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mara-desktop-crash-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn write_list_prune_and_dismiss_reports() {
        let dir = temp_dir("lifecycle");
        let cfg = CrashConfig {
            app_name: "Demo".into(),
            version: "1.2.3".into(),
            dir: dir.clone(),
            max_reports: 2,
        };
        for i in 0..4u64 {
            let rec = CrashRecord {
                app_name: &cfg.app_name,
                version: &cfg.version,
                thread: "main",
                location: Some(format!("src/main.rs:{}:5", 10 + i)),
                message: "boom",
                backtrace: "   0: demo::main",
                timestamp_secs: 1_700_000_000 + i,
            };
            write_report(&cfg, &rec).expect("write report");
        }
        let reports = pending_reports(&dir).expect("pending");
        assert_eq!(reports.len(), 2);
        assert!(reports[0].contents.contains("App: Demo"));
        assert!(reports[0].contents.contains("Version: 1.2.3"));
        assert!(reports[0].contents.contains("Message: boom"));
        assert!(reports[0].contents.contains("Backtrace:"));
        assert!(
            reports[0]
                .contents
                .contains("1_700_000_003".replace('_', "").as_str())
        );

        dismiss_report(&reports[0]).expect("dismiss");
        assert_eq!(pending_reports(&dir).expect("after dismiss").len(), 1);
        clear_reports(&dir).expect("clear");
        assert!(pending_reports(&dir).expect("after clear").is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn report_shortens_home_path_and_excludes_env_vars() {
        assert_eq!(
            shorten_home("/home/alice/projects/app/src/main.rs", "/home/alice"),
            "~/projects/app/src/main.rs"
        );
        assert_eq!(
            shorten_home(r"C:\Users\Alice\app\main.rs", r"C:\Users\Alice"),
            r"~\app\main.rs"
        );
        assert_eq!(
            shorten_home("C:/Users/Alice/app/main.rs", r"C:\Users\Alice"),
            "~/app/main.rs"
        );

        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| "/home/alice".into());
        let rec = CrashRecord {
            app_name: "Demo",
            version: "0.1.0",
            thread: "main",
            location: Some(format!("{home}/app/src/main.rs:12:3")),
            message: "panic near config",
            backtrace: "   0: demo::run",
            timestamp_secs: 1_700_000_000,
        };
        let text = format_report(&rec);
        if home != "/" && !home.is_empty() {
            assert!(!text.contains(&home), "raw home leaked:\n{text}");
            assert!(text.contains("~/app/src/main.rs:12:3"), "got:\n{text}");
        }
        assert!(!text.contains("PATH="));
        assert!(!text.contains("HOME="));
    }
}
