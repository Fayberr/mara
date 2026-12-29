//! Starting the application automatically when the user logs in.

use crate::{DesktopError, Result};
use std::path::Path;

fn sanitize_id(app_id: &str) -> Result<String> {
    let clean: String = app_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
        .collect();
    if clean.is_empty() {
        return Err(DesktopError::InvalidInput(
            "app_id must not be empty".into(),
        ));
    }
    Ok(clean)
}

/// Enables or disables starting `exe` with `args` when the user signs in.
pub fn set_autostart(
    app_id: &str,
    app_name: &str,
    exe: &Path,
    args: &[&str],
    enabled: bool,
) -> Result<()> {
    let id = sanitize_id(app_id)?;
    platform_set(&id, app_name, exe, args, enabled)
}

/// Returns whether autostart is currently enabled for `app_id`.
pub fn is_autostart_enabled(app_id: &str) -> Result<bool> {
    let id = sanitize_id(app_id)?;
    platform_is_enabled(&id)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn set_autostart_in(
    dir: &Path,
    app_id: &str,
    app_name: &str,
    exe: &Path,
    args: &[&str],
    enabled: bool,
) -> Result<()> {
    let id = sanitize_id(app_id)?;
    let path = dir.join(format!("{id}.desktop"));
    if !enabled {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        };
    }
    std::fs::create_dir_all(dir)?;
    let mut exec = quote_arg(&exe.to_string_lossy());
    for arg in args {
        exec.push(' ');
        exec.push_str(&quote_arg(arg));
    }
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={app_name}\n\
         Exec={exec}\n\
         X-GNOME-Autostart-enabled=true\n"
    );
    std::fs::write(path, content)?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn is_autostart_enabled_in(dir: &Path, app_id: &str) -> Result<bool> {
    let id = sanitize_id(app_id)?;
    Ok(dir.join(format!("{id}.desktop")).exists())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn quote_arg(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        if matches!(ch, '"' | '\\' | '$' | '`') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

#[cfg(all(unix, not(target_os = "macos")))]
fn autostart_dir() -> Result<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .ok_or(DesktopError::Unsupported("HOME / XDG_CONFIG_HOME not set"))?;
    Ok(base.join("autostart"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_set(
    app_id: &str,
    app_name: &str,
    exe: &Path,
    args: &[&str],
    enabled: bool,
) -> Result<()> {
    set_autostart_in(&autostart_dir()?, app_id, app_name, exe, args, enabled)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_is_enabled(app_id: &str) -> Result<bool> {
    is_autostart_enabled_in(&autostart_dir()?, app_id)
}

#[cfg(windows)]
pub fn set_autostart_at(
    subkey: &str,
    app_id: &str,
    exe: &Path,
    args: &[&str],
    enabled: bool,
) -> Result<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    let id = sanitize_id(app_id)?;
    if enabled {
        let mut cmd = format!("\"{}\"", exe.display());
        for arg in args {
            cmd.push(' ');
            if arg.contains(' ') {
                cmd.push('"');
                cmd.push_str(arg);
                cmd.push('"');
            } else {
                cmd.push_str(arg);
            }
        }
        return crate::deeplink::reg_set_sz(subkey, Some(&id), &cmd);
    }
    let wkey: Vec<u16> = OsStr::new(subkey).encode_wide().chain(Some(0)).collect();
    let mut hkey = HKEY::default();
    // SAFETY: `wkey` is null-terminated; on success we close `hkey` before returning.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wkey.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if status != ERROR_SUCCESS {
        return Err(DesktopError::Os(format!(
            "RegOpenKeyExW({subkey}) failed: {status:?}"
        )));
    }
    let wname: Vec<u16> = OsStr::new(&id).encode_wide().chain(Some(0)).collect();
    // SAFETY: `hkey` is open for value writes and `wname` is null-terminated.
    let del = unsafe { RegDeleteValueW(hkey, PCWSTR(wname.as_ptr())) };
    // SAFETY: `hkey` is owned exclusively here.
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if del == ERROR_SUCCESS || del == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(DesktopError::Os(format!(
            "RegDeleteValueW({id}) failed: {del:?}"
        )))
    }
}

#[cfg(windows)]
pub fn is_autostart_enabled_at(subkey: &str, app_id: &str) -> Result<bool> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let id = sanitize_id(app_id)?;
    let wkey: Vec<u16> = OsStr::new(subkey).encode_wide().chain(Some(0)).collect();
    let mut hkey = HKEY::default();
    // SAFETY: `wkey` is null-terminated; on success `hkey` is closed before returning.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wkey.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return Ok(false);
    }
    let wname: Vec<u16> = OsStr::new(&id).encode_wide().chain(Some(0)).collect();
    // SAFETY: querying value existence with null output buffer is supported by Win32.
    let query = unsafe { RegQueryValueExW(hkey, PCWSTR(wname.as_ptr()), None, None, None, None) };
    // SAFETY: `hkey` is owned here.
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    Ok(query == ERROR_SUCCESS)
}

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[cfg(windows)]
fn platform_set(
    app_id: &str,
    _app_name: &str,
    exe: &Path,
    args: &[&str],
    enabled: bool,
) -> Result<()> {
    set_autostart_at(RUN_KEY, app_id, exe, args, enabled)
}

#[cfg(windows)]
fn platform_is_enabled(app_id: &str) -> Result<bool> {
    is_autostart_enabled_at(RUN_KEY, app_id)
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_set(
    _app_id: &str,
    _app_name: &str,
    _exe: &Path,
    _args: &[&str],
    _enabled: bool,
) -> Result<()> {
    Err(DesktopError::Unsupported(
        "autostart not implemented on this OS",
    ))
}
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_is_enabled(_app_id: &str) -> Result<bool> {
    Err(DesktopError::Unsupported(
        "autostart not implemented on this OS",
    ))
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn autostart_roundtrips_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("mara-autostart-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        set_autostart_in(
            &dir,
            "mara-test",
            "Mara Test",
            Path::new("/usr/bin/mara"),
            &["--minimized"],
            true,
        )
        .expect("enable");
        assert!(is_autostart_enabled_in(&dir, "mara-test").expect("enabled"));
        set_autostart_in(
            &dir,
            "mara-test",
            "Mara Test",
            Path::new("/usr/bin/mara"),
            &[],
            false,
        )
        .expect("disable");
        assert!(!is_autostart_enabled_in(&dir, "mara-test").expect("disabled"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
