//! Tiny self-extracting per-user installer and uninstaller stub for Mara apps.
//!
//! Built with the Windows GUI subsystem (`#![cfg_attr(windows, windows_subsystem = "windows")]`)
//! so users never see a black console window flash. Errors and completion notes
//! use a soundless native `MessageBoxW` (`MB_OK`, no `MB_ICON*`) unless
//! `--silent` is passed.
//!
//! When uninstalling from inside `install_dir` on Windows, the stub copies
//! itself to a fresh private temp directory and spawns that copy directly with
//! `--uninstall-helper --wait-pid <pid>` (no `cmd.exe`, so spaces, `%`, `&`, and
//! umlauts are passed verbatim via `CreateProcessW`).

#![cfg_attr(windows, windows_subsystem = "windows")]

use mara_desktop::install::{
    FakeRegistry, InstallRegistry, OsRegistry, is_symlink_or_reparse, schedule_temp_cleanup,
    show_message, wait_for_pid,
};
use mara_ship::installer::{
    apply_install, apply_uninstall, default_data_dir, default_install_dir, unpack_installer,
};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let silent = args.iter().any(|a| a == "--silent");
    match run(&args, silent) {
        Ok(msg) => {
            if !silent && let Some(text) = msg {
                show_message("Mara Installer", &text, false);
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            if !silent {
                show_message("Mara Installer", &err, true);
            }
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String], silent: bool) -> Result<Option<String>, String> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return Ok(Some(
            "Usage: setup.exe [--install-dir <dir>] [--data-dir <dir>] [--fake-root <dir>] [--uninstall] [--remove-data] [--silent]"
                .into(),
        ));
    }

    let self_exe = env::current_exe().map_err(|e| e.to_string())?;
    let is_helper = args.iter().any(|a| a == "--uninstall-helper");
    let uninstall = is_helper || args.iter().any(|a| a == "--uninstall");
    let remove_data = args.iter().any(|a| a == "--remove-data");
    let fake_root = opt_arg(args, "--fake-root").map(PathBuf::from);
    let custom_install = opt_arg(args, "--install-dir").map(PathBuf::from);
    let custom_data = opt_arg(args, "--data-dir").map(PathBuf::from);
    let app_id_arg = opt_arg(args, "--app-id");
    let report_file = opt_arg(args, "--report-file").map(PathBuf::from);

    if uninstall {
        let install_dir = custom_install
            .or_else(|| self_exe.parent().map(Path::to_path_buf))
            .ok_or("could not determine install directory")?;

        if is_helper {
            if let Some(pid_s) = opt_arg(args, "--wait-pid")
                && let Ok(pid) = pid_s.parse::<u32>()
            {
                wait_for_pid(pid, 15_000);
            }
        } else if cfg!(windows) && is_inside(&self_exe, &install_dir) {
            spawn_uninstall_helper(
                &self_exe,
                &install_dir,
                fake_root.as_deref(),
                app_id_arg.as_deref(),
                remove_data,
                silent,
                report_file.as_deref(),
            )?;
            return Ok(None);
        }

        let mut os_reg = OsRegistry;
        let mut fake_reg = fake_root.map(FakeRegistry::new);
        let reg: &mut dyn InstallRegistry = match fake_reg.as_mut() {
            Some(r) => r,
            None => &mut os_reg,
        };
        let report = apply_uninstall(&install_dir, app_id_arg.as_deref(), remove_data, reg)?;
        if is_helper {
            schedule_temp_cleanup(&self_exe);
            if let Some(parent) = self_exe.parent() {
                schedule_temp_cleanup(parent);
            }
        }
        let mut msg = format!("Uninstalled {} file(s).", report.removed_files.len());
        if !report.kept_entries.is_empty() {
            msg.push_str(&format!(
                "\nKept {} item(s): {}",
                report.kept_entries.len(),
                report.kept_entries.join(", ")
            ));
        }
        for note in &report.notes {
            msg.push('\n');
            msg.push_str(note);
        }
        if let Some(rf) = &report_file {
            let _ = fs::write(rf, &msg);
        }
        return Ok(Some(msg));
    }

    let self_bytes = fs::read(&self_exe).map_err(|e| e.to_string())?;
    let payload = unpack_installer(&self_bytes)?;
    let install_dir = custom_install.unwrap_or_else(|| default_install_dir(&payload.meta.name));
    let data_dir = custom_data.unwrap_or_else(|| {
        if let Some(root) = &fake_root {
            root.join("data").join(&payload.meta.app_id)
        } else {
            default_data_dir(&payload.meta.app_id)
        }
    });

    let mut os_reg = OsRegistry;
    let mut fake_reg = fake_root.map(FakeRegistry::new);
    let reg: &mut dyn InstallRegistry = match fake_reg.as_mut() {
        Some(r) => r,
        None => &mut os_reg,
    };
    let spec = apply_install(&payload, &install_dir, &data_dir, Some(&self_exe), reg)?;
    let msg = format!(
        "Installed {} {} to {}",
        spec.name,
        spec.version,
        spec.install_dir.display()
    );
    if let Some(rf) = &report_file {
        let _ = fs::write(rf, &msg);
    }
    Ok(Some(msg))
}

fn spawn_uninstall_helper(
    self_exe: &Path,
    install_dir: &Path,
    fake_root: Option<&Path>,
    app_id: Option<&str>,
    remove_data: bool,
    silent: bool,
    report_file: Option<&Path>,
) -> Result<(), String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let temp_dir = env::temp_dir().join(format!("mara-uninst-{}-{nanos}", std::process::id()));
    if is_symlink_or_reparse(&temp_dir) {
        return Err("temporary uninstaller directory is a symlink".into());
    }
    fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let helper_exe = temp_dir.join("uninstall-helper.exe");
    fs::copy(self_exe, &helper_exe).map_err(|e| e.to_string())?;

    let mut cmd = Command::new(&helper_exe);
    cmd.arg("--uninstall-helper")
        .arg("--wait-pid")
        .arg(std::process::id().to_string())
        .arg("--install-dir")
        .arg(install_dir);
    if let Some(root) = fake_root {
        cmd.arg("--fake-root").arg(root);
    }
    if let Some(id) = app_id {
        cmd.arg("--app-id").arg(id);
    }
    if remove_data {
        cmd.arg("--remove-data");
    }
    if silent {
        cmd.arg("--silent");
    }
    if let Some(rf) = report_file {
        cmd.arg("--report-file").arg(rf);
    }
    cmd.spawn()
        .map_err(|e| format!("failed to launch uninstall helper: {e}"))?;
    Ok(())
}

fn is_inside(file: &Path, dir: &Path) -> bool {
    let Ok(f) = fs::canonicalize(file) else {
        return false;
    };
    let Ok(d) = fs::canonicalize(dir) else {
        return false;
    };
    f.starts_with(d)
}

fn opt_arg(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}
