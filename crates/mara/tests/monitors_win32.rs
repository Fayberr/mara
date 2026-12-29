//! A real window told that its DPI changed, as Windows does when it moves to
//! a monitor with another scale. Only the message is made up: Windows itself
//! keeps thinking of the monitor the window is on, so no second monitor, no
//! dragging across a border and no sharp frame on a real panel is covered.
//!
//! Runs only when `MARA_MONITOR_WINDOWS` is set, best on a desktop nobody
//! looks at. `MARA_MONITOR_SHOTS` names a folder for what the window painted.

fn main() {
    #[cfg(windows)]
    win32::run();
}

#[cfg(windows)]
#[allow(dead_code, reason = "the popup tests use the rest")]
mod popups_view;

#[cfg(windows)]
mod win32 {
    use mara::prelude::*;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
    };
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
    use windows::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetClientRect, GetWindowRect, GetWindowTextW, IsWindowVisible, SW_MAXIMIZE,
        SW_RESTORE, SendMessageW, ShowWindow, WM_DPICHANGED,
    };
    use windows::core::{HSTRING, PCWSTR};

    const TITLE: &str = "mara monitors";

    /// The popup test's window, telling its logical size and scale.
    fn view(cx: Scope) -> Element {
        let window = use_window();
        cx.effect(move || {
            let size = window.size().get();
            let scale = window.scale_factor().get();
            window.set_title(format!(
                "{TITLE}: {:.0}x{:.0}@{scale}",
                size.width, size.height
            ));
        });
        super::popups_view::view(cx)
    }

    pub fn run() {
        if std::env::var_os("MARA_MONITOR_WINDOWS").is_none() {
            println!("monitors_win32: set MARA_MONITOR_WINDOWS to run it, skipped");
            return;
        }
        // SAFETY: only changes how this process reports its own failures: no
        // dialog may show up on the machine.
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
        let driver = std::thread::spawn(|| {
            let outcome = std::panic::catch_unwind(drive);
            // The event loop has no handle to stop it from here.
            std::process::exit(if outcome.is_ok() { 0 } else { 1 });
        });
        let window = Window::new(format!("{TITLE}: starting"))
            .size(260.0, 150.0)
            .position(200.0, 120.0)
            .reduced_motion(true);
        if let Err(error) = App::new().window(window, view).run() {
            println!("monitors_win32: {error}");
            std::process::exit(1);
        }
        let _ = driver.join();
    }

    fn drive() {
        let start = Instant::now();
        let window = loop {
            let name = HSTRING::from(format!("{TITLE}: 260x150@1"));
            // SAFETY: a null class and a string that outlives the call.
            let found = unsafe { FindWindowW(PCWSTR::null(), &name) }.unwrap_or_default();
            // SAFETY: querying a window the system just named.
            if !found.is_invalid() && unsafe { IsWindowVisible(found) }.as_bool() {
                break found;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "no window at scale 1: this test expects a monitor at 100%"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        std::thread::sleep(Duration::from_millis(500));
        // SAFETY: a live window.
        assert_eq!(unsafe { GetDpiForWindow(window) }, 96);
        expect(window, "260x150@1", (260, 150));
        shot(window, "100");

        // Through scales that do not divide evenly and back: no creeping.
        for (dpi, scale, size) in [
            (144, "1.5", (390, 225)),
            (120, "1.25", (325, 188)),
            (192, "2", (520, 300)),
            (96, "1", (260, 150)),
            (168, "1.75", (455, 263)),
            (120, "1.25", (325, 188)),
            (192, "2", (520, 300)),
            (96, "1", (260, 150)),
        ] {
            change_dpi(window, dpi);
            expect(window, &format!("260x150@{scale}"), size);
            shot(window, &format!("{dpi}"));
        }
        println!("monitors_win32: passed: eight changes, the logical size stays");

        // A maximized window keeps its pixels, so its logical size changes,
        // and no resize message says so.
        // SAFETY: a live window of this process.
        let _ = unsafe { ShowWindow(window, SW_MAXIMIZE) };
        std::thread::sleep(Duration::from_millis(500));
        let large = client(window);
        assert!(large.0 > 600, "maximized: {large:?}");
        change_dpi(window, 144);
        let logical = |side: i32| (f64::from(side) / 1.5).round();
        expect(
            window,
            &format!("{}x{}@1.5", logical(large.0), logical(large.1)),
            large,
        );
        shot(window, "maximized-150");
        println!("monitors_win32: passed: maximized, {large:?} is told as logical at 150%");
        change_dpi(window, 96);
        expect(window, &format!("{}x{}@1", large.0, large.1), large);
        // SAFETY: as above.
        let _ = unsafe { ShowWindow(window, SW_RESTORE) };
        expect(window, "260x150@1", (260, 150));
        println!("monitors_win32: ok");
    }

    /// What Windows sends: the new DPI and where it suggests the window goes.
    fn change_dpi(window: HWND, dpi: u32) {
        let mut at = RECT::default();
        // SAFETY: `at` is writable.
        unsafe { GetWindowRect(window, &mut at) }.expect("rectangle");
        let old = f64::from(
            title(window)
                .rsplit('@')
                .next()
                .map_or(1.0, |s| s.parse::<f32>().expect("a scale in the title")),
        );
        let factor = f64::from(dpi) / 96.0 / old;
        let grown = |side: i32| (f64::from(side) * factor).round() as i32;
        let suggested = RECT {
            left: at.left,
            top: at.top,
            right: at.left + grown(at.right - at.left),
            bottom: at.top + grown(at.bottom - at.top),
        };
        let both = (dpi << 16 | dpi) as usize;
        // SAFETY: the rectangle outlives the call, which returns when the
        // window procedure has read it.
        unsafe {
            SendMessageW(
                window,
                WM_DPICHANGED,
                Some(WPARAM(both)),
                Some(LPARAM(&raw const suggested as isize)),
            )
        };
    }

    fn expect(window: HWND, told: &str, size: (i32, i32)) {
        let wanted = format!("{TITLE}: {told}");
        let start = Instant::now();
        while title(window) != wanted || client(window) != size {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{wanted} at {size:?}, not {:?} at {:?}",
                title(window),
                client(window)
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // And it stays.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!((title(window), client(window)), (wanted, size));
    }

    fn title(window: HWND) -> String {
        let mut text = [0_u16; 128];
        // SAFETY: the buffer is writable and its length is passed.
        let n = unsafe { GetWindowTextW(window, &mut text) };
        String::from_utf16_lossy(&text[..n.max(0) as usize])
    }

    fn client(window: HWND) -> (i32, i32) {
        let mut r = RECT::default();
        // SAFETY: `r` is writable.
        unsafe { GetClientRect(window, &mut r) }.expect("client");
        (r.right, r.bottom)
    }

    /// Writes what the client area painted.
    fn shot(window: HWND, name: &str) {
        let Ok(dir) = std::env::var("MARA_MONITOR_SHOTS") else {
            return;
        };
        let (width, height) = client(window);
        let mut origin = POINT::default();
        // SAFETY: `origin` is writable.
        let _ = unsafe { ClientToScreen(window, &mut origin) };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the context and bitmap are created, read and freed here,
        // and the bitmap holds `width * height` pixels of four bytes.
        let pixels = unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                return;
            };
            let previous = SelectObject(dc, HGDIOBJ(bitmap.0));
            // 1 is PW_CLIENTONLY, 2 is PW_RENDERFULLCONTENT.
            let printed = PrintWindow(window, dc, PRINT_WINDOW_FLAGS(3)).as_bool();
            let len = width as usize * height as usize * 4;
            let rgb: Vec<u8> = std::slice::from_raw_parts(bits.cast::<u8>(), len)
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0]])
                .collect();
            SelectObject(dc, previous);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            let _ = DeleteDC(dc);
            printed.then_some(rgb)
        };
        let Some(pixels) = pixels else {
            println!("monitors_win32: {name}: the window printed nothing");
            return;
        };
        let file = std::fs::File::create(format!("{dir}/win-{name}.png")).expect("file");
        let mut encoder = png::Encoder::new(file, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(&pixels).expect("pixels");
    }
}
