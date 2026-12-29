//! Per-user custom URL scheme (deep link) registration.

use crate::{DesktopError, Result};
use std::path::Path;

fn validate_scheme(scheme: &str) -> Result<String> {
    let lower = scheme.trim().to_ascii_lowercase();
    let mut chars = lower.chars();
    let Some(first) = chars.next() else {
        return Err(DesktopError::InvalidInput(
            "scheme must not be empty".into(),
        ));
    };
    if !first.is_ascii_alphabetic()
        || !chars.all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
    {
        return Err(DesktopError::InvalidInput(format!(
            "invalid URL scheme: {scheme:?}"
        )));
    }
    Ok(lower)
}

/// Registers `scheme://` to launch `exe` for the current user.
pub fn register_scheme(scheme: &str, app_name: &str, exe: &Path) -> Result<()> {
    let scheme = validate_scheme(scheme)?;
    platform_register(&scheme, app_name, exe)
}

/// Removes a per-user `scheme://` registration created by [`register_scheme`].
pub fn unregister_scheme(scheme: &str) -> Result<()> {
    let scheme = validate_scheme(scheme)?;
    platform_unregister(&scheme)
}

/// Returns `true` if `scheme://` is registered for the current user.
pub fn is_scheme_registered(scheme: &str) -> Result<bool> {
    let scheme = validate_scheme(scheme)?;
    platform_is_registered(&scheme)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn register_scheme_in(dir: &Path, scheme: &str, app_name: &str, exe: &Path) -> Result<()> {
    let scheme = validate_scheme(scheme)?;
    std::fs::create_dir_all(dir)?;
    let file = dir.join(format!("mara-scheme-{scheme}.desktop"));
    let exec = quote_desktop_exec(exe);
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={app_name}\n\
         Exec={exec} %u\n\
         NoDisplay=true\n\
         MimeType=x-scheme-handler/{scheme};\n"
    );
    std::fs::write(file, content)?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn unregister_scheme_in(dir: &Path, scheme: &str) -> Result<()> {
    let scheme = validate_scheme(scheme)?;
    let file = dir.join(format!("mara-scheme-{scheme}.desktop"));
    match std::fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn is_scheme_registered_in(dir: &Path, scheme: &str) -> Result<bool> {
    let scheme = validate_scheme(scheme)?;
    Ok(dir.join(format!("mara-scheme-{scheme}.desktop")).exists())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn quote_desktop_exec(exe: &Path) -> String {
    let s = exe.to_string_lossy();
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
fn apps_dir() -> Result<std::path::PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share"))
        })
        .ok_or(DesktopError::Unsupported("HOME / XDG_DATA_HOME not set"))?;
    Ok(base.join("applications"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_register(scheme: &str, app_name: &str, exe: &Path) -> Result<()> {
    let dir = apps_dir()?;
    register_scheme_in(&dir, scheme, app_name, exe)?;
    let desktop = format!("mara-scheme-{scheme}.desktop");
    let _ = std::process::Command::new("xdg-mime")
        .args(["default", &desktop, &format!("x-scheme-handler/{scheme}")])
        .status();
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_unregister(scheme: &str) -> Result<()> {
    unregister_scheme_in(&apps_dir()?, scheme)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_is_registered(scheme: &str) -> Result<bool> {
    is_scheme_registered_in(&apps_dir()?, scheme)
}

#[cfg(windows)]
pub(crate) fn reg_set_sz(root_subkey: &str, name: Option<&str>, value: &str) -> Result<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let wkey: Vec<u16> = OsStr::new(root_subkey)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut hkey = HKEY::default();
    // SAFETY: `wkey` is null-terminated and `hkey` receives the created handle on success.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wkey.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(DesktopError::Os(format!(
            "RegCreateKeyExW({root_subkey}) failed: {status:?}"
        )));
    }
    let wname: Option<Vec<u16>> =
        name.map(|n| OsStr::new(n).encode_wide().chain(Some(0)).collect());
    let wval: Vec<u16> = OsStr::new(value).encode_wide().chain(Some(0)).collect();
    // SAFETY: `wval` is a slice of UTF-16 code units; byte length matches `wval.len() * 2`.
    let bytes = unsafe { std::slice::from_raw_parts(wval.as_ptr() as *const u8, wval.len() * 2) };
    // SAFETY: `hkey` is open for write and `bytes` holds a null-terminated UTF-16 string.
    let set = unsafe {
        RegSetValueExW(
            hkey,
            wname
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            None,
            REG_SZ,
            Some(bytes),
        )
    };
    // SAFETY: `hkey` is owned by this function.
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if set != ERROR_SUCCESS {
        return Err(DesktopError::Os(format!(
            "RegSetValueExW({root_subkey}) failed: {set:?}"
        )));
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn reg_key_exists(subkey: &str) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    let wkey: Vec<u16> = OsStr::new(subkey).encode_wide().chain(Some(0)).collect();
    let mut hkey = HKEY::default();
    // SAFETY: `wkey` is null-terminated; on success we immediately close `hkey`.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wkey.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
    };
    if status == ERROR_SUCCESS {
        // SAFETY: `hkey` was just opened and is closed once.
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        true
    } else {
        false
    }
}

#[cfg(windows)]
pub(crate) fn reg_delete_tree(subkey: &str) -> Result<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
    use windows::core::PCWSTR;

    let wkey: Vec<u16> = OsStr::new(subkey).encode_wide().chain(Some(0)).collect();
    // SAFETY: `wkey` is null-terminated and deletes under `HKEY_CURRENT_USER`.
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wkey.as_ptr())) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(DesktopError::Os(format!(
            "RegDeleteTreeW({subkey}) failed: {status:?}"
        )))
    }
}

/// Windows helper allowing tests to verify registry writes under a scoped HKCU key.
#[cfg(windows)]
pub fn register_scheme_at(
    base_subkey: &str,
    scheme: &str,
    app_name: &str,
    exe: &Path,
) -> Result<()> {
    let scheme = validate_scheme(scheme)?;
    let root = format!(r"{base_subkey}\{scheme}");
    reg_set_sz(&root, None, &format!("URL:{app_name} Protocol"))?;
    reg_set_sz(&root, Some("URL Protocol"), "")?;
    let cmd = format!("\"{}\" \"%1\"", exe.display());
    reg_set_sz(&format!(r"{root}\shell\open\command"), None, &cmd)?;
    Ok(())
}

#[cfg(windows)]
fn platform_register(scheme: &str, app_name: &str, exe: &Path) -> Result<()> {
    register_scheme_at(r"Software\Classes", scheme, app_name, exe)
}

#[cfg(windows)]
fn platform_unregister(scheme: &str) -> Result<()> {
    reg_delete_tree(&format!(r"Software\Classes\{scheme}"))
}

#[cfg(windows)]
fn platform_is_registered(scheme: &str) -> Result<bool> {
    Ok(reg_key_exists(&format!(r"Software\Classes\{scheme}")))
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_register(_scheme: &str, _app_name: &str, _exe: &Path) -> Result<()> {
    Err(DesktopError::Unsupported(
        "deep links not implemented on this OS",
    ))
}
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_unregister(_scheme: &str) -> Result<()> {
    Err(DesktopError::Unsupported(
        "deep links not implemented on this OS",
    ))
}
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_is_registered(_scheme: &str) -> Result<bool> {
    Err(DesktopError::Unsupported(
        "deep links not implemented on this OS",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_scheme_names() {
        assert!(validate_scheme("").is_err());
        assert!(validate_scheme("123bad").is_err());
        assert!(validate_scheme("bad scheme").is_err());
        assert_eq!(
            validate_scheme("Mara-Chat+1").expect("valid"),
            "mara-chat+1"
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn desktop_entry_roundtrips_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("mara-deeplink-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        register_scheme_in(&dir, "mara-test", "Mara Test", Path::new("/usr/bin/mara"))
            .expect("reg");
        assert!(is_scheme_registered_in(&dir, "mara-test").expect("check"));
        unregister_scheme_in(&dir, "mara-test").expect("unreg");
        assert!(!is_scheme_registered_in(&dir, "mara-test").expect("check after"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
