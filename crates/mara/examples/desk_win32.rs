//! Self-checking Windows verification for non-normal window building blocks.
//!
//! Designed for an invisible desktop: refuses to run (exit code 2) on a desktop
//! named `Default` or on the input desktop unless `--allow-input-desktop` is
//! passed, plays no sound, shows no error or crash dialogs, never activates
//! windows, prints one line per check, exits 0 or 1, and terminates itself
//! within 20 seconds.
//!
//! It is a GUI subsystem program, so starting it never opens a console window:
//! redirect its output and wait for it to read the result.
//!
//! Pass `--appbar` to also verify `SHAppBarMessage` work-area reservation and
//! release (off by default because AppBars modify the real desktop work area).

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(not(windows))]
fn main() {
    println!("desk_win32: skipped (Windows only)");
}

/// Whether a thread on the desktop `thread` may open test windows while `input`
/// is the desktop the user sees (`None`: it cannot be opened, for example while
/// the screen is locked). `Default` is refused in any case: it is the user's
/// desktop even while the lock screen has the input. Names ignore case.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn is_hidden_desktop(thread: &str, input: Option<&str>) -> bool {
    !thread.is_empty()
        && !thread.eq_ignore_ascii_case("Default")
        && !input.is_some_and(|input| input.eq_ignore_ascii_case(thread))
}

#[cfg(windows)]
mod win {
    use super::is_hidden_desktop;
    use mara::prelude::*;
    use std::mem::size_of;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateRectRgn, DeleteObject, GetMonitorInfoW, GetRgnBox, GetWindowRgn,
        MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
        MonitorFromWindow,
    };
    use windows::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
    };
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Shell::{ABM_REMOVE, APPBARDATA, SHAppBarMessage};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, MA_NOACTIVATE,
        SMTO_ABORTIFHUNG, SMTO_BLOCK, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SendMessageTimeoutW, SetWindowLongPtrW, SetWindowPos, WM_MOUSEACTIVATE,
        WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT,
    };
    use windows::core::{PCWSTR, w};

    const DESKTOP_READOBJECTS: u32 = 0x0001;
    const UOI_NAME: i32 = 2;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetThreadDesktop(dw_thread_id: u32) -> *mut core::ffi::c_void;
        fn OpenInputDesktop(
            dw_flags: u32,
            f_inherit: i32,
            dw_desired_access: u32,
        ) -> *mut core::ffi::c_void;
        fn CloseDesktop(h_desktop: *mut core::ffi::c_void) -> i32;
        fn GetUserObjectInformationW(
            h_obj: *mut core::ffi::c_void,
            n_index: i32,
            pv_info: *mut core::ffi::c_void,
            n_length: u32,
            lpn_length_needed: *mut u32,
        ) -> i32;
    }

    const OVERLAY_TITLE: PCWSTR = w!("mara desk_win32 overlay");
    const NORMAL_TITLE: PCWSTR = w!("mara desk_win32 normal");
    const DESKTOP_TITLE: PCWSTR = w!("mara desk_win32 desktop");
    const APPBAR_TITLE: PCWSTR = w!("mara desk_win32 appbar");

    const OVERLAY_NAME: &str = "mara desk_win32 overlay";
    const NORMAL_NAME: &str = "mara desk_win32 normal";
    const DESKTOP_NAME: &str = "mara desk_win32 desktop";
    const APPBAR_NAME: &str = "mara desk_win32 appbar";

    static APPBAR_RELEASE: AtomicBool = AtomicBool::new(false);
    static APPBAR_HWND: AtomicIsize = AtomicIsize::new(0);
    static APPBAR_TX: OnceLock<SignalSender<bool>> = OnceLock::new();

    fn desktop_name(handle: *mut core::ffi::c_void) -> Option<String> {
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 256];
        let mut needed = 0u32;
        // SAFETY: `buf` is writable with byte length matching `n_length`.
        let ok = unsafe {
            GetUserObjectInformationW(
                handle,
                UOI_NAME,
                buf.as_mut_ptr().cast(),
                (buf.len() * 2) as u32,
                &mut needed,
            )
        };
        if ok == 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    /// Refuses to run on a desktop the user can see unless explicitly allowed.
    fn ensure_non_input_desktop(allow_input: bool) {
        if allow_input {
            return;
        }
        // SAFETY: `GetCurrentThreadId` and `GetThreadDesktop` are valid for the calling thread.
        let thread_desk = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
        let Some(thread_name) = desktop_name(thread_desk) else {
            eprintln!(
                "FAIL: could not read current thread desktop name (pass --allow-input-desktop to override)"
            );
            std::process::exit(2);
        };
        // SAFETY: `OpenInputDesktop` returns null on failure; non-null is closed below.
        let input_desk = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
        let input_name = if input_desk.is_null() {
            None
        } else {
            let name = desktop_name(input_desk);
            // SAFETY: `input_desk` was just returned non-null by `OpenInputDesktop`.
            unsafe {
                let _ = CloseDesktop(input_desk);
            }
            let Some(name) = name else {
                eprintln!(
                    "FAIL: could not read input desktop name (pass --allow-input-desktop to override)"
                );
                std::process::exit(2);
            };
            Some(name)
        };
        if !is_hidden_desktop(&thread_name, input_name.as_deref()) {
            eprintln!(
                "REFUSED: desktop '{thread_name}' may be visible to the user; launch on an invisible desktop or pass --allow-input-desktop"
            );
            std::process::exit(2);
        }
        println!("INFO: running on desktop '{thread_name}', input desktop {input_name:?}");
    }

    fn cleanup_appbar() {
        let raw = APPBAR_HWND.swap(0, Ordering::AcqRel);
        if raw != 0 {
            let mut abd = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: HWND(raw as *mut _),
                ..Default::default()
            };
            // SAFETY: best-effort AppBar removal before process termination.
            unsafe {
                let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
        }
    }

    fn wait_hwnd(title: PCWSTR, label: &str) -> Option<HWND> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(6) {
            // SAFETY: `title` is a static null-terminated UTF-16 string literal.
            if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR::null(), title) }
                && !hwnd.0.is_null()
            {
                return Some(hwnd);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        println!("FAIL: window not found ({label})");
        None
    }

    fn ex_style(hwnd: HWND) -> u32 {
        // SAFETY: `hwnd` is a live window returned by `FindWindowW`.
        unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
    }

    fn primary_work_area() -> Option<RECT> {
        // SAFETY: queries the primary monitor bounds via a valid point.
        let hmon = unsafe {
            MonitorFromPoint(
                windows::Win32::Foundation::POINT { x: 0, y: 0 },
                MONITOR_DEFAULTTOPRIMARY,
            )
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is writable and `info.cbSize` is set.
        if unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
            Some(info.rcWork)
        } else {
            None
        }
    }

    fn work_area_of(hwnd: HWND) -> Option<RECT> {
        // SAFETY: `hwnd` is live and `info.cbSize` is set.
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is writable and `info.cbSize` is set.
        if unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
            Some(info.rcWork)
        } else {
            None
        }
    }

    fn check(name: &str, ok: bool, detail: &str, failures: &mut usize) {
        if ok {
            println!("PASS: {name} ({detail})");
        } else {
            println!("FAIL: {name} ({detail})");
            *failures += 1;
        }
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().collect();
        let run_appbar = args.iter().any(|a| a == "--appbar");
        let allow_input = args.iter().any(|a| a == "--allow-input-desktop");

        ensure_non_input_desktop(allow_input);

        // SAFETY: changes only this process's error reporting. It keeps a crash
        // or a missing disk from putting a system dialog on the user's screen.
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        }
        // Release builds abort on panic, so only a hook runs before the process ends.
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            cleanup_appbar();
            report(info);
        }));

        // SAFETY: single-threaded before launching watchdog, driver, and event loop.
        unsafe {
            std::env::set_var("MARA_NO_ACTIVATE", "1");
        }

        // Hard 20s deadline so an invisible run can never hang.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(20));
            cleanup_appbar();
            println!("FAIL: timed out after 20s");
            std::process::exit(1);
        });

        // SAFETY: read-only foreground handle query.
        let baseline_fg = unsafe { GetForegroundWindow() }.0 as isize;
        let baseline_work = if run_appbar {
            primary_work_area()
        } else {
            None
        };

        let driver = std::thread::spawn(move || {
            let code = drive(baseline_fg, baseline_work, run_appbar);
            cleanup_appbar();
            std::process::exit(code);
        });

        let normal = Window::new(NORMAL_NAME)
            .size(200.0, 120.0)
            .position(20.0, 20.0)
            .frameless(true)
            .focus_policy(FocusPolicy::Never)
            .show_in_taskbar(false)
            .reduced_motion(true);

        let overlay = Window::new(OVERLAY_NAME)
            .size(240.0, 120.0)
            .position(260.0, 20.0)
            .frameless(true)
            .focus_policy(FocusPolicy::Never)
            .show_in_taskbar(false)
            .layer(WindowLayer::AlwaysOnTop)
            .click_through(ClickThrough::All)
            .reduced_motion(true);

        let desktop = Window::new(DESKTOP_NAME)
            .size(200.0, 120.0)
            .position(520.0, 20.0)
            .frameless(true)
            .focus_policy(FocusPolicy::Never)
            .show_in_taskbar(false)
            .layer(WindowLayer::Desktop)
            .click_through(ClickThrough::Regions(vec![Rect::new(0.0, 0.0, 80.0, 40.0)]))
            .reduced_motion(true);

        let mut app = App::new()
            .window(normal, |_cx| column().full().bg(Color::hex(0x223344)))
            .window(overlay, |_cx| column().full().bg(Color::hex(0x334455)))
            .window(desktop, |_cx| column().full().bg(Color::hex(0x112233)));

        if run_appbar {
            let bar = Window::new(APPBAR_NAME)
                .size(400.0, 32.0)
                .frameless(true)
                .focus_policy(FocusPolicy::Never)
                .show_in_taskbar(false)
                .layer(WindowLayer::AlwaysOnTop)
                .edge_reserve(EdgeReserve::top(32.0))
                .reduced_motion(true);
            app = app.window(bar, appbar_view);
        }

        if let Err(err) = app.run() {
            cleanup_appbar();
            println!("FAIL: app.run error: {err}");
            std::process::exit(1);
        }
        let _ = driver.join();
    }

    fn appbar_view(cx: Scope) -> Element {
        let win = use_window();
        let release = cx.signal(false);
        let _ = APPBAR_TX.set(release.sender());
        cx.effect(move || {
            if release.get() && APPBAR_RELEASE.load(Ordering::Acquire) {
                win.set_edge_reserve(None);
            }
        });
        column().full().bg(Color::hex(0x0f172a))
    }

    fn drive(baseline_fg: isize, baseline_work: Option<RECT>, run_appbar: bool) -> i32 {
        let mut failures = 0usize;
        // Looked up first, so that every early return below still releases the reservation.
        let bar = if run_appbar {
            let Some(bar) = wait_hwnd(APPBAR_TITLE, APPBAR_NAME) else {
                return 1;
            };
            APPBAR_HWND.store(bar.0 as isize, Ordering::Release);
            Some(bar)
        } else {
            None
        };
        let Some(normal) = wait_hwnd(NORMAL_TITLE, NORMAL_NAME) else {
            return 1;
        };
        let Some(overlay) = wait_hwnd(OVERLAY_TITLE, OVERLAY_NAME) else {
            return 1;
        };
        let Some(desktop) = wait_hwnd(DESKTOP_TITLE, DESKTOP_NAME) else {
            return 1;
        };

        // 1. Extended styles: overlay has TRANSPARENT | LAYERED | NOACTIVATE | TOOLWINDOW | TOPMOST, no APPWINDOW.
        let ov_ex = ex_style(overlay);
        let required = WS_EX_TRANSPARENT.0
            | WS_EX_LAYERED.0
            | WS_EX_NOACTIVATE.0
            | WS_EX_TOOLWINDOW.0
            | WS_EX_TOPMOST.0;
        let style_ok = (ov_ex & required) == required && (ov_ex & WS_EX_APPWINDOW.0) == 0;
        check(
            "ex_style_overlay",
            style_ok,
            &format!("GWL_EXSTYLE={ov_ex:#x}"),
            &mut failures,
        );

        // Simulate external/winit style rewrite dropping WS_EX_NOACTIVATE; WM_STYLECHANGING restores it.
        // SAFETY: `overlay` is live and `SetWindowLongPtrW` triggers `WM_STYLECHANGING`.
        unsafe {
            let stripped = ov_ex & !WS_EX_NOACTIVATE.0;
            SetWindowLongPtrW(overlay, GWL_EXSTYLE, stripped as isize);
            let _ = SetWindowPos(
                overlay,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let after_rewrite = ex_style(overlay);
        check(
            "ex_style_survives_rewrite",
            (after_rewrite & WS_EX_NOACTIVATE.0) != 0,
            &format!("GWL_EXSTYLE={after_rewrite:#x}"),
            &mut failures,
        );

        // 2. Focus policy: WM_MOUSEACTIVATE returns MA_NOACTIVATE (with timeout) and foreground window is unchanged.
        let mut ma_result: usize = 0;
        // SAFETY: `overlay` is live and `ma_result` is writable.
        let sent = unsafe {
            SendMessageTimeoutW(
                overlay,
                WM_MOUSEACTIVATE,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                2000,
                Some(&mut ma_result),
            )
            .0
        };
        // SAFETY: read-only foreground handle query.
        let fg_now = unsafe { GetForegroundWindow() }.0 as isize;
        check(
            "no_focus_mouseactivate",
            sent != 0 && ma_result == MA_NOACTIVATE as usize && fg_now == baseline_fg,
            &format!(
                "sent={sent}, WM_MOUSEACTIVATE={ma_result}, fg_same={}",
                fg_now == baseline_fg
            ),
            &mut failures,
        );

        // 3. Click-through region: desktop window has a non-empty window region.
        // SAFETY: `rgn` is owned here and deleted after reading its bounding box.
        let (rgn_code, rgn_box) = unsafe {
            let rgn = CreateRectRgn(0, 0, 0, 0);
            let code = GetWindowRgn(desktop, rgn);
            let mut rect = RECT::default();
            let _ = GetRgnBox(rgn, &mut rect);
            let _ = DeleteObject(rgn.into());
            (code, rect)
        };
        let rgn_ok = rgn_code.0 != 0 && (rgn_box.right - rgn_box.left) > 0;
        check(
            "set_window_rgn_present",
            rgn_ok,
            &format!(
                "code={}, box=({},{},{},{})",
                rgn_code.0, rgn_box.left, rgn_box.top, rgn_box.right, rgn_box.bottom
            ),
            &mut failures,
        );

        // 4. Layer: desktop window is not TOPMOST, overlay is TOPMOST, normal is not TOPMOST.
        let norm_ex = ex_style(normal);
        let desk_ex = ex_style(desktop);
        let layer_ok = (ov_ex & WS_EX_TOPMOST.0) != 0
            && (desk_ex & WS_EX_TOPMOST.0) == 0
            && (norm_ex & WS_EX_TOPMOST.0) == 0;
        check(
            "layer_topmost_bits",
            layer_ok,
            &format!("overlay={ov_ex:#x}, desktop={desk_ex:#x}, normal={norm_ex:#x}"),
            &mut failures,
        );

        // Optional AppBar check (off by default because it alters the real work area).
        if let Some(bar) = bar {
            std::thread::sleep(Duration::from_millis(250));
            let reserved = work_area_of(bar);
            let reserved_ok = matches!(
                (baseline_work, reserved),
                (Some(b), Some(r)) if r.top > b.top
            );
            check(
                "appbar_work_area_reserved",
                reserved_ok,
                &format!(
                    "baseline_top={:?}, reserved_top={:?}",
                    baseline_work.map(|r| r.top),
                    reserved.map(|r| r.top)
                ),
                &mut failures,
            );
            APPBAR_RELEASE.store(true, Ordering::Release);
            if let Some(tx) = APPBAR_TX.get() {
                tx.set(true);
            }
            std::thread::sleep(Duration::from_millis(300));
            cleanup_appbar();
            let after = work_area_of(bar);
            let restored_ok = matches!(
                (baseline_work, after),
                (Some(b), Some(a)) if a.top == b.top
            );
            check(
                "appbar_work_area_restored",
                restored_ok,
                &format!(
                    "baseline_top={:?}, after_top={:?}",
                    baseline_work.map(|r| r.top),
                    after.map(|r| r.top)
                ),
                &mut failures,
            );
        } else {
            println!("SKIP: appbar (pass --appbar to test real work area changes)");
        }

        if failures == 0 { 0 } else { 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::is_hidden_desktop;

    #[test]
    fn only_a_separate_named_desktop_is_hidden() {
        assert!(is_hidden_desktop("MaraTest", Some("Default")));
        assert!(is_hidden_desktop("MaraTest", None));
        assert!(!is_hidden_desktop("Default", Some("default")));
        assert!(!is_hidden_desktop("Default", Some("Winlogon")));
        assert!(!is_hidden_desktop("default", None));
        assert!(!is_hidden_desktop("Other", Some("other")));
        assert!(!is_hidden_desktop("", None));
    }
}
