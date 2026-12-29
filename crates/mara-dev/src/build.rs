//! CLI options, cargo metadata discovery, and building with JSON diagnostics.

use crate::json::{self, Value};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Options for `mara-dev run`.
#[derive(Clone, Debug, Default)]
pub(crate) struct RunConfig {
    pub package: Option<String>,
    pub bin: Option<String>,
    pub example: Option<String>,
    pub features: Vec<String>,
    pub all_features: bool,
    pub no_default_features: bool,
    pub release: bool,
    pub profile: Option<String>,
    pub target: Option<String>,
    pub manifest_path: Option<PathBuf>,
    pub watch_dirs: Vec<PathBuf>,
    pub poll: bool,
    pub auto_dev_feature: bool,
    pub app_args: Vec<String>,
}

/// Help text printed for `-h`/`--help` or invalid invocations.
pub(crate) const USAGE: &str = "\
Usage: mara-dev run [options] [-- <app args>...]

Options:
  -p, --package <name>     Package to build and run
      --bin <name>         Binary target to run
      --example <name>     Example target to run
      --features <list>    Comma-separated features to enable
      --all-features       Enable all features
      --no-default-features  Disable default features
      --profile <name>     Cargo build profile
      --release            Build in release mode
      --target <triple>    Target triple
      --manifest-path <p>  Path to Cargo.toml
      --watch <dir>        Extra directory to watch (repeatable)
      --poll               Force polling file watcher
      --no-dev-feature     Do not automatically add the `dev` feature
  -h, --help               Show this help
";

impl RunConfig {
    /// Parses `mara-dev` command-line arguments (excluding `argv[0]`).
    pub(crate) fn parse(
        args: impl IntoIterator<Item = String>,
    ) -> Result<Option<RunConfig>, String> {
        let mut iter = args.into_iter();
        let Some(cmd) = iter.next() else {
            return Ok(None);
        };
        if matches!(cmd.as_str(), "-h" | "--help" | "help") {
            return Ok(None);
        }
        if cmd != "run" {
            return Err(format!("unknown subcommand `{cmd}`\n\n{USAGE}"));
        }

        let mut cfg = RunConfig {
            auto_dev_feature: true,
            ..RunConfig::default()
        };
        while let Some(arg) = iter.next() {
            if arg == "--" {
                cfg.app_args.extend(iter);
                break;
            }
            let take = |iter: &mut dyn Iterator<Item = String>, flag: &str| {
                iter.next()
                    .ok_or_else(|| format!("missing value for {flag}"))
            };
            match arg.as_str() {
                "-h" | "--help" => return Ok(None),
                "-p" | "--package" => cfg.package = Some(take(&mut iter, &arg)?),
                "--bin" => cfg.bin = Some(take(&mut iter, &arg)?),
                "--example" => cfg.example = Some(take(&mut iter, &arg)?),
                "--features" => {
                    let list = take(&mut iter, &arg)?;
                    cfg.features.extend(
                        list.split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string),
                    );
                }
                "--all-features" => cfg.all_features = true,
                "--no-default-features" => cfg.no_default_features = true,
                "--release" => cfg.release = true,
                "--profile" => cfg.profile = Some(take(&mut iter, &arg)?),
                "--target" => cfg.target = Some(take(&mut iter, &arg)?),
                "--manifest-path" => {
                    cfg.manifest_path = Some(PathBuf::from(take(&mut iter, &arg)?))
                }
                "--watch" => cfg.watch_dirs.push(PathBuf::from(take(&mut iter, &arg)?)),
                "--poll" => cfg.poll = true,
                "--no-dev-feature" => cfg.auto_dev_feature = false,
                other if other.starts_with("-p") && other.len() > 2 => {
                    cfg.package = Some(other[2..].to_string());
                }
                other => {
                    if let Some(val) = other.strip_prefix("--package=") {
                        cfg.package = Some(val.to_string());
                    } else if let Some(val) = other.strip_prefix("--bin=") {
                        cfg.bin = Some(val.to_string());
                    } else if let Some(val) = other.strip_prefix("--example=") {
                        cfg.example = Some(val.to_string());
                    } else if let Some(val) = other.strip_prefix("--features=") {
                        cfg.features.extend(
                            val.split(',')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string),
                        );
                    } else if let Some(val) = other.strip_prefix("--profile=") {
                        cfg.profile = Some(val.to_string());
                    } else if let Some(val) = other.strip_prefix("--target=") {
                        cfg.target = Some(val.to_string());
                    } else if let Some(val) = other.strip_prefix("--manifest-path=") {
                        cfg.manifest_path = Some(PathBuf::from(val));
                    } else if let Some(val) = other.strip_prefix("--watch=") {
                        cfg.watch_dirs.push(PathBuf::from(val));
                    } else {
                        return Err(format!("unknown option `{other}`\n\n{USAGE}"));
                    }
                }
            }
        }
        if cfg.bin.is_some() && cfg.example.is_some() {
            return Err("cannot pass both --bin and --example".to_string());
        }
        Ok(Some(cfg))
    }
}

/// Information gathered once from `cargo metadata`.
#[derive(Clone, Debug)]
pub(crate) struct WorkspaceInfo {
    pub workspace_root: PathBuf,
    pub target_directory: PathBuf,
    pub package_name: Option<String>,
    pub package_has_dev_feature: bool,
}

impl WorkspaceInfo {
    /// Reads workspace root, target dir, and whether the selected package has a
    /// `dev` feature. Falls back gracefully if metadata fails? No, returns the
    /// cargo error clearly.
    pub(crate) fn discover(cfg: &RunConfig) -> Result<WorkspaceInfo, String> {
        let mut cmd = cargo_command();
        cmd.args(["metadata", "--no-deps", "--format-version", "1"]);
        if let Some(manifest) = &cfg.manifest_path {
            cmd.arg("--manifest-path").arg(manifest);
        }
        let output = cmd
            .output()
            .map_err(|e| format!("failed to run cargo metadata: {e}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("cargo metadata failed:\n{}", stderr.trim()));
        }
        let stdout = String::from_utf8(output.stdout)
            .map_err(|e| format!("cargo metadata output is not UTF-8: {e}"))?;
        let doc = json::parse(&stdout).ok_or("failed to parse cargo metadata JSON")?;
        let workspace_root = doc
            .get("workspace_root")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .ok_or("cargo metadata missing workspace_root")?;
        let target_directory = doc
            .get("target_directory")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .ok_or("cargo metadata missing target_directory")?;

        let packages = doc.get("packages").and_then(Value::as_array).unwrap_or(&[]);
        let cwd = std::env::current_dir().ok();
        let selected = if let Some(name) = &cfg.package {
            packages
                .iter()
                .find(|p| p.get("name").and_then(Value::as_str) == Some(name.as_str()))
        } else if let Some(manifest) = &cfg.manifest_path {
            let canonical = manifest.canonicalize().ok();
            packages.iter().find(|p| {
                let Some(path) = p.get("manifest_path").and_then(Value::as_str) else {
                    return false;
                };
                Path::new(path).canonicalize().ok() == canonical
            })
        } else {
            // Prefer the package containing the current directory, else the only one.
            cwd.as_deref()
                .and_then(|dir| {
                    packages.iter().find(|p| {
                        p.get("manifest_path")
                            .and_then(Value::as_str)
                            .and_then(|mp| Path::new(mp).parent())
                            .is_some_and(|pd| dir.starts_with(pd))
                    })
                })
                .or_else(|| (packages.len() == 1).then(|| &packages[0]))
        };

        let (package_name, package_has_dev_feature) = match selected {
            Some(pkg) => {
                let name = pkg.get("name").and_then(Value::as_str).map(str::to_string);
                let has_dev = pkg
                    .get("features")
                    .and_then(Value::as_object)
                    .is_some_and(|f| f.contains_key("dev"));
                (name, has_dev)
            }
            None => (cfg.package.clone(), false),
        };

        Ok(WorkspaceInfo {
            workspace_root,
            target_directory,
            package_name,
            package_has_dev_feature,
        })
    }

    /// Directories to watch recursively.
    pub(crate) fn watch_roots(&self, cfg: &RunConfig) -> Vec<PathBuf> {
        let mut roots = vec![self.workspace_root.clone()];
        for dir in &cfg.watch_dirs {
            let path = if dir.is_absolute() {
                dir.clone()
            } else {
                self.workspace_root.join(dir)
            };
            if !roots.contains(&path) {
                roots.push(path);
            }
        }
        roots
    }

    /// Directories the watcher must ignore.
    pub(crate) fn skip_dirs(&self) -> Vec<PathBuf> {
        vec![self.target_directory.clone()]
    }
}

/// A readable error extracted from a failed build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BuildError {
    pub title: String,
    pub body: String,
}

/// Result of one `cargo build` attempt.
#[derive(Clone, Debug)]
pub(crate) enum BuildOutcome {
    Ok(PathBuf),
    Err(BuildError),
    Cancelled,
}

/// Returns a `Command` pointing at `MARA_DEV_CARGO` or plain `cargo`.
pub(crate) fn cargo_command() -> Command {
    let bin = std::env::var_os("MARA_DEV_CARGO").unwrap_or_else(|| "cargo".into());
    Command::new(bin)
}

/// Runs `cargo build --message-format=json`, honoring `cancel`.
pub(crate) fn run_build(
    cfg: &RunConfig,
    info: &WorkspaceInfo,
    cancel: &Arc<AtomicBool>,
) -> BuildOutcome {
    let mut cmd = cargo_command();
    cmd.args(["build", "--message-format=json"]);
    if let Some(manifest) = &cfg.manifest_path {
        cmd.arg("--manifest-path").arg(manifest);
    }
    if let Some(pkg) = &cfg.package {
        cmd.arg("-p").arg(pkg);
    }
    if let Some(bin) = &cfg.bin {
        cmd.arg("--bin").arg(bin);
    }
    if let Some(example) = &cfg.example {
        cmd.arg("--example").arg(example);
    }
    if cfg.no_default_features {
        cmd.arg("--no-default-features");
    }
    if cfg.all_features {
        cmd.arg("--all-features");
    } else {
        let mut features = cfg.features.clone();
        if cfg.auto_dev_feature
            && info.package_has_dev_feature
            && !features.iter().any(|f| f == "dev")
        {
            features.push("dev".to_string());
        }
        if !features.is_empty() {
            cmd.arg("--features").arg(features.join(","));
        }
    }
    if cfg.release {
        cmd.arg("--release");
    }
    if let Some(profile) = &cfg.profile {
        cmd.arg("--profile").arg(profile);
    }
    if let Some(target) = &cfg.target {
        cmd.arg("--target").arg(target);
    }

    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            return BuildOutcome::Err(BuildError {
                title: "Could not start cargo".to_string(),
                body: err.to_string(),
            });
        }
    };

    let stderr_handle = child.stderr.take().map(|err| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let mut reader = BufReader::new(err);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                eprint!("{line}");
                if text.len() < 16 * 1024 {
                    text.push_str(&line);
                }
                line.clear();
            }
            text
        })
    });

    let mut executable: Option<PathBuf> = None;
    let mut fallback_exe: Option<PathBuf> = None;
    let mut first_error: Option<BuildError> = None;
    let mut extra_errors: usize = 0;

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = stderr_handle {
                    let _ = h.join();
                }
                return BuildOutcome::Cancelled;
            }
            let Ok(line) = line else {
                break;
            };
            let Some(msg) = json::parse(&line) else {
                continue;
            };
            match msg.get("reason").and_then(Value::as_str) {
                Some("compiler-artifact") => {
                    if let Some(exe) = msg.get("executable").and_then(Value::as_str) {
                        if matches_target(&msg, cfg, info) {
                            executable = Some(PathBuf::from(exe));
                        } else if fallback_exe.is_none() {
                            fallback_exe = Some(PathBuf::from(exe));
                        }
                    }
                }
                Some("compiler-message") => {
                    let Some(inner) = msg.get("message") else {
                        continue;
                    };
                    let level = inner.get("level").and_then(Value::as_str).unwrap_or("");
                    let rendered = inner.get("rendered").and_then(Value::as_str).unwrap_or("");
                    if !rendered.is_empty() && matches!(level, "error" | "warning") {
                        eprint!("{rendered}");
                    }
                    if level == "error" {
                        if first_error.is_none() {
                            first_error = Some(extract_error(inner, rendered));
                        } else {
                            extra_errors += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let status = match wait_with_cancel(&mut child, cancel) {
        Some(status) => status,
        None => {
            if let Some(h) = stderr_handle {
                let _ = h.join();
            }
            return BuildOutcome::Cancelled;
        }
    };
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if status.success() {
        if let Some(exe) = executable.or(fallback_exe) {
            return BuildOutcome::Ok(exe);
        }
        return BuildOutcome::Err(BuildError {
            title: "Build succeeded but produced no executable".to_string(),
            body: "Pass --bin <name> or --example <name> to choose what to run.".to_string(),
        });
    }

    if let Some(mut err) = first_error {
        if extra_errors > 0 {
            err.body
                .push_str(&format!("\n\n({extra_errors} more error(s))"));
        }
        return BuildOutcome::Err(err);
    }
    let body = if stderr.trim().is_empty() {
        format!("cargo exited with {status}")
    } else {
        stderr.trim().to_string()
    };
    BuildOutcome::Err(BuildError {
        title: format!("Build failed ({status})"),
        body,
    })
}

fn wait_with_cancel(
    child: &mut std::process::Child,
    cancel: &Arc<AtomicBool>,
) -> Option<std::process::ExitStatus> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => return None,
        }
    }
}

fn matches_target(msg: &Value, cfg: &RunConfig, info: &WorkspaceInfo) -> bool {
    let Some(target) = msg.get("target") else {
        return false;
    };
    let name = target.get("name").and_then(Value::as_str);
    let kinds = target.get("kind").and_then(Value::as_array);
    let has_kind =
        |wanted: &str| kinds.is_some_and(|ks| ks.iter().any(|k| k.as_str() == Some(wanted)));
    if let Some(wanted) = &cfg.example {
        return has_kind("example") && name == Some(wanted.as_str());
    }
    if let Some(wanted) = &cfg.bin {
        return has_kind("bin") && name == Some(wanted.as_str());
    }
    if has_kind("bin") {
        if let Some(pkg) = &info.package_name {
            return name == Some(pkg.as_str());
        }
        return true;
    }
    false
}

/// Builds a compact title (`file:line: summary`) and plain-text body from a
/// cargo `compiler-message.message` JSON object.
pub(crate) fn extract_error(inner: &Value, rendered: &str) -> BuildError {
    let message = inner
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("compiler error");
    let primary_span = inner
        .get("spans")
        .and_then(Value::as_array)
        .and_then(|spans| {
            spans
                .iter()
                .find(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true))
                .or_else(|| spans.first())
        });
    let title = match primary_span {
        Some(span) => {
            let file = span.get("file_name").and_then(Value::as_str).unwrap_or("");
            let line = span.get("line_start").and_then(Value::as_u64);
            match (file.is_empty(), line) {
                (false, Some(line)) => format!("{file}:{line}: {message}"),
                (false, None) => format!("{file}: {message}"),
                _ => message.to_string(),
            }
        }
        None => message.to_string(),
    };
    let body = if rendered.trim().is_empty() {
        message.to_string()
    } else {
        rendered.trim().to_string()
    };
    BuildError { title, body }
}

/// Reads a bounded tail of a child process's stderr while forwarding it to ours.
pub(crate) fn tee_stderr(mut err: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        const LIMIT: usize = 32 * 1024;
        let mut buf = [0u8; 4096];
        let mut kept = Vec::new();
        loop {
            let n = match err.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            use std::io::Write;
            let _ = std::io::stderr().write_all(&buf[..n]);
            kept.extend_from_slice(&buf[..n]);
            if kept.len() > LIMIT {
                let drop_len = kept.len() - LIMIT;
                kept.drain(..drop_len);
            }
        }
        String::from_utf8_lossy(&kept).into_owned()
    })
}

/// Extracts the most useful panic or error message from captured stderr.
pub(crate) fn panic_from_stderr(stderr: &str) -> Option<String> {
    let trimmed = stderr.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(pos) = trimmed.find("thread '") {
        let slice = &trimmed[pos..];
        let capped: String = slice.lines().take(24).collect::<Vec<_>>().join("\n");
        return Some(capped);
    }
    if let Some(pos) = trimmed.find("panicked at") {
        let slice = &trimmed[pos..];
        let capped: String = slice.lines().take(24).collect::<Vec<_>>().join("\n");
        return Some(capped);
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let start = lines.len().saturating_sub(20);
    Some(lines[start..].join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_run_flags_and_passthrough_args() {
        let args = [
            "run",
            "-p",
            "mara",
            "--example",
            "chat",
            "--features",
            "gpu,media",
            "--watch",
            "assets",
            "--poll",
            "--",
            "--flag",
            "value",
        ]
        .into_iter()
        .map(str::to_string);
        let cfg = RunConfig::parse(args).unwrap().unwrap();
        assert_eq!(cfg.package.as_deref(), Some("mara"));
        assert_eq!(cfg.example.as_deref(), Some("chat"));
        assert_eq!(cfg.features, ["gpu", "media"]);
        assert_eq!(cfg.watch_dirs, [PathBuf::from("assets")]);
        assert!(cfg.poll);
        assert!(cfg.auto_dev_feature);
        assert_eq!(cfg.app_args, ["--flag", "value"]);
    }

    #[test]
    fn extracts_first_error_title_with_file_and_line() {
        let msg = json::parse(
            r#"{
                "level": "error",
                "message": "mismatched types",
                "spans": [
                    {"file_name": "src/main.rs", "line_start": 42, "is_primary": true}
                ],
                "rendered": "error[E0308]: mismatched types\n --> src/main.rs:42:5\n"
            }"#,
        )
        .unwrap();
        let err = extract_error(&msg, msg.get("rendered").and_then(Value::as_str).unwrap());
        assert_eq!(err.title, "src/main.rs:42: mismatched types");
        assert!(err.body.contains("E0308"));
    }

    #[test]
    fn extracts_panic_from_stderr() {
        let err = "info line\nthread 'main' panicked at src/main.rs:9:5:\nboom\nnote: run with RUST_BACKTRACE=1\n";
        let extracted = panic_from_stderr(err).unwrap();
        assert!(extracted.starts_with("thread 'main' panicked at src/main.rs:9:5:"));
        assert!(extracted.contains("boom"));
        assert!(!extracted.contains("info line"));
    }
}
