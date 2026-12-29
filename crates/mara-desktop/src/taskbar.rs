//! Taskbar badge/overlay icon, progress bar, and window flash.

use crate::Result;

/// Progress state displayed on the taskbar button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressState {
    #[default]
    None,
    Indeterminate,
    Normal,
    Paused,
    Error,
}

/// Handle controlling taskbar badge, progress, and attention flash for a window.
pub struct Taskbar {
    #[cfg(windows)]
    hwnd: isize,
    #[cfg(all(unix, not(target_os = "macos")))]
    desktop_id: String,
    #[cfg(all(unix, not(target_os = "macos")))]
    bus: crate::linux::dbus::conn::DbusClient,
}

impl std::fmt::Debug for Taskbar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Taskbar").finish_non_exhaustive()
    }
}

impl Taskbar {
    /// Connects to the taskbar API for the current window.
    ///
    /// - On Windows, pass the native `HWND` as `hwnd` (`Some(hwnd as isize)`).
    /// - On Linux, pass the desktop file ID (for example `"mara-chat.desktop"`).
    pub fn new(desktop_id: &str, hwnd: Option<isize>) -> Result<Self> {
        #[cfg(windows)]
        {
            let _ = desktop_id;
            let hwnd = hwnd.ok_or_else(|| {
                crate::DesktopError::InvalidInput("Windows Taskbar requires an HWND".into())
            })?;
            Ok(Self { hwnd })
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = hwnd;
            let bus = crate::linux::dbus::conn::DbusClient::connect_session()?;
            Ok(Self {
                desktop_id: desktop_id.to_owned(),
                bus,
            })
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = (desktop_id, hwnd);
            Err(crate::DesktopError::Unsupported(
                "taskbar API not implemented on this OS",
            ))
        }
    }

    /// Sets or clears an unread badge count on the taskbar button.
    pub fn set_badge(&self, count: Option<u32>) -> Result<()> {
        #[cfg(windows)]
        {
            win::set_badge(self.hwnd, count)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use crate::linux::dbus::wire::Value;
            let visible = count.is_some_and(|c| c > 0);
            self.emit_unity(vec![
                (
                    Value::String("count".into()),
                    Value::Variant(Box::new(Value::Int64(i64::from(count.unwrap_or(0))))),
                ),
                (
                    Value::String("count-visible".into()),
                    Value::Variant(Box::new(Value::Bool(visible))),
                ),
            ])
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = count;
            Err(crate::DesktopError::Unsupported(
                "taskbar badge unsupported",
            ))
        }
    }

    /// Sets the taskbar progress indicator. `fraction` is clamped to `0.0..=1.0`.
    pub fn set_progress(&self, state: ProgressState, fraction: f32) -> Result<()> {
        let clamped = fraction.clamp(0.0, 1.0);
        #[cfg(windows)]
        {
            win::set_progress(self.hwnd, state, clamped)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use crate::linux::dbus::wire::Value;
            let visible = !matches!(state, ProgressState::None);
            self.emit_unity(vec![
                (
                    Value::String("progress".into()),
                    Value::Variant(Box::new(Value::Double(f64::from(clamped)))),
                ),
                (
                    Value::String("progress-visible".into()),
                    Value::Variant(Box::new(Value::Bool(visible))),
                ),
            ])
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = (state, clamped);
            Err(crate::DesktopError::Unsupported(
                "taskbar progress unsupported",
            ))
        }
    }

    /// Flashes or marks the taskbar button urgent.
    pub fn flash(&self, count: u32) -> Result<()> {
        #[cfg(windows)]
        {
            win::flash(self.hwnd, count)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use crate::linux::dbus::wire::Value;
            let _ = count;
            self.emit_unity(vec![(
                Value::String("urgent".into()),
                Value::Variant(Box::new(Value::Bool(true))),
            )])
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = count;
            Err(crate::DesktopError::Unsupported(
                "taskbar flash unsupported",
            ))
        }
    }

    /// Clears the urgent / flashing state.
    pub fn clear_flash(&self) -> Result<()> {
        #[cfg(windows)]
        {
            win::clear_flash(self.hwnd)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use crate::linux::dbus::wire::Value;
            self.emit_unity(vec![(
                Value::String("urgent".into()),
                Value::Variant(Box::new(Value::Bool(false))),
            )])
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            Ok(())
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn emit_unity(
        &self,
        entries: Vec<(
            crate::linux::dbus::wire::Value,
            crate::linux::dbus::wire::Value,
        )>,
    ) -> Result<()> {
        use crate::linux::dbus::wire::Value;
        let uri = format!("application://{}", self.desktop_id);
        self.bus.send_signal(
            "/com/canonical/unity/launcherentry/1",
            "com.canonical.Unity.LauncherEntry",
            "Update",
            vec![
                Value::String(uri),
                Value::Dict {
                    key_sig: "s".into(),
                    val_sig: "v".into(),
                    entries,
                },
            ],
        )
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
impl Drop for Taskbar {
    fn drop(&mut self) {
        self.bus.close();
    }
}

#[cfg(windows)]
pub(crate) mod win {
    use super::*;
    use crate::DesktopError;
    use crate::icon::RgbaIcon;
    use mara_types::Color;
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, HGDIOBJ,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        ITaskbarList3, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED,
        TaskbarList,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, FLASHW_ALL, FLASHW_STOP, FLASHW_TIMERNOFG, FLASHWINFO,
        FlashWindowEx, HICON, ICONINFO,
    };
    use windows::core::PCWSTR;

    fn with_taskbar<R>(f: impl FnOnce(&ITaskbarList3) -> Result<R>) -> Result<R> {
        /// Ends the initialization of this call, after the list is released.
        struct Com(bool);
        impl Drop for Com {
            fn drop(&mut self) {
                if self.0 {
                    // SAFETY: balances the successful `CoInitializeEx` on this thread.
                    unsafe { CoUninitialize() };
                }
            }
        }
        // SAFETY: no preconditions. It fails on a thread that is already in another
        // apartment, which can use COM as it is and needs no balancing call.
        let _com = Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
        // SAFETY: `TaskbarList` is a standard Windows shell COM class implementing `ITaskbarList3`.
        let list: ITaskbarList3 = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_ALL) }
            .map_err(|e| DesktopError::Os(format!("CoCreateInstance(TaskbarList) failed: {e}")))?;
        // SAFETY: `HrInit` initializes the taskbar list instance as required before calling methods.
        unsafe { list.HrInit() }
            .map_err(|e| DesktopError::Os(format!("ITaskbarList3::HrInit failed: {e}")))?;
        f(&list)
    }

    pub(crate) fn create_hicon(icon: &RgbaIcon) -> Result<HICON> {
        let w = icon.width as i32;
        let h = icon.height as i32;
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `bmi` describes a 32bpp top-down DIB and `bits` receives the pixel buffer pointer.
        let color_bmp = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
            .map_err(|e| DesktopError::Os(format!("CreateDIBSection failed: {e}")))?;
        if bits.is_null() {
            // SAFETY: clean up allocated bitmap handle.
            unsafe {
                let _ = DeleteObject(HGDIOBJ(color_bmp.0));
            }
            return Err(DesktopError::Os("CreateDIBSection returned null".into()));
        }
        let px_count = (icon.width as usize) * (icon.height as usize);
        // SAFETY: `bits` is valid for `px_count * 4` bytes matching `icon.rgba`.
        let dst = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, px_count * 4) };
        for (d, s) in dst
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(icon.rgba.as_chunks::<4>().0)
        {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
        // SAFETY: creates a blank 1bpp mask bitmap matching the icon dimensions.
        let mask_bmp = unsafe { CreateBitmap(w, h, 1, 1, None) };
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        // SAFETY: `info` holds valid mask and color bitmaps for the duration of `CreateIconIndirect`.
        let hicon = unsafe { CreateIconIndirect(&info) };
        // SAFETY: `CreateIconIndirect` copies bitmap data, so both temporary bitmaps are freed here.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(color_bmp.0));
            let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
        }
        hicon.map_err(|e| DesktopError::Os(format!("CreateIconIndirect failed: {e}")))
    }

    pub(super) fn set_badge(hwnd: isize, count: Option<u32>) -> Result<()> {
        with_taskbar(|tb| {
            let hwnd = HWND(hwnd as *mut _);
            match count.filter(|&c| c > 0) {
                Some(n) => {
                    let icon = RgbaIcon::badge_circle(16, n, Color::hex(0xdc2626));
                    let hicon = create_hicon(&icon)?;
                    // SAFETY: `hwnd` and `hicon` are valid handles; `SetOverlayIcon` copies the icon.
                    let res = unsafe { tb.SetOverlayIcon(hwnd, hicon, PCWSTR::null()) };
                    // SAFETY: free the temporary overlay icon.
                    unsafe {
                        let _ = DestroyIcon(hicon);
                    }
                    res.map_err(|e| DesktopError::Os(format!("SetOverlayIcon failed: {e}")))
                }
                None => {
                    // SAFETY: empty `HICON` removes the overlay icon.
                    unsafe { tb.SetOverlayIcon(hwnd, HICON::default(), PCWSTR::null()) }
                        .map_err(|e| DesktopError::Os(format!("SetOverlayIcon clear failed: {e}")))
                }
            }
        })
    }

    pub(super) fn set_progress(hwnd: isize, state: ProgressState, fraction: f32) -> Result<()> {
        with_taskbar(|tb| {
            let hwnd = HWND(hwnd as *mut _);
            let flag = match state {
                ProgressState::None => TBPF_NOPROGRESS,
                ProgressState::Indeterminate => TBPF_INDETERMINATE,
                ProgressState::Normal => TBPF_NORMAL,
                ProgressState::Paused => TBPF_PAUSED,
                ProgressState::Error => TBPF_ERROR,
            };
            // SAFETY: valid `ITaskbarList3` and caller-supplied window handle.
            unsafe { tb.SetProgressState(hwnd, flag) }
                .map_err(|e| DesktopError::Os(format!("SetProgressState failed: {e}")))?;
            if matches!(
                state,
                ProgressState::Normal | ProgressState::Paused | ProgressState::Error
            ) {
                let value = (fraction * 1000.0).round() as u64;
                // SAFETY: sets taskbar progress ratio in `[0, 1000]`.
                unsafe { tb.SetProgressValue(hwnd, value, 1000) }
                    .map_err(|e| DesktopError::Os(format!("SetProgressValue failed: {e}")))?;
            }
            Ok(())
        })
    }

    pub(super) fn flash(hwnd: isize, count: u32) -> Result<()> {
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: HWND(hwnd as *mut _),
            dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
            uCount: count,
            dwTimeout: 0,
        };
        // SAFETY: `info.cbSize` is initialized and `info` lives for the call.
        unsafe {
            let _ = FlashWindowEx(&info);
        }
        Ok(())
    }

    pub(super) fn clear_flash(hwnd: isize) -> Result<()> {
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: HWND(hwnd as *mut _),
            dwFlags: FLASHW_STOP,
            uCount: 0,
            dwTimeout: 0,
        };
        // SAFETY: `info.cbSize` is initialized and `info` lives for the call.
        unsafe {
            let _ = FlashWindowEx(&info);
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows::Win32::System::Com::COINIT_MULTITHREADED;

        #[test]
        fn a_taskbar_call_leaves_com_as_it_found_it() {
            let after = std::thread::spawn(|| {
                // Only what it does to COM matters, not whether a taskbar answers.
                let _ = with_taskbar(|_| Ok(()));
                // SAFETY: this thread is ours; the call is balanced below.
                let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                if hr.is_ok() {
                    // SAFETY: balances the successful call above.
                    unsafe { CoUninitialize() };
                }
                hr
            })
            .join()
            .expect("thread");
            assert!(
                after.is_ok(),
                "the thread is still in an apartment: {after:?}"
            );
        }
    }
}
