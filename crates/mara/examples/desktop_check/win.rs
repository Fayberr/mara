//! What only Windows can tell, asked independently of Mara, and links into Windows itself.
//! Elsewhere every question is answered with "not known".

use mara::types::IntRect;

/// A window as Windows sees it, in real pixels of the desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub window: IntRect,
    /// The content, also on the desktop.
    pub content: IntRect,
    pub monitor: IntRect,
    /// The monitor without the taskbar.
    pub work: IntRect,
    pub scale: f32,
    pub maximized: bool,
    pub minimized: bool,
    pub topmost: bool,
}

/// The settings of step 7, read from where Windows keeps them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub accent: Option<[u8; 3]>,
    pub text_percent: u32,
    pub transparency: bool,
}

/// What is at the pointer, for the button that Windows shows its layouts at.
#[derive(Clone, Debug, PartialEq)]
pub struct UnderPointer {
    /// On the desktop.
    pub at: (i32, i32),
    /// Our window calls it the maximize button.
    pub maximize: bool,
    /// A little below the pointer is a window of another program, as the layouts are.
    pub other_below: bool,
    /// For the file.
    pub words: String,
}

/// A dialog that belongs to our window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dialog {
    /// From the middle of our window to its own.
    pub off: (i32, i32),
    /// It touches the edge of the free area, and so could not be in the middle.
    pub at_edge: bool,
    /// Our window takes no input meanwhile.
    pub waits: bool,
}

/// The class of the window that Mara's picture comes to with the graphics card.
pub const SURFACE: &str = "MaraGpuSurface";

/// What notifications are sent as.
pub const APP_ID: &str = "Mara.DesktopCheck";

#[cfg(not(windows))]
mod system {
    use super::{Dialog, Place, Settings, UnderPointer};
    use std::path::Path;

    pub fn version() -> String {
        format!("not Windows ({})", std::env::consts::OS)
    }
    pub fn graphics_cards() -> Vec<String> {
        Vec::new()
    }
    pub fn window(_title: &str) -> Option<isize> {
        None
    }
    pub fn place(_window: isize) -> Option<Place> {
        None
    }
    pub fn covers_taskbar(_window: isize) -> Option<bool> {
        None
    }
    pub fn taskbar_hides_at(_window: isize) -> [bool; 4] {
        [false; 4]
    }
    pub fn under_pointer(_window: isize) -> Option<UnderPointer> {
        None
    }
    pub fn children(_window: isize) -> Vec<String> {
        Vec::new()
    }
    pub fn dialog_over(_window: isize) -> Option<Dialog> {
        None
    }
    pub fn above_other_program(_window: isize) -> Option<bool> {
        None
    }
    pub fn pointer_in(_window: isize) -> Option<(i32, i32)> {
        None
    }
    pub fn settings() -> Option<Settings> {
        None
    }
    pub fn open_settings(_page: &str) -> Result<(), String> {
        Err("Only Windows has these settings.".into())
    }
    pub fn open_folder(_folder: &Path) -> Result<(), String> {
        Err("Only on Windows.".into())
    }
    pub fn room() -> Option<(f32, f32)> {
        None
    }
    pub fn quiet_failures() {}
    pub fn may_come_to_front(_process: u32) {}
    pub fn register_app() -> Result<(), String> {
        Ok(())
    }
    pub fn unregister_app() {}
}

#[cfg(windows)]
mod system {
    use super::{APP_ID, Dialog, Place, Settings, UnderPointer};
    use mara::types::IntRect;
    use std::path::Path;
    use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, EnumDisplayDevicesW,
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ScreenToClient,
    };
    use windows::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
        RegCloseKey, RegCreateKeyW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows::Win32::UI::Shell::{
        ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA,
        SHAppBarMessage, ShellExecuteW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, FindWindowExW, FindWindowW, GA_ROOT, GW_CHILD, GW_ENABLEDPOPUP,
        GW_HWNDNEXT, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetClientRect,
        GetCursorPos, GetForegroundWindow, GetTopWindow, GetWindow, GetWindowLongPtrW,
        GetWindowRect, GetWindowThreadProcessId, HTMAXBUTTON, IsIconic, IsWindowVisible, IsZoomed,
        SPI_GETWORKAREA, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW,
        SystemParametersInfoW, WM_NCHITTEST, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_THICKFRAME,
        WindowFromPoint,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    fn rect(r: RECT) -> IntRect {
        IntRect::from_ltrb(r.left, r.top, r.right, r.bottom)
    }

    fn handle(window: isize) -> HWND {
        HWND(window as *mut _)
    }

    fn number(root: HKEY, key: &str, name: &str) -> Option<u32> {
        let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
        // SAFETY: `value` and `size` are writable and `size` holds the size of `value`.
        let result = unsafe {
            RegGetValueW(
                root,
                &HSTRING::from(key),
                &HSTRING::from(name),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut value).cast()),
                Some(&mut size),
            )
        };
        (result == ERROR_SUCCESS).then_some(value)
    }

    fn words(root: HKEY, key: &str, name: &str) -> Option<String> {
        let mut value = [0u16; 128];
        let mut size = size_of_val(&value) as u32;
        // SAFETY: `value` and `size` are writable and `size` holds the size of `value`.
        let result = unsafe {
            RegGetValueW(
                root,
                &HSTRING::from(key),
                &HSTRING::from(name),
                RRF_RT_REG_SZ,
                None,
                Some(value.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        let end = value.iter().position(|&c| c == 0)?;
        (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&value[..end]))
    }

    pub fn version() -> String {
        let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let build = words(HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber").unwrap_or_default();
        // Windows 11 still calls itself 10 in here.
        let name = match build.parse::<u32>() {
            Ok(22000..) => "11",
            _ => "10 or older",
        };
        let release = words(HKEY_LOCAL_MACHINE, key, "DisplayVersion").unwrap_or_default();
        let patch = number(HKEY_LOCAL_MACHINE, key, "UBR").unwrap_or(0);
        format!("Windows {name} {release}, build {build}.{patch}")
    }

    pub fn graphics_cards() -> Vec<String> {
        let mut cards = Vec::new();
        for index in 0..32 {
            let mut device = DISPLAY_DEVICEW {
                cb: size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            // SAFETY: `device` is writable and says its own size.
            if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), index, &mut device, 0) }.as_bool() {
                break;
            }
            let text = device.DeviceString;
            let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
            let name = String::from_utf16_lossy(&text[..end]);
            let used = (device.StateFlags.0 & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP.0) != 0;
            if used && !cards.contains(&name) {
                cards.push(name);
            }
        }
        cards
    }

    fn is_ours(window: HWND) -> bool {
        let mut process = 0;
        // SAFETY: `process` is writable. A window that is gone leaves it at 0.
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        process == std::process::id()
    }

    /// The window of this program with that title. Not a dialog of it, which may have the same.
    pub fn window(title: &str) -> Option<isize> {
        let title = HSTRING::from(title);
        let mut after = None;
        loop {
            // SAFETY: the title lives for the call, and `after` came from the same call.
            let found = unsafe { FindWindowExW(None, after, PCWSTR::null(), &title) }.ok()?;
            // SAFETY: asks about a window; one without an owner is an error.
            let owned = unsafe { GetWindow(found, GW_OWNER) }.is_ok_and(|w| !w.is_invalid());
            if is_ours(found) && !owned {
                return Some(found.0 as isize);
            }
            after = Some(found);
        }
    }

    pub fn place(window: isize) -> Option<Place> {
        let hwnd = handle(window);
        let (mut outside, mut inside) = (RECT::default(), RECT::default());
        let mut corner = POINT::default();
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: everything written to is ours and `info` says its size. A window that is gone
        // makes the calls fail.
        unsafe {
            GetWindowRect(hwnd, &mut outside).ok()?;
            GetClientRect(hwnd, &mut inside).ok()?;
            ClientToScreen(hwnd, &mut corner).ok().ok()?;
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info).ok().ok()?;
            Some(Place {
                window: rect(outside),
                content: IntRect::new(corner.x, corner.y, inside.right, inside.bottom),
                monitor: rect(info.rcMonitor),
                work: rect(info.rcWork),
                scale: GetDpiForWindow(hwnd) as f32 / 96.0,
                maximized: IsZoomed(hwnd).as_bool(),
                minimized: IsIconic(hwnd).as_bool(),
                topmost: GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0,
            })
        }
    }

    /// Whether our window is what one sees and clicks where the taskbar is.
    pub fn covers_taskbar(window: isize) -> Option<bool> {
        let mut bar = RECT::default();
        // SAFETY: the class name is static, `bar` is writable, the rest takes numbers.
        unsafe {
            let taskbar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok()?;
            GetWindowRect(taskbar, &mut bar).ok()?;
            let middle = POINT {
                x: (bar.left + bar.right) / 2,
                y: (bar.top + bar.bottom) / 2,
            };
            let monitor = place(window)?.monitor;
            // The taskbar of another monitor says nothing.
            if !(monitor.x..monitor.right()).contains(&middle.x)
                || !(monitor.y..monitor.bottom()).contains(&middle.y)
            {
                return None;
            }
            let there = GetAncestor(WindowFromPoint(middle), GA_ROOT);
            Some(there == handle(window))
        }
    }

    /// At which edges of its screen a taskbar hides itself: left, top, right, bottom.
    pub fn taskbar_hides_at(window: isize) -> [bool; 4] {
        let Some(place) = place(window) else {
            return [false; 4];
        };
        let m = place.monitor;
        [ABE_LEFT, ABE_TOP, ABE_RIGHT, ABE_BOTTOM].map(|edge| {
            let mut bar = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                uEdge: edge,
                rc: RECT {
                    left: m.x,
                    top: m.y,
                    right: m.right(),
                    bottom: m.bottom(),
                },
                ..Default::default()
            };
            // SAFETY: `bar` is writable and says its size, its edge and the screen.
            unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) != 0 }
        })
    }

    fn class_of(window: HWND) -> String {
        let mut name = [0u16; 128];
        // SAFETY: `name` is writable. A window that is gone has no name.
        let length = unsafe { GetClassNameW(window, &mut name) };
        String::from_utf16_lossy(&name[..length.max(0) as usize])
    }

    pub fn under_pointer(window: isize) -> Option<UnderPointer> {
        let hwnd = handle(window);
        let mut at = POINT::default();
        // SAFETY: `at` is writable, the rest asks about windows. Our window lives on this thread,
        // so the message is answered at once.
        unsafe {
            GetCursorPos(&mut at).ok()?;
            let there = WindowFromPoint(at);
            let position = LPARAM(((at.y as u16 as isize) << 16) | at.x as u16 as isize);
            let hit = SendMessageW(hwnd, WM_NCHITTEST, None, Some(position)).0;
            let down = (50.0 * GetDpiForWindow(hwnd) as f32 / 96.0) as i32;
            let below = WindowFromPoint(POINT {
                x: at.x,
                y: at.y + down,
            });
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let has = |bit: u32| if style & bit != 0 { "yes" } else { "no" };
            let whose = |w| {
                if is_ours(w) {
                    "ours"
                } else {
                    "another program's"
                }
            };
            Some(UnderPointer {
                at: (at.x, at.y),
                maximize: there == hwnd && hit == HTMAXBUTTON as isize,
                other_below: !below.is_invalid() && !is_ours(below),
                words: format!(
                    "the window there is {} ({}), ours answers {hit} ({HTMAXBUTTON} is right), \
                     below it is {} ({}), may be maximized: {}, sizable frame: {}, in front: {}",
                    class_of(there),
                    whose(there),
                    class_of(below),
                    whose(below),
                    has(WS_MAXIMIZEBOX.0),
                    has(WS_THICKFRAME.0),
                    if GetForegroundWindow() == hwnd {
                        "yes"
                    } else {
                        "no"
                    },
                ),
            })
        }
    }

    /// The classes of the visible windows directly in this one, from the top.
    pub fn children(window: isize) -> Vec<String> {
        let mut names = Vec::new();
        // SAFETY: only walks the children; one that goes away meanwhile ends the walk.
        unsafe {
            let mut next = GetWindow(handle(window), GW_CHILD).ok();
            while let Some(at) = next {
                if IsWindowVisible(at).as_bool() {
                    names.push(class_of(at));
                }
                next = GetWindow(at, GW_HWNDNEXT).ok();
            }
        }
        names
    }

    /// The dialog that is open for our window.
    pub fn dialog_over(window: isize) -> Option<Dialog> {
        let hwnd = handle(window);
        // SAFETY: asks about windows; one that is gone is an error.
        let (dialog, waits) = unsafe {
            let dialog = GetWindow(hwnd, GW_ENABLEDPOPUP).ok()?;
            if dialog == hwnd || !IsWindowVisible(dialog).as_bool() {
                return None;
            }
            (dialog, !IsWindowEnabled(hwnd).as_bool())
        };
        let (own, over) = (place(dialog.0 as isize)?.window, place(window)?);
        let (over, free) = (over.window, over.work);
        let middle = |r: IntRect| (r.x + r.width / 2, r.y + r.height / 2);
        let (a, b) = (middle(own), middle(over));
        Some(Dialog {
            off: (a.0 - b.0, a.1 - b.1),
            at_edge: own.x == free.x
                || own.y == free.y
                || own.right() == free.right()
                || own.bottom() == free.bottom(),
            waits,
        })
    }

    /// Whether our window is above the window of another program that has the keyboard. `None`
    /// while this program has it.
    pub fn above_other_program(window: isize) -> Option<bool> {
        // SAFETY: only walks the list of windows; one that goes away meanwhile ends the walk.
        unsafe {
            let front = GetForegroundWindow();
            if front.is_invalid() || is_ours(front) {
                return None;
            }
            let mut next = GetTopWindow(None).ok();
            while let Some(at) = next {
                if at == handle(window) {
                    return Some(true);
                }
                if at == front {
                    return Some(false);
                }
                next = GetWindow(at, GW_HWNDNEXT).ok();
            }
        }
        None
    }

    /// The pointer in real pixels of the content.
    pub fn pointer_in(window: isize) -> Option<(i32, i32)> {
        let mut at = POINT::default();
        // SAFETY: `at` is writable.
        unsafe {
            GetCursorPos(&mut at).ok()?;
            ScreenToClient(handle(window), &mut at).ok().ok()?;
        }
        Some((at.x, at.y))
    }

    pub fn settings() -> Option<Settings> {
        let user = HKEY_CURRENT_USER;
        let accent = number(user, r"Software\Microsoft\Windows\DWM", "AccentColor");
        let themes = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        Some(Settings {
            // Stored as alpha, blue, green, red.
            accent: accent.map(|c| [c as u8, (c >> 8) as u8, (c >> 16) as u8]),
            text_percent: number(user, r"Software\Microsoft\Accessibility", "TextScaleFactor")
                .unwrap_or(100),
            transparency: number(user, themes, "EnableTransparency").unwrap_or(1) != 0,
        })
    }

    fn open(what: &HSTRING) -> Result<(), String> {
        // SAFETY: both texts live for the call.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                what,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        match result.0 as isize {
            33.. => Ok(()),
            code => Err(format!("Windows did not open it (code {code}).")),
        }
    }

    pub fn open_settings(page: &str) -> Result<(), String> {
        open(&HSTRING::from(format!("ms-settings:{page}")))
    }

    pub fn open_folder(folder: &Path) -> Result<(), String> {
        open(&HSTRING::from(folder))
    }

    /// The free part of the main screen in logical pixels. Only before the first window: until
    /// then Windows gives the numbers scaled.
    pub fn room() -> Option<(f32, f32)> {
        let mut area = RECT::default();
        // SAFETY: this question writes one `RECT`.
        unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some((&raw mut area).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .ok()?;
        }
        Some((
            (area.right - area.left) as f32,
            (area.bottom - area.top) as f32,
        ))
    }

    /// No window of Windows about a program that ended; the check says it itself.
    pub fn quiet_failures() {
        // SAFETY: takes flags; holds for this process and those it starts.
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    }

    /// Lets another process put its window in front, as this one could.
    pub fn may_come_to_front(process: u32) {
        // SAFETY: takes a number.
        let _ = unsafe { AllowSetForegroundWindow(process) };
    }

    fn app_key() -> String {
        format!(r"Software\Classes\AppUserModelId\{APP_ID}")
    }

    /// Windows shows notifications only of programs it knows by name. This one has no installer,
    /// so it says its name for the time of the step.
    pub fn register_app() -> Result<(), String> {
        let name: Vec<u8> = "Mara desktop check\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut key = HKEY::default();
        // SAFETY: `key` is writable and closed again, the texts live for the calls.
        let result = unsafe {
            let made = RegCreateKeyW(HKEY_CURRENT_USER, &HSTRING::from(app_key()), &mut key);
            if made != ERROR_SUCCESS {
                return Err(format!("could not register the name: {made:?}"));
            }
            let set = RegSetValueExW(key, w!("DisplayName"), None, REG_SZ, Some(&name));
            let _ = RegCloseKey(key);
            set
        };
        match result {
            ERROR_SUCCESS => Ok(()),
            error => Err(format!("could not register the name: {error:?}")),
        }
    }

    /// Takes away the name and what Windows noted about it.
    pub fn unregister_app() {
        let noted =
            format!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\{APP_ID}");
        for key in [app_key(), noted] {
            // SAFETY: the text lives for the call. Both keys end with the name of this program.
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
        }
    }
}

pub use system::*;
