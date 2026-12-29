//! Global keyboard shortcuts, including key-up events for push-to-talk.

use crate::events::EventTx;
use crate::{DesktopError, Result};
use mara_types::Modifiers;

/// Keys supported for global shortcut registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ShortcutKey {
    Char(char),
    Function(u8),
    Space,
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
}

/// A modifier + key combination for global shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: ShortcutKey,
}

impl Shortcut {
    pub const fn new(modifiers: Modifiers, key: ShortcutKey) -> Self {
        Self { modifiers, key }
    }

    /// Parses a string like `"Ctrl+Shift+Space"` or `"Ctrl+Alt+Shift+F19"`.
    pub fn parse(spec: &str) -> Result<Self> {
        let mut modifiers = Modifiers::NONE;
        let parts: Vec<&str> = spec.split('+').map(str::trim).collect();
        let Some((key_str, mod_parts)) = parts.split_last() else {
            return Err(DesktopError::InvalidInput("empty shortcut".into()));
        };
        for m in mod_parts {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.control = true,
                "shift" => modifiers.shift = true,
                "alt" | "option" => modifiers.alt = true,
                "super" | "meta" | "win" | "cmd" => modifiers.super_key = true,
                other => {
                    return Err(DesktopError::InvalidInput(format!(
                        "unknown modifier {other:?}"
                    )));
                }
            }
        }
        let lower = key_str.to_ascii_lowercase();
        let key = match lower.as_str() {
            "space" => ShortcutKey::Space,
            "enter" | "return" => ShortcutKey::Enter,
            "escape" | "esc" => ShortcutKey::Escape,
            "tab" => ShortcutKey::Tab,
            "backspace" => ShortcutKey::Backspace,
            "delete" | "del" => ShortcutKey::Delete,
            "home" => ShortcutKey::Home,
            "end" => ShortcutKey::End,
            "pageup" | "pgup" => ShortcutKey::PageUp,
            "pagedown" | "pgdn" => ShortcutKey::PageDown,
            "up" | "arrowup" => ShortcutKey::ArrowUp,
            "down" | "arrowdown" => ShortcutKey::ArrowDown,
            "left" | "arrowleft" => ShortcutKey::ArrowLeft,
            "right" | "arrowright" => ShortcutKey::ArrowRight,
            _ if lower.starts_with('f') => {
                let n: u8 = lower[1..]
                    .parse()
                    .map_err(|_| DesktopError::InvalidInput(format!("invalid key {key_str:?}")))?;
                if !(1..=24).contains(&n) {
                    return Err(DesktopError::InvalidInput(format!(
                        "function key out of range: {key_str:?}"
                    )));
                }
                ShortcutKey::Function(n)
            }
            _ => {
                let mut chars = lower.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) if c.is_ascii_alphanumeric() => ShortcutKey::Char(c),
                    _ => {
                        return Err(DesktopError::InvalidInput(format!(
                            "unsupported shortcut key {key_str:?}"
                        )));
                    }
                }
            }
        };
        Ok(Self { modifiers, key })
    }
}

/// Delivered when a registered global shortcut is pressed or released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutEvent {
    pub id: u32,
    pub pressed: bool,
}

/// Backend handle for global shortcuts.
pub struct GlobalShortcuts {
    #[cfg(windows)]
    inner: win::WinShortcuts,
    #[cfg(all(unix, not(target_os = "macos")))]
    inner: unix::UnixShortcuts,
}

impl std::fmt::Debug for GlobalShortcuts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlobalShortcuts")
            .field("supports_key_up", &self.supports_key_up())
            .finish()
    }
}

impl GlobalShortcuts {
    /// Creates a global shortcut manager that emits events on `on_event`.
    pub fn new(on_event: EventTx<ShortcutEvent>) -> Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                inner: win::WinShortcuts::new(on_event)?,
            })
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            Ok(Self {
                inner: unix::UnixShortcuts::new(on_event)?,
            })
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = on_event;
            Err(DesktopError::Unsupported(
                "global shortcuts not implemented on this OS",
            ))
        }
    }

    /// Registers a global shortcut. When `track_key_up` is true (push-to-talk),
    /// the backend also delivers `pressed: false` when the key is released.
    pub fn register(&self, id: u32, shortcut: Shortcut, track_key_up: bool) -> Result<()> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.register(id, shortcut, track_key_up)
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = (id, shortcut, track_key_up);
            Err(DesktopError::Unsupported(
                "global shortcuts not implemented on this OS",
            ))
        }
    }

    /// Removes a previously registered shortcut.
    pub fn unregister(&self, id: u32) -> Result<()> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.unregister(id)
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = id;
            Ok(())
        }
    }

    /// Returns `true` if the active backend reports key-up events.
    pub fn supports_key_up(&self) -> bool {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.supports_key_up()
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            false
        }
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::collections::HashMap;
    use std::sync::mpsc;
    use std::sync::{Mutex, OnceLock, PoisonError};
    use std::thread::{self, JoinHandle};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
        UnregisterHotKey,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DefWindowProcW, DispatchMessageW, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG,
        PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
        WH_KEYBOARD_LL, WM_APP, WM_HOTKEY, WM_KEYUP, WM_QUIT, WM_SYSKEYUP,
    };

    const MSG_REGISTER: u32 = WM_APP + 1;
    const MSG_UNREGISTER: u32 = WM_APP + 2;

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }

    struct ActiveKeyUp {
        id: u32,
        vk: u32,
        on_event: EventTx<ShortcutEvent>,
        hook: isize,
        owner_thread: u32,
    }

    // Low-level hook state: active only while a PTT hotkey is held down, and
    // checks strictly the registered vk without recording any keystrokes.
    static PTT_STATE: OnceLock<Mutex<Option<ActiveKeyUp>>> = OnceLock::new();

    fn ptt_slot() -> &'static Mutex<Option<ActiveKeyUp>> {
        PTT_STATE.get_or_init(|| Mutex::new(None))
    }

    unsafe extern "system" fn key_up_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && (wparam.0 as u32 == WM_KEYUP || wparam.0 as u32 == WM_SYSKEYUP) {
            // SAFETY: when `code >= 0` on `WH_KEYBOARD_LL`, `lparam` points to a valid `KBDLLHOOKSTRUCT`.
            let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let done = {
                let mut slot = lock(ptt_slot());
                if let Some(active) = slot.as_ref()
                    && kb.vkCode == active.vk
                {
                    slot.take()
                } else {
                    None
                }
            };
            if let Some(active) = done {
                active.on_event.send(ShortcutEvent {
                    id: active.id,
                    pressed: false,
                });
                // SAFETY: unhook immediately on key-up so the hook never lingers.
                unsafe {
                    let _ = UnhookWindowsHookEx(HHOOK(active.hook as *mut _));
                }
            }
        }
        // SAFETY: always pass events along the hook chain.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    fn to_vk(key: ShortcutKey) -> Option<u32> {
        match key {
            ShortcutKey::Char(c) if c.is_ascii_alphabetic() => {
                Some(u32::from(c.to_ascii_uppercase() as u8))
            }
            ShortcutKey::Char(c) if c.is_ascii_digit() => Some(u32::from(c as u8)),
            ShortcutKey::Function(n) if (1..=24).contains(&n) => Some(0x6F + u32::from(n)),
            ShortcutKey::Space => Some(0x20),
            ShortcutKey::Enter => Some(0x0D),
            ShortcutKey::Escape => Some(0x1B),
            ShortcutKey::Tab => Some(0x09),
            ShortcutKey::Backspace => Some(0x08),
            ShortcutKey::Delete => Some(0x2E),
            ShortcutKey::Home => Some(0x24),
            ShortcutKey::End => Some(0x23),
            ShortcutKey::PageUp => Some(0x21),
            ShortcutKey::PageDown => Some(0x22),
            ShortcutKey::ArrowLeft => Some(0x25),
            ShortcutKey::ArrowUp => Some(0x26),
            ShortcutKey::ArrowRight => Some(0x27),
            ShortcutKey::ArrowDown => Some(0x28),
            _ => None,
        }
    }

    fn to_mods(m: Modifiers) -> HOT_KEY_MODIFIERS {
        let mut out = MOD_NOREPEAT;
        if m.control {
            out |= MOD_CONTROL;
        }
        if m.shift {
            out |= MOD_SHIFT;
        }
        if m.alt {
            out |= MOD_ALT;
        }
        if m.super_key {
            out |= MOD_WIN;
        }
        out
    }

    enum Cmd {
        Register {
            id: u32,
            shortcut: Shortcut,
            track_key_up: bool,
            reply: mpsc::Sender<Result<()>>,
        },
        Unregister {
            id: u32,
            reply: mpsc::Sender<Result<()>>,
        },
    }

    pub(super) struct WinShortcuts {
        cmds: mpsc::Sender<Cmd>,
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for WinShortcuts {
        fn drop(&mut self) {
            // Clear any active low-level hook belonging to this thread.
            let leftover = {
                let mut slot = lock(ptt_slot());
                if slot
                    .as_ref()
                    .is_some_and(|a| a.owner_thread == self.thread_id)
                {
                    slot.take()
                } else {
                    None
                }
            };
            if let Some(active) = leftover {
                // SAFETY: `active.hook` was installed by our message thread and not yet
                // removed; any thread may unhook it.
                unsafe {
                    let _ = UnhookWindowsHookEx(HHOOK(active.hook as *mut _));
                }
            }
            // SAFETY: posting WM_QUIT to our own dedicated message thread.
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    impl WinShortcuts {
        pub(super) fn new(on_event: EventTx<ShortcutEvent>) -> Result<Self> {
            let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
            let (ready_tx, ready_rx) = mpsc::channel::<u32>();
            let thread = thread::Builder::new()
                .name("mara-shortcuts".into())
                .spawn(move || {
                    let mut msg = MSG::default();
                    // SAFETY: `msg` outlives the call, which creates this thread's
                    // message queue before the thread id is handed out.
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                            &mut msg,
                            None,
                            0,
                            0,
                            windows::Win32::UI::WindowsAndMessaging::PM_NOREMOVE,
                        );
                    }
                    // SAFETY: `GetCurrentThreadId` has no preconditions.
                    let tid = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
                    let _ = ready_tx.send(tid);

                    let mut registered: HashMap<u32, (u32, bool)> = HashMap::new();
                    loop {
                        // SAFETY: standard Win32 message loop for this thread.
                        let res = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                        if res.0 <= 0 {
                            break;
                        }
                        match msg.message {
                            MSG_REGISTER => {
                                while let Ok(cmd) = cmd_rx.try_recv() {
                                    handle_cmd(cmd, tid, &mut registered);
                                }
                            }
                            MSG_UNREGISTER => {
                                while let Ok(cmd) = cmd_rx.try_recv() {
                                    handle_cmd(cmd, tid, &mut registered);
                                }
                            }
                            WM_HOTKEY => {
                                let id = msg.wParam.0 as u32;
                                on_event.send(ShortcutEvent { id, pressed: true });
                                if let Some(&(vk, true)) = registered.get(&id) {
                                    install_key_up_hook(tid, id, vk, on_event.clone());
                                }
                            }
                            // SAFETY: `msg` was just filled by `GetMessageW`.
                            _ => unsafe {
                                let _ = TranslateMessage(&msg);
                                DispatchMessageW(&msg);
                            },
                        }
                    }
                    for id in registered.into_keys() {
                        // SAFETY: unregister owned hotkeys before exiting thread.
                        unsafe {
                            let _ = UnregisterHotKey(None, id as i32);
                        }
                    }
                    let _ = (HWND::default(), DefWindowProcW);
                })
                .map_err(|e| DesktopError::Os(format!("spawn shortcut thread failed: {e}")))?;

            let thread_id = ready_rx
                .recv()
                .map_err(|_| DesktopError::Os("shortcut thread failed to start".into()))?;
            Ok(Self {
                cmds: cmd_tx,
                thread_id,
                thread: Some(thread),
            })
        }

        pub(super) fn register(
            &self,
            id: u32,
            shortcut: Shortcut,
            track_key_up: bool,
        ) -> Result<()> {
            let (tx, rx) = mpsc::channel();
            self.cmds
                .send(Cmd::Register {
                    id,
                    shortcut,
                    track_key_up,
                    reply: tx,
                })
                .map_err(|_| DesktopError::Os("shortcut thread closed".into()))?;
            // SAFETY: wakes our message loop thread to drain `cmds`.
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, MSG_REGISTER, WPARAM(0), LPARAM(0));
            }
            rx.recv()
                .map_err(|_| DesktopError::Os("shortcut thread exited".into()))?
        }

        pub(super) fn unregister(&self, id: u32) -> Result<()> {
            let (tx, rx) = mpsc::channel();
            self.cmds
                .send(Cmd::Unregister { id, reply: tx })
                .map_err(|_| DesktopError::Os("shortcut thread closed".into()))?;
            // SAFETY: wakes our message loop thread to drain `cmds`.
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, MSG_UNREGISTER, WPARAM(0), LPARAM(0));
            }
            rx.recv()
                .map_err(|_| DesktopError::Os("shortcut thread exited".into()))?
        }

        pub(super) fn supports_key_up(&self) -> bool {
            true
        }
    }

    fn handle_cmd(cmd: Cmd, _tid: u32, registered: &mut HashMap<u32, (u32, bool)>) {
        match cmd {
            Cmd::Register {
                id,
                shortcut,
                track_key_up,
                reply,
            } => {
                let Some(vk) = to_vk(shortcut.key) else {
                    let _ = reply.send(Err(DesktopError::InvalidInput("unsupported key".into())));
                    return;
                };
                // SAFETY: registering hotkey with the current message thread (`hwnd = None`).
                let res =
                    unsafe { RegisterHotKey(None, id as i32, to_mods(shortcut.modifiers), vk) };
                match res {
                    Ok(()) => {
                        registered.insert(id, (vk, track_key_up));
                        let _ = reply.send(Ok(()));
                    }
                    Err(e) => {
                        let _ = reply
                            .send(Err(DesktopError::Os(format!("RegisterHotKey failed: {e}"))));
                    }
                }
            }
            Cmd::Unregister { id, reply } => {
                registered.remove(&id);
                // SAFETY: unregisters hotkey id previously registered on this thread.
                let _ = unsafe { UnregisterHotKey(None, id as i32) };
                let _ = reply.send(Ok(()));
            }
        }
    }

    fn install_key_up_hook(owner_thread: u32, id: u32, vk: u32, on_event: EventTx<ShortcutEvent>) {
        let mut slot = lock(ptt_slot());
        if slot.is_some() {
            return;
        }
        // SAFETY: `GetModuleHandleW(None)` returns current process module handle for WH_KEYBOARD_LL.
        let hmod = unsafe { GetModuleHandleW(None) }.ok();
        // SAFETY: `key_up_hook` is an `extern "system"` function valid for the lifetime of the process.
        let Ok(hook) = (unsafe {
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_up_hook), hmod.map(Into::into), 0)
        }) else {
            return;
        };
        *slot = Some(ActiveKeyUp {
            id,
            vk,
            on_event,
            hook: hook.0 as isize,
            owner_thread,
        });
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod unix {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, KeyButMask, ModMask};

    enum Backend {
        X11 {
            cmds: mpsc::Sender<Cmd>,
            stop: Arc<AtomicBool>,
            thread: Option<JoinHandle<()>>,
        },
        WaylandPortal {
            bus: crate::linux::dbus::conn::DbusClient,
            session_path: String,
            registered: Arc<std::sync::Mutex<HashMap<String, u32>>>,
        },
    }

    enum Cmd {
        Register(u32, Shortcut, mpsc::Sender<Result<()>>),
        Unregister(u32, mpsc::Sender<Result<()>>),
    }

    pub(super) struct UnixShortcuts {
        backend: Backend,
    }

    impl Drop for UnixShortcuts {
        fn drop(&mut self) {
            match &mut self.backend {
                Backend::X11 { stop, thread, .. } => {
                    stop.store(true, Ordering::Release);
                    if let Some(t) = thread.take() {
                        let _ = t.join();
                    }
                }
                Backend::WaylandPortal { bus, .. } => {
                    bus.close();
                }
            }
        }
    }

    impl UnixShortcuts {
        pub(super) fn new(on_event: EventTx<ShortcutEvent>) -> Result<Self> {
            let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
            if is_wayland && let Ok(portal) = try_wayland_portal(on_event.clone()) {
                return Ok(Self { backend: portal });
            }
            match start_x11(on_event) {
                Ok(x11) => Ok(Self { backend: x11 }),
                Err(_) if is_wayland => Err(DesktopError::Unsupported(
                    "Wayland compositor does not expose org.freedesktop.portal.GlobalShortcuts and X11 fallback failed",
                )),
                Err(e) => Err(e),
            }
        }

        pub(super) fn register(
            &self,
            id: u32,
            shortcut: Shortcut,
            _track_key_up: bool,
        ) -> Result<()> {
            match &self.backend {
                Backend::X11 { cmds, .. } => {
                    let (tx, rx) = mpsc::channel();
                    cmds.send(Cmd::Register(id, shortcut, tx))
                        .map_err(|_| DesktopError::Os("X11 shortcut thread stopped".into()))?;
                    rx.recv()
                        .map_err(|_| DesktopError::Os("X11 shortcut thread exited".into()))?
                }
                Backend::WaylandPortal {
                    bus,
                    session_path,
                    registered,
                } => {
                    use crate::linux::dbus::wire::Value;
                    let shortcut_id = format!("mara-{id}");
                    let trigger = format_portal_trigger(shortcut);
                    registered
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert(shortcut_id.clone(), id);
                    let entry = Value::Struct(vec![
                        Value::String(shortcut_id),
                        Value::Dict {
                            key_sig: "s".into(),
                            val_sig: "v".into(),
                            entries: vec![
                                (
                                    Value::String("description".into()),
                                    Value::Variant(Box::new(Value::String(format!(
                                        "Mara shortcut {id}"
                                    )))),
                                ),
                                (
                                    Value::String("preferred_trigger".into()),
                                    Value::Variant(Box::new(Value::String(trigger))),
                                ),
                            ],
                        },
                    ]);
                    let _ = bus.call(
                        "org.freedesktop.portal.Desktop",
                        "/org/freedesktop/portal/desktop",
                        "org.freedesktop.portal.GlobalShortcuts",
                        "BindShortcuts",
                        vec![
                            Value::ObjectPath(session_path.clone()),
                            Value::Array {
                                elem_sig: "(sa{sv})".into(),
                                items: vec![entry],
                            },
                            Value::String(String::new()),
                            Value::Dict {
                                key_sig: "s".into(),
                                val_sig: "v".into(),
                                entries: Vec::new(),
                            },
                        ],
                    )?;
                    Ok(())
                }
            }
        }

        pub(super) fn unregister(&self, id: u32) -> Result<()> {
            match &self.backend {
                Backend::X11 { cmds, .. } => {
                    let (tx, rx) = mpsc::channel();
                    cmds.send(Cmd::Unregister(id, tx))
                        .map_err(|_| DesktopError::Os("X11 shortcut thread stopped".into()))?;
                    rx.recv()
                        .map_err(|_| DesktopError::Os("X11 shortcut thread exited".into()))?
                }
                Backend::WaylandPortal { registered, .. } => {
                    let mut map = registered
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    map.retain(|_, v| *v != id);
                    Ok(())
                }
            }
        }

        pub(super) fn supports_key_up(&self) -> bool {
            true
        }
    }

    fn format_portal_trigger(s: Shortcut) -> String {
        let mut parts = Vec::new();
        if s.modifiers.control {
            parts.push("CTRL");
        }
        if s.modifiers.shift {
            parts.push("SHIFT");
        }
        if s.modifiers.alt {
            parts.push("ALT");
        }
        if s.modifiers.super_key {
            parts.push("LOGO");
        }
        let key_owned;
        let key = match s.key {
            ShortcutKey::Char(c) => {
                key_owned = c.to_ascii_lowercase().to_string();
                key_owned.as_str()
            }
            ShortcutKey::Function(n) => {
                key_owned = format!("F{n}");
                key_owned.as_str()
            }
            ShortcutKey::Space => "space",
            ShortcutKey::Enter => "Return",
            ShortcutKey::Escape => "Escape",
            ShortcutKey::Tab => "Tab",
            ShortcutKey::Backspace => "BackSpace",
            ShortcutKey::Delete => "Delete",
            ShortcutKey::Home => "Home",
            ShortcutKey::End => "End",
            ShortcutKey::PageUp => "Page_Up",
            ShortcutKey::PageDown => "Page_Down",
            ShortcutKey::ArrowUp => "Up",
            ShortcutKey::ArrowDown => "Down",
            ShortcutKey::ArrowLeft => "Left",
            ShortcutKey::ArrowRight => "Right",
        };
        parts.push(key);
        parts.join("+")
    }

    fn try_wayland_portal(on_event: EventTx<ShortcutEvent>) -> Result<Backend> {
        use crate::linux::dbus::conn::DbusClient;
        use crate::linux::dbus::wire::Value;

        let bus = DbusClient::connect_session()?;
        let token = format!("mara_{}", std::process::id());
        let reply = bus.call_timeout(
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.GlobalShortcuts",
            "CreateSession",
            vec![Value::Dict {
                key_sig: "s".into(),
                val_sig: "v".into(),
                entries: vec![
                    (
                        Value::String("handle_token".into()),
                        Value::Variant(Box::new(Value::String(token.clone()))),
                    ),
                    (
                        Value::String("session_handle_token".into()),
                        Value::Variant(Box::new(Value::String(format!("s_{token}")))),
                    ),
                ],
            }],
            std::time::Duration::from_millis(800),
        )?;
        let _handle = reply.first().and_then(Value::as_str).ok_or_else(|| {
            bus.close();
            DesktopError::Unsupported("GlobalShortcuts portal did not return a request handle")
        })?;
        let unique = bus.unique_name().trim_start_matches(':').replace('.', "_");
        let session_path = format!("/org/freedesktop/portal/desktop/session/{unique}/s_{token}");
        let registered: Arc<std::sync::Mutex<HashMap<String, u32>>> =
            Arc::new(std::sync::Mutex::new(HashMap::new()));
        let map_sig = registered.clone();
        bus.add_match("type='signal',interface='org.freedesktop.portal.GlobalShortcuts'")?;
        bus.on_signal(move |msg| {
            let pressed = match msg.member.as_deref() {
                Some("Activated") => true,
                Some("Deactivated") => false,
                _ => return,
            };
            if let Some(sid) = msg.body.get(1).and_then(Value::as_str)
                && let Some(&id) = map_sig
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(sid)
            {
                on_event.send(ShortcutEvent { id, pressed });
            }
        });
        // Shared map so the signal handler sees shortcuts registered later.
        Ok(Backend::WaylandPortal {
            bus,
            session_path,
            registered,
        })
    }

    fn key_to_keysym(key: ShortcutKey) -> Option<u32> {
        match key {
            ShortcutKey::Char(c) if c.is_ascii_alphanumeric() => {
                Some(u32::from(c.to_ascii_lowercase()))
            }
            ShortcutKey::Function(n) if (1..=24).contains(&n) => Some(0xFFBD + u32::from(n)),
            ShortcutKey::Space => Some(0x0020),
            ShortcutKey::Enter => Some(0xFF0D),
            ShortcutKey::Escape => Some(0xFF1B),
            ShortcutKey::Tab => Some(0xFF09),
            ShortcutKey::Backspace => Some(0xFF08),
            ShortcutKey::Delete => Some(0xFFFF),
            ShortcutKey::Home => Some(0xFF50),
            ShortcutKey::End => Some(0xFF57),
            ShortcutKey::PageUp => Some(0xFF55),
            ShortcutKey::PageDown => Some(0xFF56),
            ShortcutKey::ArrowLeft => Some(0xFF51),
            ShortcutKey::ArrowUp => Some(0xFF52),
            ShortcutKey::ArrowRight => Some(0xFF53),
            ShortcutKey::ArrowDown => Some(0xFF54),
            _ => None,
        }
    }

    fn mods_to_mask(m: Modifiers) -> u16 {
        let mut mask = 0u16;
        if m.shift {
            mask |= u16::from(KeyButMask::SHIFT);
        }
        if m.control {
            mask |= u16::from(KeyButMask::CONTROL);
        }
        if m.alt {
            mask |= u16::from(KeyButMask::MOD1);
        }
        if m.super_key {
            mask |= u16::from(KeyButMask::MOD4);
        }
        mask
    }

    fn start_x11(on_event: EventTx<ShortcutEvent>) -> Result<Backend> {
        let (conn, screen_num) = x11rb::connect(None)
            .map_err(|e| DesktopError::Os(format!("X11 connect failed: {e}")))?;
        let root = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| DesktopError::Os("missing X11 root window".into()))?
            .root;
        let min_kc = conn.setup().min_keycode;
        let max_kc = conn.setup().max_keycode;
        let mapping = conn
            .get_keyboard_mapping(min_kc, max_kc - min_kc + 1)
            .map_err(|e| DesktopError::Os(format!("X11 keymap failed: {e}")))?
            .reply()
            .map_err(|e| DesktopError::Os(format!("X11 keymap reply failed: {e}")))?;

        let find_keycode = move |sym: u32| -> Option<u8> {
            let per = usize::from(mapping.keysyms_per_keycode);
            for (idx, chunk) in mapping.keysyms.chunks_exact(per).enumerate() {
                if chunk.contains(&sym) {
                    return Some(min_kc.saturating_add(idx as u8));
                }
            }
            None
        };

        let (cmds, cmd_rx) = mpsc::channel::<Cmd>();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();

        let thread = thread::Builder::new()
            .name("mara-x11-shortcuts".into())
            .spawn(move || {
                let extra_locks = [
                    0u16,
                    u16::from(KeyButMask::LOCK),
                    u16::from(KeyButMask::MOD2),
                    u16::from(KeyButMask::LOCK | KeyButMask::MOD2),
                ];
                let mut map: HashMap<(u8, u16), u32> = HashMap::new();
                let mut by_id: HashMap<u32, (u8, u16)> = HashMap::new();
                let mut pending_release: Option<(u32, u8, u32)> = None;

                while !stop_bg.load(Ordering::Acquire) {
                    while let Ok(cmd) = cmd_rx.try_recv() {
                        match cmd {
                            Cmd::Register(id, shortcut, reply) => {
                                let Some(sym) = key_to_keysym(shortcut.key) else {
                                    let _ = reply.send(Err(DesktopError::InvalidInput(
                                        "unsupported key".into(),
                                    )));
                                    continue;
                                };
                                let Some(kc) = find_keycode(sym) else {
                                    let _ = reply
                                        .send(Err(DesktopError::Os("keysym not in keymap".into())));
                                    continue;
                                };
                                let base_mask = mods_to_mask(shortcut.modifiers);
                                for extra in extra_locks {
                                    let _ = conn.grab_key(
                                        false,
                                        root,
                                        ModMask::from(base_mask | extra),
                                        kc,
                                        GrabMode::ASYNC,
                                        GrabMode::ASYNC,
                                    );
                                }
                                let _ = conn.flush();
                                map.insert((kc, base_mask), id);
                                by_id.insert(id, (kc, base_mask));
                                let _ = reply.send(Ok(()));
                            }
                            Cmd::Unregister(id, reply) => {
                                if let Some((kc, base_mask)) = by_id.remove(&id) {
                                    map.remove(&(kc, base_mask));
                                    for extra in extra_locks {
                                        let _ = conn.ungrab_key(
                                            kc,
                                            root,
                                            ModMask::from(base_mask | extra),
                                        );
                                    }
                                    let _ = conn.flush();
                                }
                                let _ = reply.send(Ok(()));
                            }
                        }
                    }

                    while let Ok(Some(ev)) = conn.poll_for_event() {
                        match ev {
                            Event::KeyPress(k) => {
                                let clean = u16::from(k.state)
                                    & !(u16::from(KeyButMask::LOCK) | u16::from(KeyButMask::MOD2));
                                if let Some((id, pkc, ptime)) = pending_release.take()
                                    && pkc == k.detail
                                    && ptime == k.time
                                {
                                    // Auto-repeat pair: suppress synthetic release+press.
                                    let _ = id;
                                    continue;
                                }
                                if let Some(&id) = map.get(&(k.detail, clean)) {
                                    on_event.send(ShortcutEvent { id, pressed: true });
                                }
                            }
                            Event::KeyRelease(k) => {
                                let clean = u16::from(k.state)
                                    & !(u16::from(KeyButMask::LOCK) | u16::from(KeyButMask::MOD2));
                                if let Some(&id) = map.get(&(k.detail, clean)) {
                                    pending_release = Some((id, k.detail, k.time));
                                }
                            }
                            _ => {}
                        }
                    }

                    if let Some((id, _, _)) = pending_release.take() {
                        on_event.send(ShortcutEvent { id, pressed: false });
                    }
                    thread::sleep(std::time::Duration::from_millis(10));
                }
                for (kc, base_mask) in by_id.into_values() {
                    for extra in extra_locks {
                        let _ = conn.ungrab_key(kc, root, ModMask::from(base_mask | extra));
                    }
                }
                let _ = conn.flush();
            })
            .map_err(|e| DesktopError::Os(format!("spawn X11 shortcut thread failed: {e}")))?;

        Ok(Backend::X11 {
            cmds,
            stop,
            thread: Some(thread),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcut_strings() {
        let s = Shortcut::parse("Ctrl+Shift+F19").expect("parse");
        assert!(s.modifiers.control && s.modifiers.shift && !s.modifiers.alt);
        assert_eq!(s.key, ShortcutKey::Function(19));
        assert!(Shortcut::parse("Ctrl+Nope").is_err());
    }
}
