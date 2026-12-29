//! Lazy Windows UI Automation subclass backed by `accesskit_windows::Adapter`.
//!
//! Unlike `accesskit_windows::SubclassingAdapter`, this subclass does NOT call
//! `accesskit_windows::Adapter::new` (or `UiaLookupId` / `UIAutomationCore`) at
//! window creation time. At rest there are zero extra threads and no UIA
//! allocations until the first `WM_GETOBJECT` for `UiaRootObjectId` or
//! `OBJID_CLIENT` arrives. On that first request it pulls the initial tree
//! synchronously from `WindowContent` so `AutomationElement::FromHandle`
//! never observes a `State::Placeholder` (`ControlType.Pane name=''`).

use super::access::{AccessEvent, AccessWindowEvent, RunIdPool, Source, build_tree_update};
use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use mara_scene::host::WindowContent;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetPropW, OBJID_CLIENT, RemovePropW, SendMessageW, SetPropW, WM_ENTERMENULOOP,
    WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE, WM_GETOBJECT, WM_KILLFOCUS, WM_NCDESTROY,
    WM_SETFOCUS,
};
use windows::core::{PCWSTR, w};
use winit::event_loop::EventLoopProxy;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId as WinitWindowId};

const ACCESS_SUBCLASS_ID: usize = 0x4D41_5242; // "MARB"
const PROP_NAME: PCWSTR = w!("MaraAccessState");
const UIA_ROOT_OBJECT_ID: i32 = -25; // Win32 UiaRootObjectId

type EventSender = Arc<dyn Fn(AccessWindowEvent) + Send + Sync>;

thread_local! {
    /// How many [`InCallback`] guards this thread holds.
    static CALLBACKS: Cell<u32> = const { Cell::new(0) };
}

/// Held while the event loop runs a callback, during which the content of a
/// window may be borrowed. Windows delivers sent messages whenever such code
/// pumps them, a clipboard read or a COM call for instance, and a screen reader
/// may ask for the tree right then.
pub(crate) struct InCallback(());

impl InCallback {
    pub(crate) fn enter() -> Self {
        CALLBACKS.set(CALLBACKS.get() + 1);
        Self(())
    }
}

impl Drop for InCallback {
    fn drop(&mut self) {
        CALLBACKS.set(CALLBACKS.get() - 1);
    }
}

struct CallbackAction {
    window_id: WinitWindowId,
    send: Arc<dyn Fn(AccessEvent) + Send + Sync>,
}

impl ActionHandler for CallbackAction {
    fn do_action(&mut self, request: ActionRequest) {
        (self.send)(AccessEvent {
            window_id: self.window_id,
            window_event: AccessWindowEvent::ActionRequested(request),
        });
    }
}

struct SyncActivation {
    initial: Option<TreeUpdate>,
    fallback: EventSender,
}

impl ActivationHandler for SyncActivation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        if let Some(tree) = self.initial.take() {
            return Some(tree);
        }
        (self.fallback)(AccessWindowEvent::InitialTreeRequested);
        None
    }
}

struct WinAccessState {
    hwnd: isize,
    window_id: WinitWindowId,
    send: Arc<dyn Fn(AccessEvent) + Send + Sync>,
    adapter: Option<accesskit_windows::Adapter>,
    is_focused: bool,
    /// The focused element is in another tree, a popup's or the window's.
    focus_elsewhere: bool,
    source: Source,
    /// A popup's first tree, made before it is asked for.
    initial: Option<TreeUpdate>,
    window_title: String,
    scale: f64,
    active: bool,
    needs_full: bool,
    busy: bool,
    destroyed: bool,
    content_ptr: Option<*mut dyn WindowContent>,
    runs: RunIdPool,
}

pub(crate) struct WinAccess {
    state: Rc<RefCell<WinAccessState>>,
}

impl WinAccess {
    pub(crate) fn new<T: From<AccessEvent> + Send + 'static>(
        window: &Window,
        proxy: EventLoopProxy<T>,
        title: String,
    ) -> Self {
        let window_id = window.id();
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as *mut c_void),
            _ => HWND::default(),
        };
        let scale = window.scale_factor();
        let send: Arc<dyn Fn(AccessEvent) + Send + Sync> = Arc::new(move |ev| {
            let _ = proxy.send_event(ev.into());
        });
        let state = Rc::new(RefCell::new(WinAccessState {
            hwnd: hwnd.0 as isize,
            window_id,
            send,
            adapter: None,
            is_focused: false,
            focus_elsewhere: false,
            source: Source::Window,
            initial: None,
            window_title: title,
            scale,
            active: false,
            needs_full: false,
            busy: false,
            destroyed: false,
            content_ptr: None,
            runs: RunIdPool::default(),
        }));
        if !hwnd.0.is_null() {
            install(hwnd, &state);
        }
        Self { state }
    }

    /// The provider of a popup window. It has no content to read by itself:
    /// its trees are handed to it.
    pub(crate) fn popup<T: From<AccessEvent> + Send + 'static>(
        window: &Window,
        proxy: EventLoopProxy<T>,
    ) -> Self {
        Self::new(window, proxy, String::new())
    }

    pub(crate) fn set_source(&mut self, source: Source) {
        let mut st = self.state.borrow_mut();
        if st.source != source {
            st.source = source;
            st.needs_full = st.active;
        }
    }

    pub(crate) fn set_focused(&mut self, focused: bool) {
        if self.state.borrow().is_focused != focused {
            focus_changed(&self.state, focused);
        }
    }

    /// Builds the provider of a popup now rather than when first asked for:
    /// nothing asks about a window it has not heard of, and focus events have
    /// to come from this one.
    pub(crate) fn activate_popup(&mut self, content: &mut dyn WindowContent, scale: f64) {
        let (source, hwnd) = {
            let mut st = self.state.borrow_mut();
            if st.active {
                return;
            }
            st.active = true;
            st.scale = scale;
            (st.source, HWND(st.hwnd as *mut c_void))
        };
        let Some(update) = source.take(content, true) else {
            self.state.borrow_mut().active = false;
            return;
        };
        {
            let mut st = self.state.borrow_mut();
            st.focus_elsewhere = update.focus_elsewhere;
            let built = build_tree_update(update, "", scale, source.offset(), true, &mut st.runs);
            st.initial = Some(built);
        }
        // SAFETY: a window of this thread. The message is handled here and now
        // by the subclass, which takes the tree; no `RefCell` borrow is held.
        unsafe {
            SendMessageW(
                hwnd,
                WM_GETOBJECT,
                Some(WPARAM(0)),
                Some(LPARAM(UIA_ROOT_OBJECT_ID as isize)),
            );
        }
        // UIA may have asked before and been given a placeholder.
        self.push_update(content, scale);
    }

    pub(crate) fn bind_content(&mut self, content: &mut dyn WindowContent) {
        let raw = content as *mut dyn WindowContent;
        // SAFETY: `content` is owned by `ManagedWindow`'s heap `Box`, and
        // `ManagedWindow::drop` calls `clear_content()` before `content` drops.
        let static_raw: *mut (dyn WindowContent + 'static) = unsafe { std::mem::transmute(raw) };
        self.state.borrow_mut().content_ptr = Some(static_raw);
    }

    pub(crate) fn clear_content(&mut self) {
        self.state.borrow_mut().content_ptr = None;
    }

    pub(crate) fn set_title(&mut self, title: String) {
        let mut st = self.state.borrow_mut();
        if st.window_title != title {
            st.window_title = title;
            if st.active {
                st.needs_full = true;
            }
        }
    }

    pub(crate) fn set_scale(&mut self, scale: f64) {
        self.state.borrow_mut().scale = scale;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.state.borrow().active
    }

    pub(crate) fn activate(&mut self, content: &mut dyn WindowContent, scale: f64) {
        {
            let mut st = self.state.borrow_mut();
            st.active = true;
            st.needs_full = true;
            st.scale = scale;
        }
        content.set_access_active(true);
        self.push_update(content, scale);
    }

    pub(crate) fn deactivate(&mut self, content: &mut dyn WindowContent) {
        let window = {
            let mut st = self.state.borrow_mut();
            st.active = false;
            st.needs_full = false;
            st.runs.clear();
            st.runs.shrink_to_fit();
            st.source == Source::Window
        };
        if window {
            content.set_access_active(false);
        }
    }

    pub(crate) fn handle_action(
        &mut self,
        request: ActionRequest,
        content: &mut dyn WindowContent,
        scale: f64,
    ) -> bool {
        let mapped = super::access::map_action_request(request, &self.state.borrow().runs);
        if let Some(mapped) = mapped {
            let ran = content.perform_access_action(mapped);
            self.push_update(content, scale);
            return ran;
        }
        false
    }

    pub(crate) fn push_update(&mut self, content: &mut dyn WindowContent, scale: f64) {
        let (full, title, source) = {
            let mut st = self.state.borrow_mut();
            if !st.active || st.adapter.is_none() || st.busy {
                return;
            }
            st.busy = true;
            st.scale = scale;
            (st.needs_full, st.window_title.clone(), st.source)
        };
        let update = source.take(content, full);
        if let Some(elsewhere) = update.as_ref().map(|u| u.focus_elsewhere) {
            let changed = self.state.borrow().focus_elsewhere != elsewhere;
            if changed {
                self.state.borrow_mut().focus_elsewhere = elsewhere;
                let focused = self.state.borrow().is_focused;
                focus_changed(&self.state, focused);
            }
        }
        let events = {
            let mut st = self.state.borrow_mut();
            st.busy = false;
            let Some(update) = update else {
                return;
            };
            st.needs_full = false;
            let runs = &mut st.runs;
            let built = build_tree_update(update, &title, scale, source.offset(), full, runs);
            st.adapter
                .as_mut()
                .and_then(|adapter| adapter.update_if_active(|| built))
        };
        // Raise outside the `RefCell` borrow in case UIA re-enters `WM_GETOBJECT`.
        if let Some(events) = events {
            events.raise();
        }
    }
}

impl Drop for WinAccess {
    fn drop(&mut self) {
        let (hwnd, destroyed) = {
            let mut st = self.state.borrow_mut();
            st.content_ptr = None;
            st.adapter = None;
            (HWND(st.hwnd as *mut c_void), st.destroyed)
        };
        if !destroyed && !hwnd.0.is_null() {
            // SAFETY: Removes our subclass and reclaims the boxed `Rc` if `WM_NCDESTROY` has not run yet.
            unsafe {
                let raw = GetPropW(hwnd, PROP_NAME).0 as *mut Rc<RefCell<WinAccessState>>;
                let _ = RemoveWindowSubclass(hwnd, Some(access_subclass_proc), ACCESS_SUBCLASS_ID);
                let _ = RemovePropW(hwnd, PROP_NAME);
                if !raw.is_null() {
                    drop(Box::from_raw(raw));
                }
            }
        }
    }
}

fn install(hwnd: HWND, state: &Rc<RefCell<WinAccessState>>) {
    let raw = Box::into_raw(Box::new(state.clone()));
    // SAFETY: `hwnd` is a window of this thread, and `raw` stays valid until
    // `WM_NCDESTROY` or `WinAccess::drop` removes the subclass.
    unsafe {
        let _ = SetPropW(hwnd, PROP_NAME, Some(HANDLE(raw.cast::<c_void>())));
        let _ = SetWindowSubclass(
            hwnd,
            Some(access_subclass_proc),
            ACCESS_SUBCLASS_ID,
            raw as usize,
        );
    }
}

fn live_scale(hwnd: HWND, fallback: f64) -> f64 {
    // SAFETY: `hwnd` is a live window handle.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi > 0 {
        f64::from(dpi) / 96.0
    } else {
        fallback
    }
}

fn focus_changed(state_rc: &Rc<RefCell<WinAccessState>>, focused: bool) {
    let events = {
        let mut st = state_rc.borrow_mut();
        st.is_focused = focused;
        let claims = focused && !st.focus_elsewhere;
        st.adapter
            .as_mut()
            .and_then(|adapter| adapter.update_window_focus_state(claims))
    };
    if let Some(events) = events {
        events.raise();
    }
}

unsafe extern "system" fn access_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid_subclass: usize,
    ref_data: usize,
) -> LRESULT {
    let state_ptr = ref_data as *mut Rc<RefCell<WinAccessState>>;
    if state_ptr.is_null() {
        // SAFETY: Forward unhandled messages when no state is attached.
        return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `state_ptr` lives until `WM_NCDESTROY` or `WinAccess::drop` removes this subclass.
    let state_rc = unsafe { (*state_ptr).clone() };

    match msg {
        WM_GETOBJECT => {
            let objid = (lparam.0 & 0xFFFF_FFFF) as i32;
            if objid < 0 && objid != UIA_ROOT_OBJECT_ID && objid != OBJID_CLIENT.0 {
                // Ignore MSAA requests for non-client parts so UIAutomationCore stays unloaded.
                // SAFETY: Standard forwarding to the previous window procedure.
                return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            }

            let mut initial_update = state_rc.borrow_mut().initial.take();
            if state_rc.borrow().adapter.is_none() {
                let scale = live_scale(hwnd, state_rc.borrow().scale);
                // Asked in the middle of a callback, the content is left alone
                // and the tree follows once the loop is idle again.
                let ptr = {
                    let mut st = state_rc.borrow_mut();
                    st.scale = scale;
                    let free = !st.busy && CALLBACKS.get() == 0;
                    let ptr = st.content_ptr.filter(|_| free);
                    st.busy |= ptr.is_some();
                    ptr
                };
                if let Some(ptr) = ptr {
                    // SAFETY: `ptr` is the content of this window, in a stable
                    // heap `Box` and cleared before it drops. No callback of
                    // the event loop is running and `busy` keeps our own calls
                    // out, so nothing else borrows it. The state is not borrowed
                    // while the content runs, which may send messages here.
                    let content = unsafe { &mut *ptr };
                    content.set_access_active(true);
                    let update = content.take_access_update(true);
                    let mut st = state_rc.borrow_mut();
                    st.active = true;
                    st.busy = false;
                    if let Some(update) = update {
                        let title = st.window_title.clone();
                        initial_update = Some(build_tree_update(
                            update,
                            &title,
                            scale,
                            (0, 0),
                            true,
                            &mut st.runs,
                        ));
                        st.needs_full = false;
                    }
                }
                let (window_id, send, focused) = {
                    let st = state_rc.borrow();
                    (
                        st.window_id,
                        st.send.clone(),
                        st.is_focused && !st.focus_elsewhere,
                    )
                };
                let adapter = accesskit_windows::Adapter::new(
                    accesskit_windows::HWND(hwnd.0),
                    focused,
                    CallbackAction { window_id, send },
                );
                state_rc.borrow_mut().adapter.get_or_insert(adapter);
            }

            let result = {
                let mut st = state_rc.borrow_mut();
                let window_id = st.window_id;
                let send = st.send.clone();
                let fallback: EventSender = Arc::new(move |window_event| {
                    send(AccessEvent {
                        window_id,
                        window_event,
                    });
                });
                let mut activation = SyncActivation {
                    initial: initial_update,
                    fallback,
                };
                st.adapter.as_mut().and_then(|adapter| {
                    adapter.handle_wm_getobject(
                        accesskit_windows::WPARAM(wparam.0),
                        accesskit_windows::LPARAM(lparam.0),
                        &mut activation,
                    )
                })
            };
            // Borrow is dropped before `res.into()` calls `UiaReturnRawElementProvider`.
            if let Some(res) = result {
                let ak_lresult: accesskit_windows::LRESULT = res.into();
                return LRESULT(ak_lresult.0);
            }
        }
        WM_SETFOCUS | WM_EXITMENULOOP | WM_EXITSIZEMOVE => focus_changed(&state_rc, true),
        WM_KILLFOCUS | WM_ENTERMENULOOP | WM_ENTERSIZEMOVE => focus_changed(&state_rc, false),
        WM_NCDESTROY => {
            state_rc.borrow_mut().destroyed = true;
            state_rc.borrow_mut().content_ptr = None;
            state_rc.borrow_mut().adapter = None;
            // SAFETY: Remove subclass/property and reclaim the boxed `Rc` before destruction ends.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(access_subclass_proc), ACCESS_SUBCLASS_ID);
                let _ = RemovePropW(hwnd, PROP_NAME);
                let res = DefSubclassProc(hwnd, msg, wparam, lparam);
                drop(Box::from_raw(state_ptr));
                return res;
            }
        }
        _ => {}
    }

    // SAFETY: Forward unhandled messages to the previous window procedure.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::host::{EventResult, Frame, HostRequest, Wakeup};
    use mara_types::WindowEvent;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
    };

    #[derive(Default)]
    struct Asked(u32);

    impl WindowContent for Asked {
        fn handle(&mut self, _: WindowEvent) -> EventResult {
            EventResult::default()
        }
        fn frame(&mut self, _: std::time::Instant) -> Frame<'_> {
            unreachable!("the test never draws")
        }
        fn next_wakeup(&self) -> Wakeup {
            Wakeup::default()
        }
        fn take_requests(&mut self) -> Vec<HostRequest> {
            Vec::new()
        }
        fn set_waker(&mut self, _: Arc<dyn Fn() + Send + Sync>) {}
        fn set_access_active(&mut self, _: bool) {
            self.0 += 1;
        }
    }

    /// How often the content was touched by a screen reader's first question.
    fn asked(while_in_callback: bool) -> u32 {
        // SAFETY: a hidden window of this thread, destroyed below.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        }
        .expect("window");
        let mut content = Box::new(Asked::default());
        let state = Rc::new(RefCell::new(WinAccessState {
            hwnd: hwnd.0 as isize,
            window_id: WinitWindowId::dummy(),
            send: Arc::new(|_| {}),
            adapter: None,
            is_focused: false,
            focus_elsewhere: false,
            source: Source::Window,
            initial: None,
            window_title: String::new(),
            scale: 1.0,
            active: false,
            needs_full: false,
            busy: false,
            destroyed: false,
            content_ptr: Some(&mut *content as *mut Asked as *mut dyn WindowContent),
            runs: RunIdPool::default(),
        }));
        install(hwnd, &state);
        {
            let _callback = while_in_callback.then(InCallback::enter);
            // SAFETY: a window of this thread; the subclass answers here and now.
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_GETOBJECT,
                    Some(WPARAM(0)),
                    Some(LPARAM(UIA_ROOT_OBJECT_ID as isize)),
                );
            }
        }
        // SAFETY: made above; `WM_NCDESTROY` releases the subclass state.
        unsafe { DestroyWindow(hwnd) }.expect("destroyed");
        content.0
    }

    #[test]
    fn a_question_during_a_callback_leaves_the_content_alone() {
        assert_eq!(asked(false), 1, "otherwise the tree is built at once");
        assert_eq!(asked(true), 0, "the content may be borrowed just now");
    }
}
