//! System tray icon with menu (check items, separators), badge/overlay icon,
//! tooltip, click, and double-click events.

use crate::Result;
use crate::events::EventTx;
use crate::icon::RgbaIcon;

/// One item in a tray context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuItem {
    /// A clickable text item.
    Action {
        id: String,
        label: String,
        enabled: bool,
    },
    /// A checkable toggle item.
    Check {
        id: String,
        label: String,
        checked: bool,
        enabled: bool,
    },
    /// A horizontal divider line.
    Separator,
}

impl MenuItem {
    pub fn action(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Action {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    pub fn check(id: impl Into<String>, label: impl Into<String>, checked: bool) -> Self {
        Self::Check {
            id: id.into(),
            label: label.into(),
            checked,
            enabled: true,
        }
    }
}

/// Initial configuration for a [`TrayIcon`].
#[derive(Clone, Debug)]
pub struct TrayConfig {
    pub id: String,
    pub title: String,
    pub tooltip: String,
    pub icon: RgbaIcon,
    pub overlay_icon: Option<RgbaIcon>,
    pub badge: Option<u32>,
    pub menu: Vec<MenuItem>,
}

/// Events emitted by a [`TrayIcon`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Click,
    DoubleClick,
    MenuClick(String),
    MenuToggle { id: String, checked: bool },
}

/// Handle to a live OS tray icon. Removing the handle removes the icon.
pub struct TrayIcon {
    #[cfg(windows)]
    inner: win::WinTray,
    #[cfg(all(unix, not(target_os = "macos")))]
    inner: unix::UnixTray,
}

impl std::fmt::Debug for TrayIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayIcon").finish_non_exhaustive()
    }
}

impl TrayIcon {
    /// Creates and registers a tray icon delivering events to `on_event`.
    pub fn new(config: TrayConfig, on_event: EventTx<TrayEvent>) -> Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                inner: win::WinTray::new(config, on_event)?,
            })
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            Ok(Self {
                inner: unix::UnixTray::new(config, on_event)?,
            })
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = (config, on_event);
            Err(crate::DesktopError::Unsupported(
                "tray icon not implemented on this OS",
            ))
        }
    }

    pub fn set_tooltip(&self, tooltip: &str) -> Result<()> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.set_tooltip(tooltip)
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = tooltip;
            Ok(())
        }
    }

    pub fn set_icon(&self, icon: RgbaIcon) -> Result<()> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.set_icon(icon)
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = icon;
            Ok(())
        }
    }

    pub fn set_overlay_icon(&self, overlay: Option<RgbaIcon>) -> Result<()> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.set_overlay_icon(overlay)
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = overlay;
            Ok(())
        }
    }

    pub fn set_badge(&self, count: Option<u32>) -> Result<()> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.set_badge(count)
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = count;
            Ok(())
        }
    }

    pub fn set_menu(&self, menu: Vec<MenuItem>) -> Result<()> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.set_menu(menu)
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = menu;
            Ok(())
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod unix {
    use super::*;
    use crate::linux::dbus::conn::DbusClient;
    use crate::linux::dbus::wire::{Message, Value};
    use mara_types::Color;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }

    static NEXT_ID: AtomicU32 = AtomicU32::new(1);

    struct State {
        id: String,
        title: String,
        tooltip: String,
        icon: RgbaIcon,
        overlay: Option<RgbaIcon>,
        badge: Option<u32>,
        menu: Vec<MenuItem>,
        menu_revision: u32,
    }

    pub(super) struct UnixTray {
        bus: DbusClient,
        state: Arc<Mutex<State>>,
    }

    impl Drop for UnixTray {
        fn drop(&mut self) {
            self.bus.close();
        }
    }

    fn pixmap_value(icon: &RgbaIcon) -> Value {
        let bytes = icon
            .to_argb_be()
            .into_iter()
            .map(Value::Byte)
            .collect::<Vec<_>>();
        Value::Array {
            elem_sig: "(iiay)".into(),
            items: vec![Value::Struct(vec![
                Value::Int32(icon.width as i32),
                Value::Int32(icon.height as i32),
                Value::Array {
                    elem_sig: "y".into(),
                    items: bytes,
                },
            ])],
        }
    }

    fn empty_pixmap() -> Value {
        Value::Array {
            elem_sig: "(iiay)".into(),
            items: Vec::new(),
        }
    }

    fn sni_property(state: &State, name: &str) -> Option<Value> {
        let val = match name {
            "Category" => Value::String("ApplicationStatus".into()),
            "Id" => Value::String(state.id.clone()),
            "Title" => Value::String(state.title.clone()),
            "Status" => Value::String("Active".into()),
            "IconName" => Value::String(String::new()),
            "IconPixmap" => pixmap_value(&state.icon),
            "OverlayIconName" => Value::String(String::new()),
            "OverlayIconPixmap" => {
                if let Some(ov) = &state.overlay {
                    pixmap_value(ov)
                } else if let Some(n) = state.badge.filter(|&c| c > 0) {
                    let dot = RgbaIcon::badge_circle(16, n, Color::hex(0xdc2626));
                    pixmap_value(&dot)
                } else {
                    empty_pixmap()
                }
            }
            "ToolTip" => Value::Struct(vec![
                Value::String(String::new()),
                empty_pixmap(),
                Value::String(state.title.clone()),
                Value::String(state.tooltip.clone()),
            ]),
            "Menu" => Value::ObjectPath("/MenuBar".into()),
            "ItemIsMenu" => Value::Bool(false),
            _ => return None,
        };
        Some(val)
    }

    fn menu_item_props(item: &MenuItem) -> Value {
        let mut entries = Vec::new();
        match item {
            MenuItem::Action { label, enabled, .. } => {
                entries.push((
                    Value::String("label".into()),
                    Value::Variant(Box::new(Value::String(label.clone()))),
                ));
                entries.push((
                    Value::String("enabled".into()),
                    Value::Variant(Box::new(Value::Bool(*enabled))),
                ));
            }
            MenuItem::Check {
                label,
                checked,
                enabled,
                ..
            } => {
                entries.push((
                    Value::String("label".into()),
                    Value::Variant(Box::new(Value::String(label.clone()))),
                ));
                entries.push((
                    Value::String("enabled".into()),
                    Value::Variant(Box::new(Value::Bool(*enabled))),
                ));
                entries.push((
                    Value::String("toggle-type".into()),
                    Value::Variant(Box::new(Value::String("checkmark".into()))),
                ));
                entries.push((
                    Value::String("toggle-state".into()),
                    Value::Variant(Box::new(Value::Int32(i32::from(*checked)))),
                ));
            }
            MenuItem::Separator => {
                entries.push((
                    Value::String("type".into()),
                    Value::Variant(Box::new(Value::String("separator".into()))),
                ));
            }
        }
        Value::Dict {
            key_sig: "s".into(),
            val_sig: "v".into(),
            entries,
        }
    }

    fn layout_value(menu: &[MenuItem]) -> Value {
        let children: Vec<Value> = menu
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                Value::Variant(Box::new(Value::Struct(vec![
                    Value::Int32((idx + 1) as i32),
                    menu_item_props(item),
                    Value::Array {
                        elem_sig: "v".into(),
                        items: Vec::new(),
                    },
                ])))
            })
            .collect();
        Value::Struct(vec![
            Value::Int32(0),
            Value::Dict {
                key_sig: "s".into(),
                val_sig: "v".into(),
                entries: vec![(
                    Value::String("children-display".into()),
                    Value::Variant(Box::new(Value::String("submenu".into()))),
                )],
            },
            Value::Array {
                elem_sig: "v".into(),
                items: children,
            },
        ])
    }

    fn handle_method(
        msg: &Message,
        state: &Arc<Mutex<State>>,
        on_event: &EventTx<TrayEvent>,
    ) -> Option<Vec<Value>> {
        let iface = msg.interface.as_deref().unwrap_or("");
        let member = msg.member.as_deref().unwrap_or("");
        match (iface, member) {
            ("org.freedesktop.DBus.Properties", "Get") => {
                let prop = msg.body.get(1).and_then(Value::as_str)?;
                let st = lock(state);
                let v = sni_property(&st, prop)?;
                Some(vec![Value::Variant(Box::new(v))])
            }
            ("org.freedesktop.DBus.Properties", "GetAll") => {
                let st = lock(state);
                let keys = [
                    "Category",
                    "Id",
                    "Title",
                    "Status",
                    "IconName",
                    "IconPixmap",
                    "OverlayIconName",
                    "OverlayIconPixmap",
                    "ToolTip",
                    "Menu",
                    "ItemIsMenu",
                ];
                let entries = keys
                    .into_iter()
                    .filter_map(|k| {
                        sni_property(&st, k)
                            .map(|v| (Value::String(k.into()), Value::Variant(Box::new(v))))
                    })
                    .collect();
                Some(vec![Value::Dict {
                    key_sig: "s".into(),
                    val_sig: "v".into(),
                    entries,
                }])
            }
            ("org.kde.StatusNotifierItem", "Activate") => {
                on_event.send(TrayEvent::Click);
                Some(Vec::new())
            }
            ("org.kde.StatusNotifierItem", "SecondaryActivate") => {
                on_event.send(TrayEvent::DoubleClick);
                Some(Vec::new())
            }
            ("com.canonical.dbusmenu", "GetLayout") => {
                let st = lock(state);
                Some(vec![
                    Value::Uint32(st.menu_revision),
                    layout_value(&st.menu),
                ])
            }
            ("com.canonical.dbusmenu", "AboutToShow") => Some(vec![Value::Bool(false)]),
            ("com.canonical.dbusmenu", "GetGroupProperties") => Some(vec![Value::Array {
                elem_sig: "(ia{sv})".into(),
                items: Vec::new(),
            }]),
            ("com.canonical.dbusmenu", "Event") => {
                let item_id = msg.body.first().and_then(Value::as_i32).unwrap_or(0);
                let kind = msg.body.get(1).and_then(Value::as_str).unwrap_or("");
                if kind == "clicked" && item_id > 0 {
                    let idx = (item_id - 1) as usize;
                    let mut st = lock(state);
                    match st.menu.get_mut(idx) {
                        Some(MenuItem::Action { id, .. }) => {
                            on_event.send(TrayEvent::MenuClick(id.clone()));
                        }
                        Some(MenuItem::Check { id, checked, .. }) => {
                            *checked = !*checked;
                            let ev = TrayEvent::MenuToggle {
                                id: id.clone(),
                                checked: *checked,
                            };
                            st.menu_revision = st.menu_revision.wrapping_add(1);
                            on_event.send(ev);
                        }
                        _ => {}
                    }
                }
                Some(Vec::new())
            }
            _ => None,
        }
    }

    impl UnixTray {
        pub(super) fn new(config: TrayConfig, on_event: EventTx<TrayEvent>) -> Result<Self> {
            let bus = DbusClient::connect_session()?;
            let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let bus_name = format!("org.kde.StatusNotifierItem-{}-{n}", std::process::id());
            bus.request_name(&bus_name)?;

            let state = Arc::new(Mutex::new(State {
                id: config.id,
                title: config.title,
                tooltip: config.tooltip,
                icon: config.icon,
                overlay: config.overlay_icon,
                badge: config.badge,
                menu: config.menu,
                menu_revision: 1,
            }));
            let st_handler = state.clone();
            bus.set_method_handler(move |msg| handle_method(msg, &st_handler, &on_event));

            // Register if a watcher (desktop panel) is present on the bus.
            let _ = bus.call_timeout(
                "org.kde.StatusNotifierWatcher",
                "/StatusNotifierWatcher",
                "org.kde.StatusNotifierWatcher",
                "RegisterStatusNotifierItem",
                vec![Value::String(bus_name)],
                std::time::Duration::from_millis(800),
            );
            Ok(Self { bus, state })
        }

        pub(super) fn set_tooltip(&self, tooltip: &str) -> Result<()> {
            lock(&self.state).tooltip = tooltip.to_owned();
            let _ = self.bus.send_signal(
                "/StatusNotifierItem",
                "org.kde.StatusNotifierItem",
                "NewToolTip",
                Vec::new(),
            );
            Ok(())
        }

        pub(super) fn set_icon(&self, icon: RgbaIcon) -> Result<()> {
            lock(&self.state).icon = icon;
            let _ = self.bus.send_signal(
                "/StatusNotifierItem",
                "org.kde.StatusNotifierItem",
                "NewIcon",
                Vec::new(),
            );
            Ok(())
        }

        pub(super) fn set_overlay_icon(&self, overlay: Option<RgbaIcon>) -> Result<()> {
            lock(&self.state).overlay = overlay;
            let _ = self.bus.send_signal(
                "/StatusNotifierItem",
                "org.kde.StatusNotifierItem",
                "NewOverlayIcon",
                Vec::new(),
            );
            Ok(())
        }

        pub(super) fn set_badge(&self, count: Option<u32>) -> Result<()> {
            lock(&self.state).badge = count;
            let _ = self.bus.send_signal(
                "/StatusNotifierItem",
                "org.kde.StatusNotifierItem",
                "NewOverlayIcon",
                Vec::new(),
            );
            Ok(())
        }

        pub(super) fn set_menu(&self, menu: Vec<MenuItem>) -> Result<()> {
            let rev = {
                let mut st = lock(&self.state);
                st.menu = menu;
                st.menu_revision = st.menu_revision.wrapping_add(1);
                st.menu_revision
            };
            let _ = self.bus.send_signal(
                "/MenuBar",
                "com.canonical.dbusmenu",
                "LayoutUpdated",
                vec![Value::Uint32(rev), Value::Int32(0)],
            );
            Ok(())
        }
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::DesktopError;
    use crate::taskbar::win::create_hicon;
    use mara_types::Color;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
    use std::thread::{self, JoinHandle};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
        DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HICON, HWND_MESSAGE,
        MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PostMessageW,
        RegisterClassW, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
        TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_QUIT,
        WM_RBUTTONUP, WNDCLASSW,
    };
    use windows::core::PCWSTR;

    const WM_TRAY: u32 = WM_APP + 10;
    const WM_SYNC: u32 = WM_APP + 11;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }

    struct Shared {
        tooltip: String,
        icon: RgbaIcon,
        overlay: Option<RgbaIcon>,
        badge: Option<u32>,
        menu: Vec<MenuItem>,
        on_event: EventTx<TrayEvent>,
    }

    static TRAY_SHARED: OnceLock<Mutex<Option<Arc<Mutex<Shared>>>>> = OnceLock::new();

    fn shared_slot() -> &'static Mutex<Option<Arc<Mutex<Shared>>>> {
        TRAY_SHARED.get_or_init(|| Mutex::new(None))
    }

    fn compose_icon(st: &Shared) -> RgbaIcon {
        if let Some(ov) = &st.overlay {
            let mut out = st.icon.clone();
            let ox = out.width.saturating_sub(ov.width);
            for y in 0..ov.height.min(out.height) {
                for x in 0..ov.width.min(out.width) {
                    let si = ((y * ov.width + x) * 4) as usize;
                    if ov.rgba[si + 3] > 0 {
                        let di = ((y * out.width + ox + x) * 4) as usize;
                        out.rgba[di..di + 4].copy_from_slice(&ov.rgba[si..si + 4]);
                    }
                }
            }
            out
        } else if st.badge.is_some_and(|c| c > 0) {
            st.icon.with_dot(Color::hex(0xdc2626))
        } else {
            st.icon.clone()
        }
    }

    fn fill_tip(buf: &mut [u16; 128], tip: &str) {
        buf.fill(0);
        for (i, ch) in tip.encode_utf16().take(127).enumerate() {
            buf[i] = ch;
        }
    }

    fn update_nid(
        hwnd: HWND,
        st: &Shared,
        message: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE,
    ) {
        let icon = compose_icon(st);
        let hicon = create_hicon(&icon).unwrap_or_else(|_| HICON::default());
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: hicon,
            ..Default::default()
        };
        fill_tip(&mut nid.szTip, &st.tooltip);
        // SAFETY: `nid.cbSize` and all referenced fields are valid for the call.
        unsafe {
            let _ = Shell_NotifyIconW(message, &nid);
            if !hicon.is_invalid() {
                let _ = DestroyIcon(hicon);
            }
        }
    }

    fn show_menu(hwnd: HWND, shared: &Arc<Mutex<Shared>>) {
        // SAFETY: creates a temporary popup menu owned by this call.
        let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };
        let snapshot = lock(shared).menu.clone();
        for (idx, item) in snapshot.iter().enumerate() {
            let cmd = idx + 1;
            match item {
                // SAFETY: `hmenu` is the live menu made above.
                MenuItem::Separator => unsafe {
                    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                },
                MenuItem::Action { label, enabled, .. } => {
                    let flags = MF_STRING
                        | if *enabled {
                            Default::default()
                        } else {
                            MF_GRAYED
                        };
                    let wlabel = wide(label);
                    // SAFETY: `hmenu` is live and `wlabel` is NUL-terminated; the menu copies it.
                    unsafe {
                        let _ = AppendMenuW(hmenu, flags, cmd, PCWSTR(wlabel.as_ptr()));
                    }
                }
                MenuItem::Check {
                    label,
                    checked,
                    enabled,
                    ..
                } => {
                    let flags = MF_STRING
                        | if *checked { MF_CHECKED } else { MF_UNCHECKED }
                        | if *enabled {
                            Default::default()
                        } else {
                            MF_GRAYED
                        };
                    let wlabel = wide(label);
                    // SAFETY: `hmenu` is live and `wlabel` is NUL-terminated; the menu copies it.
                    unsafe {
                        let _ = AppendMenuW(hmenu, flags, cmd, PCWSTR(wlabel.as_ptr()));
                    }
                }
            }
        }
        let mut pt = POINT::default();
        // SAFETY: `pt` is a valid stack `POINT`.
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
        }
        // SAFETY: `TPM_RETURNCMD` returns the chosen command id synchronously.
        let chosen = unsafe {
            TrackPopupMenu(
                hmenu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                Some(0),
                hwnd,
                None,
            )
        };
        // SAFETY: destroys the temporary popup menu.
        unsafe {
            let _ = DestroyMenu(hmenu);
        }
        if chosen.0 > 0 {
            let idx = (chosen.0 - 1) as usize;
            let mut st = lock(shared);
            let event = match st.menu.get_mut(idx) {
                Some(MenuItem::Action { id, .. }) => Some(TrayEvent::MenuClick(id.clone())),
                Some(MenuItem::Check { id, checked, .. }) => {
                    *checked = !*checked;
                    Some(TrayEvent::MenuToggle {
                        id: id.clone(),
                        checked: *checked,
                    })
                }
                _ => None,
            };
            if let Some(ev) = event {
                st.on_event.send(ev);
            }
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let shared = lock(shared_slot()).clone();
        match msg {
            WM_TRAY => {
                if let Some(shared) = shared {
                    match lparam.0 as u32 {
                        WM_LBUTTONUP => {
                            lock(&shared).on_event.send(TrayEvent::Click);
                        }
                        WM_LBUTTONDBLCLK => {
                            lock(&shared).on_event.send(TrayEvent::DoubleClick);
                        }
                        WM_RBUTTONUP => show_menu(hwnd, &shared),
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_SYNC => {
                if let Some(shared) = shared {
                    let st = lock(&shared);
                    update_nid(hwnd, &st, NIM_MODIFY);
                }
                LRESULT(0)
            }
            // SAFETY: default processing for all other window messages.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    pub(super) struct WinTray {
        hwnd: isize,
        shared: Arc<Mutex<Shared>>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for WinTray {
        fn drop(&mut self) {
            // SAFETY: posting WM_QUIT stops the tray thread which removes the icon and destroys HWND.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_QUIT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
            *lock(shared_slot()) = None;
        }
    }

    impl WinTray {
        pub(super) fn new(config: TrayConfig, on_event: EventTx<TrayEvent>) -> Result<Self> {
            let shared = Arc::new(Mutex::new(Shared {
                tooltip: config.tooltip,
                icon: config.icon,
                overlay: config.overlay_icon,
                badge: config.badge,
                menu: config.menu,
                on_event,
            }));
            *lock(shared_slot()) = Some(shared.clone());

            let (ready_tx, ready_rx) = mpsc::channel::<Result<isize>>();
            let shared_bg = shared.clone();
            let thread = thread::Builder::new()
                .name("mara-tray".into())
                .spawn(move || {
                    let class_name = wide("MaraTrayWindowClass");
                    // SAFETY: obtains module handle for window class registration.
                    let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wnd_proc),
                        hInstance: hinst.into(),
                        lpszClassName: PCWSTR(class_name.as_ptr()),
                        ..Default::default()
                    };
                    // SAFETY: registering the same class twice is harmless.
                    unsafe {
                        let _ = RegisterClassW(&wc);
                    }
                    // SAFETY: creates a hidden message-only window for tray notifications.
                    let hwnd = match unsafe {
                        CreateWindowExW(
                            WINDOW_EX_STYLE(0),
                            PCWSTR(class_name.as_ptr()),
                            PCWSTR(class_name.as_ptr()),
                            Default::default(),
                            0,
                            0,
                            0,
                            0,
                            Some(HWND_MESSAGE),
                            None,
                            Some(hinst.into()),
                            None,
                        )
                    } {
                        Ok(h) => h,
                        Err(e) => {
                            let _ = ready_tx.send(Err(DesktopError::Os(format!(
                                "CreateWindowExW(tray) failed: {e}"
                            ))));
                            return;
                        }
                    };
                    {
                        let st = lock(&shared_bg);
                        update_nid(hwnd, &st, NIM_ADD);
                    }
                    let _ = ready_tx.send(Ok(hwnd.0 as isize));

                    let mut msg = MSG::default();
                    // SAFETY: standard Win32 message loop for this thread.
                    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                        // SAFETY: `msg` was just filled by `GetMessageW`.
                        unsafe {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    let nid = NOTIFYICONDATAW {
                        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                        hWnd: hwnd,
                        uID: 1,
                        ..Default::default()
                    };
                    // SAFETY: removes the tray icon and destroys the message-only window.
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                        let _ = DestroyWindow(hwnd);
                    }
                })
                .map_err(|e| DesktopError::Os(format!("spawn tray thread failed: {e}")))?;

            let hwnd = ready_rx
                .recv()
                .map_err(|_| DesktopError::Os("tray thread exited early".into()))??;
            Ok(Self {
                hwnd,
                shared,
                thread: Some(thread),
            })
        }

        fn notify_sync(&self) -> Result<()> {
            // SAFETY: wakes the tray window thread to call Shell_NotifyIconW(NIM_MODIFY).
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_SYNC,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            Ok(())
        }

        pub(super) fn set_tooltip(&self, tooltip: &str) -> Result<()> {
            lock(&self.shared).tooltip = tooltip.to_owned();
            self.notify_sync()
        }

        pub(super) fn set_icon(&self, icon: RgbaIcon) -> Result<()> {
            lock(&self.shared).icon = icon;
            self.notify_sync()
        }

        pub(super) fn set_overlay_icon(&self, overlay: Option<RgbaIcon>) -> Result<()> {
            lock(&self.shared).overlay = overlay;
            self.notify_sync()
        }

        pub(super) fn set_badge(&self, count: Option<u32>) -> Result<()> {
            lock(&self.shared).badge = count;
            self.notify_sync()
        }

        pub(super) fn set_menu(&self, menu: Vec<MenuItem>) -> Result<()> {
            lock(&self.shared).menu = menu;
            Ok(())
        }
    }
}
