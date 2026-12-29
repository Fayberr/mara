//! OS-backed install registrations, silent Windows dialogs, and helper process utilities.

use super::{InstallRegistry, InstallSpec, remove_if_exists};
use crate::{DesktopError, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Real per-user OS registration backend (HKCU / Start Menu on Windows, XDG on Linux).
#[derive(Clone, Copy, Debug, Default)]
pub struct OsRegistry;

impl InstallRegistry for OsRegistry {
    #[cfg(all(unix, not(target_os = "macos")))]
    fn write_shortcut(&mut self, app_id: &str, name: &str, target: &Path) -> Result<PathBuf> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .ok_or(DesktopError::Unsupported("HOME / XDG_DATA_HOME not set"))?;
        let dir = base.join("applications");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{app_id}.desktop"));
        let content = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{}\"\nTerminal=false\n",
            target.display()
        );
        fs::write(&path, content)?;
        Ok(path)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn remove_shortcut(&mut self, app_id: &str, _name: &str) -> Result<()> {
        if let Some(base) = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        {
            remove_if_exists(&base.join("applications").join(format!("{app_id}.desktop")))?;
        }
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn write_uninstall(&mut self, _spec: &InstallSpec) -> Result<()> {
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn remove_uninstall(&mut self, _app_id: &str) -> Result<()> {
        Ok(())
    }

    #[cfg(windows)]
    fn write_shortcut(&mut self, _app_id: &str, name: &str, target: &Path) -> Result<PathBuf> {
        let appdata =
            std::env::var_os("APPDATA").ok_or(DesktopError::Unsupported("APPDATA not set"))?;
        let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{name}.lnk"));
        write_windows_shortcut(&path, target, name)?;
        Ok(path)
    }

    #[cfg(windows)]
    fn remove_shortcut(&mut self, _app_id: &str, name: &str) -> Result<()> {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let path = PathBuf::from(appdata)
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join(format!("{name}.lnk"));
            remove_if_exists(&path)?;
        }
        Ok(())
    }

    #[cfg(windows)]
    fn write_uninstall(&mut self, spec: &InstallSpec) -> Result<()> {
        win_write_uninstall(spec)
    }

    #[cfg(windows)]
    fn remove_uninstall(&mut self, app_id: &str) -> Result<()> {
        win_remove_uninstall(app_id)
    }

    fn register_deep_link(&mut self, scheme: &str, name: &str, exe: &Path) -> Result<()> {
        crate::deeplink::register_scheme(scheme, name, exe)
    }

    fn unregister_deep_link(&mut self, scheme: &str) -> Result<()> {
        crate::deeplink::unregister_scheme(scheme)
    }

    fn set_autostart(&mut self, app_id: &str, name: &str, exe: &Path, enabled: bool) -> Result<()> {
        crate::autostart::set_autostart(app_id, name, exe, &[], enabled)
    }
}

/// Shows a native soundless message dialog on Windows (`MB_OK`, no `MB_ICON*`),
/// or prints to stderr/stdout on Unix.
pub fn show_message(title: &str, body: &str, is_error: bool) {
    #[cfg(windows)]
    {
        let _ = is_error;
        win_show_message_box(title, body);
    }
    #[cfg(not(windows))]
    {
        if is_error {
            eprintln!("{title}: {body}");
        } else {
            println!("{title}: {body}");
        }
    }
}

/// Waits up to `timeout_ms` for process `pid` to exit.
pub fn wait_for_pid(pid: u32, timeout_ms: u32) {
    #[cfg(windows)]
    win_wait_for_pid(pid, timeout_ms);
    #[cfg(not(windows))]
    {
        let _ = (pid, timeout_ms);
    }
}

/// Best-effort scheduling of `path` for deletion on next reboot (Windows only).
pub fn schedule_temp_cleanup(path: &Path) {
    #[cfg(windows)]
    win_schedule_delete_on_reboot(path);
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

#[cfg(windows)]
fn win_show_message_box(title: &str, body: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MESSAGEBOX_STYLE, MessageBoxW};
    use windows::core::PCWSTR;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let t = wide(title);
    let b = wide(body);
    // SAFETY: Both strings are NUL-terminated UTF-16; MB_OK (0) has no icon flag so no sound plays.
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(b.as_ptr()),
            PCWSTR(t.as_ptr()),
            MESSAGEBOX_STYLE(0),
        );
    }
}

#[cfg(windows)]
fn win_wait_for_pid(pid: u32, timeout_ms: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: OpenProcess returns a handle owned by this function, waited on and closed once.
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, timeout_ms);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(windows)]
fn win_schedule_delete_on_reboot(path: &Path) {
    use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    use windows::core::PCWSTR;
    let p: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // SAFETY: `p` is NUL-terminated UTF-16. Standard users may get access denied; ignore it.
    unsafe {
        let _ = MoveFileExW(PCWSTR(p.as_ptr()), None, MOVEFILE_DELAY_UNTIL_REBOOT);
    }
}

#[cfg(windows)]
fn write_windows_shortcut(lnk_path: &Path, target: &Path, description: &str) -> Result<()> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface as _, PCWSTR};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    // SAFETY: Balanced COM initialization/uninitialization for creating a shell link on this thread.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let init_ok = hr.is_ok();
        let res = (|| -> Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| DesktopError::Os(format!("CoCreateInstance(ShellLink): {e}")))?;
            let t = wide(&target.to_string_lossy());
            link.SetPath(PCWSTR(t.as_ptr()))
                .map_err(|e| DesktopError::Os(format!("IShellLinkW::SetPath: {e}")))?;
            let d = wide(description);
            link.SetDescription(PCWSTR(d.as_ptr()))
                .map_err(|e| DesktopError::Os(format!("IShellLinkW::SetDescription: {e}")))?;
            let persist: IPersistFile = link
                .cast()
                .map_err(|e| DesktopError::Os(format!("cast IPersistFile: {e}")))?;
            let out = wide(&lnk_path.to_string_lossy());
            persist
                .Save(PCWSTR(out.as_ptr()), true)
                .map_err(|e| DesktopError::Os(format!("IPersistFile::Save: {e}")))?;
            Ok(())
        })();
        if init_ok {
            CoUninitialize();
        }
        res
    }
}

#[cfg(windows)]
fn win_write_uninstall(spec: &InstallSpec) -> Result<()> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegCloseKey, RegCreateKeyW, RegSetValueExW,
    };
    use windows::core::PCWSTR;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let subkey = wide(&format!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{}",
        spec.app_id
    ));
    let mut key = HKEY::default();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and `key` is a valid out-pointer.
    let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), &mut key) };
    if status.0 != 0 {
        return Err(DesktopError::Os(format!(
            "RegCreateKeyW failed: {}",
            status.0
        )));
    }
    let set_sz = |name: &str, val: &str| -> Result<()> {
        let n = wide(name);
        let v = wide(val);
        let bytes =
            // SAFETY: UTF-16 slice reinterpreted as its initialized byte representation.
            unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), v.len() * 2) };
        // SAFETY: `key` is open and `n`/`bytes` remain valid for the duration of the call.
        let st = unsafe { RegSetValueExW(key, PCWSTR(n.as_ptr()), None, REG_SZ, Some(bytes)) };
        if st.0 != 0 {
            return Err(DesktopError::Os(format!(
                "RegSetValueExW({name}) failed: {}",
                st.0
            )));
        }
        Ok(())
    };
    let set_dword = |name: &str, val: u32| -> Result<()> {
        let n = wide(name);
        let bytes = val.to_le_bytes();
        // SAFETY: `key` is open and `n`/`bytes` remain valid for the duration of the call.
        let st = unsafe { RegSetValueExW(key, PCWSTR(n.as_ptr()), None, REG_DWORD, Some(&bytes)) };
        if st.0 != 0 {
            return Err(DesktopError::Os(format!(
                "RegSetValueExW({name}) failed: {}",
                st.0
            )));
        }
        Ok(())
    };
    let res = (|| {
        set_sz("DisplayName", &spec.name)?;
        set_sz("DisplayVersion", &spec.version)?;
        set_sz("Publisher", &spec.publisher)?;
        set_sz("InstallLocation", &spec.install_dir.to_string_lossy())?;
        if let Some(cmd) = &spec.uninstall_command {
            set_sz("UninstallString", cmd)?;
        }
        set_dword("NoModify", 1)?;
        set_dword("NoRepair", 1)?;
        Ok(())
    })();
    // SAFETY: `key` was opened by RegCreateKeyW above and is closed exactly once.
    unsafe {
        let _ = RegCloseKey(key);
    }
    res
}

#[cfg(windows)]
fn win_remove_uninstall(app_id: &str) -> Result<()> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyW};
    use windows::core::PCWSTR;
    let subkey: Vec<u16> = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{app_id}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // SAFETY: `subkey` is NUL-terminated UTF-16.
    let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr())) };
    Ok(())
}
