//! Self-checking Windows verification for non-normal window building blocks.
//!
//! Designed for an invisible desktop: plays no sound, shows no dialogs, never
//! activates windows, prints one line per check, exits 0 or 1, and terminates
//! itself within 20 seconds.
//!
//! Pass `--appbar` to also verify `SHAppBarMessage` work-area reservation and
//! release (off by default because AppBars modify the real desktop work area).

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(not(windows))]
fn main() {
    println!("desk_win32: skipped (Windows only)");
}

#[cfg(windows)]
mod win {
    use mara::prelude::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        CreateRectRgn, DeleteObject, GetMonitorInfoW, GetRgnBox, GetWindowRgn,
        MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, MA_NOACTIVATE,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW,
        SetWindowLongPtrW, SetWindowPos, WM_MOUSEACTIVATE, WS_EX_APPWINDOW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };
    use windows::core::{PCWSTR, w};

    const OVERLAY_TITLE: PCWSTR = w!("mara desk_win32 overlay");
    const NORMAL_TITLE: PCWSTR = w!("mara desk_win32 normal");
    const DESKTOP_TITLE: PCWSTR = w!("mara desk_win32 desktop");
    const APPBAR_TITLE: PCWSTR = w!("mara desk_win32 appbar");

    const OVERLAY_NAME: &str = "mara desk_win32 overlay";
    const NORMAL_NAME: &str = "mara desk_win32 normal";
    const DESKTOP_NAME: &str = "mara desk_win32 desktop";
    const APPBAR_NAME: &str = "mara desk_win32 appbar";

    static APPBAR_RELEASE: AtomicBool = AtomicBool::new(false);
    static CLEAR_REGION: AtomicBool = AtomicBool::new(false);
    static OVERLAY_TX: std::sync::OnceLock<SignalSender<bool>> = std::sync::OnceLock::new();
    static APPBAR_TX: std::sync::OnceLock<SignalSender<bool>> = std::sync::OnceLock::new();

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

    fn work_area_of(hwnd: HWND) -> Option<RECT> {
        // SAFETY: `hwnd` is live and `info.cbSize` is set.
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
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
        let run_appbar = std::env::args().any(|a| a == "--appbar");
        // SAFETY: single-threaded before launching watchdog, driver, and event loop.
        unsafe {
            std::env::set_var("MARA_NO_ACTIVATE", "1");
        }

        // Hard 20s deadline so an invisible run can never hang.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(20));
            println!("FAIL: timed out after 20s");
            std::process::exit(1);
        });

        let baseline_fg = unsafe { GetForegroundWindow() }.0 as isize;
        let driver = std::thread::spawn(move || {
            let code = drive(baseline_fg, run_appbar);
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
            .window(overlay, overlay_view)
            .window(desktop, desktop_view);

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
            println!("FAIL: app.run error: {err}");
            std::process::exit(1);
        }
        let _ = driver.join();
    }

    fn overlay_view(cx: Scope) -> Element {
        let win = use_window();
        let toggle = cx.signal(false);
        let _ = OVERLAY_TX.set(toggle.sender());
        cx.effect(move || {
            if toggle.get() && CLEAR_REGION.load(Ordering::Acquire) {
                win.set_click_through(ClickThrough::Normal);
            }
        });
        column().full().bg(Color::hex(0x334455))
    }

    fn desktop_view(cx: Scope) -> Element {
        let win = use_window();
        let clear = cx.signal(false);
        cx.effect(move || {
            if clear.get() {
                win.set_click_through(ClickThrough::Normal);
            }
        });
        column().full().bg(Color::hex(0x112233))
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

    fn drive(baseline_fg: isize, run_appbar: bool) -> i32 {
        let mut failures = 0usize;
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

        // 2. Focus policy: WM_MOUSEACTIVATE returns MA_NOACTIVATE and foreground window is unchanged.
        // SAFETY: `overlay` is live.
        let ma = unsafe { SendMessageW(overlay, WM_MOUSEACTIVATE, None, Some(LPARAM(0))).0 };
        let fg_now = unsafe { GetForegroundWindow() }.0 as isize;
        check(
            "no_focus_mouseactivate",
            ma == MA_NOACTIVATE as isize && fg_now == baseline_fg,
            &format!("WM_MOUSEACTIVATE={ma}, fg_same={}", fg_now == baseline_fg),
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
        if run_appbar {
            if let Some(bar) = wait_hwnd(APPBAR_TITLE, APPBAR_NAME) {
                let before = work_area_of(bar);
                APPBAR_RELEASE.store(true, Ordering::Release);
                if let Some(tx) = APPBAR_TX.get() {
                    tx.set(true);
                }
                std::thread::sleep(Duration::from_millis(300));
                let after = work_area_of(bar);
                let ok = before.is_some()
                    && after.is_some()
                    && before.map(|r| r.top) >= after.map(|r| r.top);
                check(
                    "appbar_work_area_restored",
                    ok,
                    &format!(
                        "before_top={:?}, after_top={:?}",
                        before.map(|r| r.top),
                        after.map(|r| r.top)
                    ),
                    &mut failures,
                );
            } else {
                failures += 1;
            }
        } else {
            println!("SKIP: appbar (pass --appbar to test real work area changes)");
        }

        let _ = CLEAR_REGION;
        if failures == 0 { 0 } else { 1 }
    }
}
