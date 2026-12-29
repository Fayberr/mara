//! Popups in real windows on Windows: their styles, focus, hit testing,
//! pixels and timing. It opens windows on the current desktop, so it only
//! runs when `MARA_POPUP_WINDOWS` is set, best on a desktop nobody looks at.
//! `MARA_POPUP_SHOTS` names a folder for what the windows painted.
//! Input is posted to the windows, which leaves the user's pointer alone.

fn main() {
    #[cfg(windows)]
    win32::run();
}

#[cfg(windows)]
mod popups_view;

#[cfg(windows)]
mod win32 {
    use super::popups_view::{TITLE, view, with_drags};
    use mara::prelude::*;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, POINTL, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
    };
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
    use windows::Win32::System::Com::{
        DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
    };
    use windows::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, IDropTarget};
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Shell::{DROPFILES, SHCreateDataObject};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, EnumWindows, FindWindowW, GW_OWNER, GWL_EXSTYLE, GWL_STYLE,
        GetClientRect, GetForegroundWindow, GetPropW, GetWindow, GetWindowLongPtrW, GetWindowRect,
        GetWindowTextW, IsWindowVisible, PostMessageW, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE,
        SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPos, ShowWindow, WM_KEYDOWN, WM_KEYUP,
        WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCACTIVATE,
        WM_NCHITTEST, WM_NCRBUTTONDOWN, WM_SETFOCUS, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WindowFromPoint,
    };
    use windows::core::{BOOL, HSTRING, Interface, PCWSTR, w};

    /// Where the menu's items are, in logical pixels of the main window.
    const NEW: f64 = 76.0;
    const DUPLICATE: f64 = NEW + 3.0 * 28.0;
    const SHARE: f64 = NEW + 4.0 * 28.0;

    pub fn run() {
        if std::env::var_os("MARA_POPUP_WINDOWS").is_none() {
            println!("popups_win32: set MARA_POPUP_WINDOWS to run it, skipped");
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
        let window = Window::new(TITLE)
            .size(260.0, 150.0)
            .position(300.0, 120.0)
            .reduced_motion(true);
        let drops = Window::new(DROPS)
            .size(260.0, 150.0)
            .position(700.0, 400.0)
            .reduced_motion(true);
        let app = App::new().window(window, view).window(drops, drop_view);
        if let Err(error) = app.run() {
            println!("popups_win32: {error}");
            std::process::exit(1);
        }
        let _ = driver.join();
    }

    const DROPS: &str = "mara popups drops";
    /// Where `with_drags` takes drops, in its window: in the popover, below
    /// the window, and in the window itself.
    const IN_POPUP: (f64, f64) = (80.0, 242.0);
    const IN_WINDOW: (f64, f64) = (190.0, 112.0);

    /// What the drop test brings: the buttons `T`, `F` and `W` of its window.
    #[derive(Clone, Copy)]
    enum Payload {
        Text,
        File,
        FileOnWindow,
    }

    /// `with_drags`, and buttons that drop on it the way OLE does: by calling
    /// the registered drop target on the UI thread. A real drag needs a real
    /// pointer, which a desktop nobody looks at does not have.
    fn drop_view(cx: Scope) -> Element {
        let simulate = |label: &'static str, payload: Payload, left: f32| {
            button(label)
                .absolute()
                .left(left)
                .top(20.0)
                .width(20.0)
                .on_click(move || drop_on(payload))
        };
        column()
            .child(with_drags(cx))
            .child(simulate("T", Payload::Text, 200.0))
            .child(simulate("F", Payload::File, 222.0))
            .child(simulate("W", Payload::FileOnWindow, 200.0).top(64.0))
    }

    /// The visible windows of this thread.
    fn thread_windows() -> Vec<HWND> {
        unsafe extern "system" fn each(window: HWND, data: LPARAM) -> BOOL {
            // SAFETY: `data` is the vector below, alive for the whole call.
            let found = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
            // SAFETY: querying a window the system just named.
            if unsafe { IsWindowVisible(window) }.as_bool() {
                found.push(window);
            }
            true.into()
        }
        let mut found = Vec::new();
        // SAFETY: `each` gets a pointer that outlives the enumeration.
        let _ = unsafe {
            EnumThreadWindows(
                GetCurrentThreadId(),
                Some(each),
                LPARAM(&raw mut found as isize),
            )
        };
        found
    }

    /// A data object of the shell holding one format, as another program's
    /// drag would hand over.
    fn data_object(format: u16, bytes: &[u8]) -> IDataObject {
        // SAFETY: the medium's memory is allocated, filled and unlocked here,
        // and `SetData` with `true` hands it to the data object.
        unsafe {
            let data: IDataObject =
                SHCreateDataObject(None, None, None::<&IDataObject>).expect("data object");
            let memory = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()).expect("memory");
            let to = GlobalLock(memory);
            assert!(!to.is_null(), "locked");
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast::<u8>(), bytes.len());
            let _ = GlobalUnlock(memory);
            let format = FORMATETC {
                cfFormat: format,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };
            let medium = STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: memory },
                pUnkForRelease: std::mem::ManuallyDrop::new(None),
            };
            data.SetData(&format, &medium, true).expect("set data");
            data
        }
    }

    fn wide(text: &str) -> Vec<u8> {
        let units = text.encode_utf16().chain([0, 0]);
        units.flat_map(u16::to_le_bytes).collect()
    }

    fn payload_data(payload: Payload) -> IDataObject {
        match payload {
            Payload::Text => data_object(CF_UNICODETEXT.0, &wide("hello")),
            Payload::File | Payload::FileOnWindow => {
                let header = DROPFILES {
                    pFiles: size_of::<DROPFILES>() as u32,
                    fWide: true.into(),
                    ..Default::default()
                };
                // SAFETY: `DROPFILES` is plain bytes without padding.
                let header = unsafe {
                    std::slice::from_raw_parts(
                        (&raw const header).cast::<u8>(),
                        size_of::<DROPFILES>(),
                    )
                };
                let mut bytes = header.to_vec();
                bytes.extend(wide("C:\\mara-nowhere\\dropped.txt"));
                data_object(CF_HDROP.0, &bytes)
            }
        }
    }

    /// Runs on the UI thread, from a button of the drop window.
    fn drop_on(payload: Payload) {
        let windows = thread_windows();
        let owner = windows
            .iter()
            .copied()
            .find(|&w| title(w) == DROPS || title(w).contains(" got "));
        let owner = owner.expect("the drop window");
        // SAFETY: asking about live windows of this thread.
        let popup = windows
            .iter()
            .copied()
            .find(|&w| unsafe { GetWindow(w, GW_OWNER) }.is_ok_and(|o| o == owner));
        let (window, at) = match payload {
            Payload::FileOnWindow => (owner, IN_WINDOW),
            _ => (popup.expect("the popover is open"), IN_POPUP),
        };
        // SAFETY: a live window.
        let scale = f64::from(unsafe { GetDpiForWindow(owner) }) / 96.0;
        let origin = client(owner);
        let point = POINT {
            x: origin.left + (at.0 * scale).round() as i32,
            y: origin.top + (at.1 * scale).round() as i32,
        };
        // OLE takes the window under the pointer: it has to be this one.
        assert_eq!(
            // SAFETY: only asks which window is there.
            unsafe { WindowFromPoint(point) },
            window,
            "under the pointer"
        );
        // SAFETY: the property OLE itself reads holds the registered target,
        // alive as long as the window is registered.
        let target = unsafe {
            let held = GetPropW(window, w!("OleDropTargetInterface"));
            IDropTarget::from_raw_borrowed(&held.0)
                .cloned()
                .expect("a registered drop target")
        };
        let data = payload_data(payload);
        let point = POINTL {
            x: point.x,
            y: point.y,
        };
        let mut effect = DROPEFFECT_COPY;
        // SAFETY: calling the target on the thread that registered it, with
        // pointers to locals.
        unsafe {
            target
                .DragEnter(&data, MK_LBUTTON, point, &mut effect)
                .expect("enter");
            assert_eq!(effect, DROPEFFECT_COPY, "accepted");
            target
                .DragOver(MK_LBUTTON, point, &mut effect)
                .expect("over");
            target
                .Drop(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)
                .expect("drop");
        }
    }

    fn wait(what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5), "waiting: {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn pause(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    fn pair(x: i32, y: i32) -> LPARAM {
        LPARAM(((y as u16 as u32) << 16 | u32::from(x as u16)) as isize)
    }

    fn post(window: HWND, message: u32, wparam: usize, lparam: LPARAM) {
        // SAFETY: posting plain values to a window of this process.
        let posted = unsafe { PostMessageW(Some(window), message, WPARAM(wparam), lparam) };
        posted.expect("post");
    }

    fn send(window: HWND, message: u32, wparam: usize, lparam: LPARAM) -> isize {
        // SAFETY: sending plain values to a window of this process.
        unsafe { SendMessageW(window, message, Some(WPARAM(wparam)), Some(lparam)) }.0
    }

    fn frame(window: HWND) -> RECT {
        let mut r = RECT::default();
        // SAFETY: `r` is writable.
        unsafe { GetWindowRect(window, &mut r) }.expect("rectangle");
        r
    }

    /// The client area in screen coordinates.
    fn client(window: HWND) -> RECT {
        let mut r = RECT::default();
        let mut at = POINT::default();
        // SAFETY: both are writable.
        unsafe {
            GetClientRect(window, &mut r).expect("client");
            let _ = ClientToScreen(window, &mut at);
        }
        RECT {
            left: at.x,
            top: at.y,
            right: at.x + r.right,
            bottom: at.y + r.bottom,
        }
    }

    fn title(window: HWND) -> String {
        let mut text = [0_u16; 128];
        // SAFETY: the buffer is writable and its length is passed.
        let n = unsafe { GetWindowTextW(window, &mut text) };
        String::from_utf16_lossy(&text[..n.max(0) as usize])
    }

    /// Visible windows owned by the main window.
    fn popups(owner: HWND) -> Vec<HWND> {
        struct Search {
            owner: HWND,
            found: Vec<HWND>,
        }
        unsafe extern "system" fn each(window: HWND, data: LPARAM) -> BOOL {
            // SAFETY: `data` is the `Search` below, alive for the whole call.
            let search = unsafe { &mut *(data.0 as *mut Search) };
            // SAFETY: querying a window the system just named.
            let owned = unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|o| o == search.owner);
            // SAFETY: as above.
            if owned && unsafe { IsWindowVisible(window) }.as_bool() {
                search.found.push(window);
            }
            true.into()
        }
        let mut search = Search {
            owner,
            found: Vec::new(),
        };
        // SAFETY: `each` gets a pointer that outlives the enumeration.
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut search as isize)) };
        search.found
    }

    fn wait_popups(main: HWND, count: usize, what: &str) -> Vec<HWND> {
        wait(what, || popups(main).len() == count);
        // Long enough to be painted.
        pause(150);
        popups(main)
    }

    /// What a window paints, as RGBA of its own size.
    fn capture(window: HWND) -> Option<(u32, u32, Vec<u8>)> {
        let r = frame(window);
        let (width, height) = (r.right - r.left, r.bottom - r.top);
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
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap =
                CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let previous = SelectObject(dc, HGDIOBJ(bitmap.0));
            // 2 is PW_RENDERFULLCONTENT: what the compositor holds.
            let printed = PrintWindow(window, dc, PRINT_WINDOW_FLAGS(2)).as_bool();
            let len = width as usize * height as usize * 4;
            let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), len);
            let rgba = bgra
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect();
            SelectObject(dc, previous);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            let _ = DeleteDC(dc);
            printed.then_some((width as u32, height as u32, rgba))
        }
    }

    fn shot(window: HWND, name: &str) {
        let Ok(dir) = std::env::var("MARA_POPUP_SHOTS") else {
            return;
        };
        let Some((width, height, rgba)) = capture(window) else {
            println!("popups_win32: {name}: the window printed nothing");
            return;
        };
        let file = std::fs::File::create(format!("{dir}/win-{name}.png")).expect("file");
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(&rgba).expect("pixels");
    }

    struct Main {
        window: HWND,
        scale: f64,
    }

    impl Main {
        fn physical(&self, x: f64, y: f64) -> (i32, i32) {
            (
                (x * self.scale).round() as i32,
                (y * self.scale).round() as i32,
            )
        }

        /// A place of the main window, as coordinates of one of its popups.
        fn within(&self, popup: HWND, x: f64, y: f64) -> (i32, i32) {
            let (r, inside) = (frame(popup), client(self.window));
            let (x, y) = self.physical(x, y);
            (inside.left + x - r.left, inside.top + y - r.top)
        }

        /// Posts a whole click at once: with no real pointer over the window,
        /// Windows reports it as gone right after the move.
        fn click_at(&self, window: HWND, at: (i32, i32)) -> Instant {
            let lparam = pair(at.0, at.1);
            // Arrive from the pixel beside it, as a pointer would: a move to
            // where the window last saw it is not reported.
            post(window, WM_MOUSEMOVE, 0, pair(at.0 + 1, at.1));
            post(window, WM_MOUSEMOVE, 0, lparam);
            post(window, WM_LBUTTONDOWN, 1, lparam);
            pause(30);
            post(window, WM_MOUSEMOVE, 1, lparam);
            let released = Instant::now();
            post(window, WM_LBUTTONUP, 0, lparam);
            released
        }

        fn click(&self, x: f64, y: f64) -> Instant {
            self.click_at(self.window, self.physical(x, y))
        }

        fn open(&self) -> HWND {
            self.click(40.0, 36.0);
            wait_popups(self.window, 1, "the menu")[0]
        }

        fn key(&self, code: usize, scan: u32) {
            let down = LPARAM((scan << 16 | 1) as isize);
            post(self.window, WM_KEYDOWN, code, down);
            post(
                self.window,
                WM_KEYUP,
                code,
                LPARAM(down.0 | 0xC000_0000_u32 as isize),
            );
        }

        fn focus(&self, has: bool) {
            if has {
                // Focus is only reported for a window that is also active.
                send(self.window, WM_NCACTIVATE, 1, LPARAM(0));
            }
            let message = if has { WM_SETFOCUS } else { WM_KILLFOCUS };
            send(self.window, message, 0, LPARAM(0));
        }
    }

    fn check_menu(main: &Main, popup: HWND) {
        // SAFETY: reading styles of a live window.
        let (style, extended) = unsafe {
            (
                GetWindowLongPtrW(popup, GWL_STYLE) as u32,
                GetWindowLongPtrW(popup, GWL_EXSTYLE) as u32,
            )
        };
        assert!(style & WS_POPUP.0 != 0, "{style:#x}");
        let wanted = WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0;
        assert_eq!(extended & wanted, wanted, "{extended:#x}");
        assert_eq!(extended & WS_EX_TRANSPARENT.0, 0, "a menu takes clicks");
        let (r, inside) = (frame(popup), client(main.window));
        assert!(r.bottom > inside.bottom, "{r:?} {inside:?}");
        // A press does not activate it, and its margin lets the pointer pass.
        let press = pair(1, WM_LBUTTONDOWN as i32);
        let answer = send(popup, WM_MOUSEACTIVATE, main.window.0 as usize, press);
        assert_eq!(answer, 3, "MA_NOACTIVATE");
        let hit = |x, y| send(popup, WM_NCHITTEST, 0, pair(x, y));
        assert_eq!(hit(r.left + 1, r.top + 1), -1, "HTTRANSPARENT");
        assert_eq!(hit((r.left + r.right) / 2, (r.top + r.bottom) / 2), 1);
        // White panel pixels below the main window, nothing in the corner.
        if let Some((width, _, rgba)) = capture(popup) {
            let (x, y) = main.physical(150.0, DUPLICATE);
            let (x, y) = (inside.left + x - r.left, inside.top + y - r.top);
            let i = (y as usize * width as usize + x as usize) * 4;
            println!(
                "popups_win32: panel {:?}, corner {:?}",
                &rgba[i..i + 4],
                &rgba[..4]
            );
        }
    }

    fn median(mut times: Vec<Duration>) -> Duration {
        times.sort();
        times[times.len() / 2]
    }

    /// Text and files dropped on a popup past the window edge, and on the
    /// window, reach the handlers there.
    fn drive_drops() {
        let name = HSTRING::from(DROPS);
        // SAFETY: a null class and a string that outlives the call.
        let found = unsafe { FindWindowW(PCWSTR::null(), &name) }.expect("the drop window");
        // SAFETY: a live window.
        let dpi = unsafe { GetDpiForWindow(found) };
        let drops = Main {
            window: found,
            scale: f64::from(dpi) / 96.0,
        };
        drops.focus(true);
        pause(100);
        drops.click(170.0, 36.0);
        let popover = wait_popups(drops.window, 1, "the popover")[0];
        assert!(frame(popover).bottom > client(drops.window).bottom);
        for (x, y, wanted) in [
            (210.0, 36.0, "popup got hello"),
            (232.0, 36.0, "popup got dropped.txt"),
            (210.0, 80.0, "window got dropped.txt"),
        ] {
            drops.click(x, y);
            wait(wanted, || title(drops.window).ends_with(wanted));
            println!("popups_win32: passed: drop, {wanted}");
        }
        assert_eq!(popups(drops.window).len(), 1, "the popover stayed");
        shot(popover, "drops");
    }

    fn drive() {
        let name = HSTRING::from(TITLE);
        let mut found = HWND::default();
        wait("the main window", || {
            // SAFETY: a null class and a string that outlives the call.
            found = unsafe { FindWindowW(PCWSTR::null(), &name) }.unwrap_or_default();
            // SAFETY: querying a window the system just named.
            !found.is_invalid() && unsafe { IsWindowVisible(found) }.as_bool()
        });
        pause(500);
        // SAFETY: a live window.
        let dpi = unsafe { GetDpiForWindow(found) };
        let main = Main {
            window: found,
            scale: f64::from(dpi) / 96.0,
        };
        println!("popups_win32: scale {}", main.scale);
        // A desktop nobody looks at may give no window the focus.
        main.focus(true);
        pause(100);
        assert!(popups(main.window).is_empty());
        // SAFETY: only reads which window is in front.
        let in_front = unsafe { GetForegroundWindow() };

        let menu = main.open();
        shot(menu, "menu");
        shot(main.window, "main");
        check_menu(&main, menu);
        // SAFETY: as above.
        assert_eq!(unsafe { GetForegroundWindow() }, in_front, "focus stayed");

        println!("popups_win32: passed: menu checked");
        // Picking an item in the popup, below the main window's edge.
        main.click_at(menu, main.within(menu, 60.0, DUPLICATE));
        wait("the pick", || title(main.window).contains("duplicate"));
        wait_popups(main.window, 0, "after the pick");

        println!("popups_win32: passed: picked");

        // A submenu opens from a popup into another one, and picks there.
        let menu = main.open();
        main.click_at(menu, main.within(menu, 60.0, SHARE));
        let both = wait_popups(main.window, 2, "the submenu");
        let sub = both.into_iter().find(|&w| w != menu).expect("submenu");
        shot(sub, "submenu");
        assert!(frame(sub).right > frame(menu).right);
        main.click_at(sub, main.within(sub, 250.0, SHARE + 28.0));
        wait("the pick in the submenu", || {
            title(main.window).contains("email")
        });
        wait_popups(main.window, 0, "after the second pick");
        println!("popups_win32: passed: submenu");
        main.open();
        main.key(0x1B, 1);
        wait_popups(main.window, 0, "after Escape");

        println!("popups_win32: passed: escape");
        main.open();
        main.click(230.0, 130.0);
        wait_popups(main.window, 0, "after a press beside it");

        println!("popups_win32: passed: outside");
        main.open();
        // SAFETY: moves a window of this process.
        unsafe {
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(main.window, None, 500, 300, 0, 0, flags).expect("move");
        }
        wait_popups(main.window, 0, "after moving");
        let menu = main.open();
        let (r, inside) = (frame(menu), client(main.window));
        assert!(
            r.left >= inside.left - 100 && r.left < inside.right,
            "{r:?} {inside:?}"
        );
        assert!(r.top > inside.top, "it follows: {r:?} {inside:?}");

        println!("popups_win32: passed: moved");
        // A press on the title bar, which winit reports to no one.
        post(
            main.window,
            WM_NCRBUTTONDOWN,
            2,
            pair(r.left, inside.top - 10),
        );
        wait_popups(main.window, 0, "after a press on the title bar");

        println!("popups_win32: passed: title bar");
        main.open();
        // SAFETY: shows and hides a window of this process.
        let _ = unsafe { ShowWindow(main.window, SW_MINIMIZE) };
        wait_popups(main.window, 0, "after minimizing");
        // SAFETY: as above.
        let _ = unsafe { ShowWindow(main.window, SW_RESTORE) };
        main.focus(true);
        pause(300);

        println!("popups_win32: passed: minimized");
        main.open();
        main.focus(false);
        wait_popups(main.window, 0, "after focus left");
        main.focus(true);
        pause(100);

        println!("popups_win32: passed: focus");
        // A tooltip, reached with the keyboard: the pointer passes through it.
        let mut tip = None;
        for _ in 0..4 {
            main.key(0x09, 0x0F);
            pause(1200);
            tip = popups(main.window).into_iter().next();
            if tip.is_some() {
                break;
            }
        }
        let tip = tip.expect("no tooltip for the focused button");
        shot(tip, "tooltip");
        // SAFETY: reading the style of a live window.
        let extended = unsafe { GetWindowLongPtrW(tip, GWL_EXSTYLE) } as u32;
        assert!(extended & WS_EX_TRANSPARENT.0 != 0, "{extended:#x}");
        let r = frame(tip);
        let middle = pair((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        assert_eq!(send(tip, WM_NCHITTEST, 0, middle), -1, "HTTRANSPARENT");
        main.key(0x1B, 1);
        wait_popups(main.window, 0, "after Escape on a tooltip");
        println!("popups_win32: passed: tooltip");

        let popup = median(
            (0..9)
                .map(|_| {
                    let start = main.click(40.0, 36.0);
                    wait("the menu", || !popups(main.window).is_empty());
                    let taken = start.elapsed();
                    pause(60);
                    main.key(0x1B, 1);
                    wait_popups(main.window, 0, "closing");
                    taken
                })
                .collect(),
        );
        println!("popups_win32: passed: timing {popup:?}");
        drive_drops();
        println!("popups_win32: ok; release to shown: popup {popup:?}");
    }
}
