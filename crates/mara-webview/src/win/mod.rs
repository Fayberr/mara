mod capture;
mod events;
mod profile;
mod viewport;

use crate::focus::{Focus, Step};
use crate::{Availability, Error, Event, Origin, Profile, Shared, Source};
use mara_scene::host::native::{NativeFocus, NativeView, Placement};
use mara_scene::{ImageId, ImageOp, Op, Scene};
use mara_types::{Rect, Size};
use mara_ui::{Element, Leaf, LeafCx, Styled, leaf, pct};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use viewport::Viewport;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR};

pub(super) enum Command {
    Navigate(Source),
    Message { origin: Origin, text: String },
    ClearData,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

struct Sta;
impl Sta {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: this is the window's UI thread. The successful call is balanced by Drop.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}
impl Drop for Sta {
    fn drop(&mut self) {
        // SAFETY: Sta is owned by RC values on the same thread that initialized COM.
        unsafe { CoUninitialize() };
    }
}

struct Session {
    controller: ICoreWebView2Controller,
    web: ICoreWebView2,
    _sta: Rc<Sta>,
    ready: Cell<bool>,
    initial: Cell<bool>,
}

struct Surface {
    shared: Rc<Shared>,
    view: Rc<Inner>,
}

pub(super) struct Inner {
    shared: Rc<Shared>,
    viewport: RefCell<Option<Rc<Viewport>>>,
    session: RefCell<Option<Rc<Session>>>,
    wanted: RefCell<Option<Placement>>,
    placed: RefCell<Option<Placement>>,
    epoch: Cell<u64>,
    revision: Cell<u64>,
    image: ImageId,
    visible: Cell<bool>,
    focused: Cell<Focus>,
    focus: Cell<Option<NativeFocus>>,
    html_navigation: Cell<bool>,
    navigation: Cell<Option<u64>>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("WebView2Surface").finish_non_exhaustive()
    }
}

pub(super) fn element(shared: Rc<Shared>) -> Element {
    static IDS: AtomicU64 = AtomicU64::new(1);
    let view = Rc::new(Inner {
        shared: shared.clone(),
        viewport: Default::default(),
        session: Default::default(),
        wanted: Default::default(),
        placed: Default::default(),
        epoch: Cell::new(0),
        revision: Cell::new(0),
        image: ImageId(0x7765_6200_0000_0000 | IDS.fetch_add(1, Ordering::Relaxed)),
        visible: Cell::new(false),
        focused: Cell::default(),
        focus: Cell::new(None),
        html_navigation: Cell::new(false),
        navigation: Cell::new(None),
    });
    *shared.surface.borrow_mut() = Rc::downgrade(&view);
    let image = shared.snapshot;
    let status = shared.status;
    leaf(Surface { shared, view }, image)
        .width(pct(100.0))
        .height(pct(100.0))
        .visible_rx(move || status.get().availability != Availability::External)
        .focusable(true)
        .aria_label("Web page")
}

impl Leaf for Surface {
    fn measure(&mut self, _: &mut LeafCx<'_>, _: Option<f32>) -> Size {
        Size::new(320.0, 180.0)
    }

    fn paint(&mut self, _: &mut LeafCx<'_>, rect: Rect, scene: &mut Scene) {
        if let Some(image) = self.shared.snapshot.try_get().flatten() {
            scene.push(Op::Image(ImageOp::new(image, rect)));
        }
    }

    fn native_view(&self) -> Option<Rc<dyn NativeView>> {
        Some(self.view.clone())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.view.close();
    }
}

impl NativeView for Inner {
    unsafe fn attach(&self, parent: isize, wake: Wake) {
        *self.shared.wake.borrow_mut() = Some(wake);
        if self.shared.source.borrow().validate().is_err() {
            return;
        }
        let parent = HWND(parent as *mut _);
        match Viewport::new(parent) {
            Ok(viewport) => *self.viewport.borrow_mut() = Some(Rc::new(viewport)),
            Err(error) => self.fallback(setup_error("creating the browser viewport", error)),
        }
        // The first placement is supplied immediately after attachment.
    }

    fn place(&self, place: Option<&Placement>) {
        *self.wanted.borrow_mut() = place.cloned();
        if self.epoch.get() == 0
            && place.is_some_and(|p| !p.covered)
            && self.viewport.borrow().is_some()
        {
            // Callbacks hold Weak references. The handle is recovered from the
            // leaf's shared state for the duration of this asynchronous start.
            if let Some(this) = self.shared.surface.borrow().upgrade()
                && let Err(error) = this.start()
            {
                self.fallback(error);
            }
        }
        self.sync();
    }

    fn close(&self) {
        self.epoch.set(self.epoch.get().wrapping_add(1));
        self.visible.set(false);
        self.focused.set(Focus::default());
        let session = self.session.borrow_mut().take();
        if let Some(session) = session {
            // SAFETY: session belongs to this UI thread and its viewport is still alive.
            unsafe {
                let _ = session.controller.Close();
            }
        }
        self.viewport.borrow_mut().take();
        self.shared.snapshot.set(None);
        self.shared.wake.borrow_mut().take();
        self.shared.pending.borrow_mut().clear();
    }

    fn take_focus(&self) -> Option<NativeFocus> {
        let event = self.focus.take()?;
        self.with_focus(|focus| focus.told(event));
        Some(event)
    }

    fn parent_moved(&self) {
        if let Some(session) = self.session.borrow().clone() {
            // SAFETY: WebView2 requires this notification on the creating thread.
            unsafe {
                let _ = session.controller.NotifyParentWindowPositionChanged();
            }
        }
    }
}

impl Inner {
    fn with_focus<R>(&self, change: impl FnOnce(&mut Focus) -> R) -> R {
        let mut focus = self.focused.get();
        let result = change(&mut focus);
        self.focused.set(focus);
        result
    }

    fn wake(&self) {
        if let Some(wake) = self.shared.wake.borrow().as_ref() {
            wake();
        }
    }

    fn fallback(&self, error: Error) {
        let wake = self.shared.wake.borrow().clone();
        self.close();
        self.shared
            .status
            .update(|status| status.availability = Availability::External);
        self.shared.fail(error);
        if let Some(wake) = wake {
            wake();
        }
    }

    fn start(self: &Rc<Self>) -> std::result::Result<(), Error> {
        self.epoch.set(1);
        let viewport = self.viewport.borrow().clone().ok_or(Error::Unavailable)?;
        let place = self.wanted.borrow().clone().ok_or(Error::Unavailable)?;
        viewport
            .prepare(&place)
            .map_err(|error| setup_error("sizing the browser viewport", error))?;
        let sta = Rc::new(Sta::new().map_err(runtime)?);
        let profile = self.shared.options.borrow().profile.clone();
        let private = match profile {
            Profile::Private => Some(
                tempfile::Builder::new()
                    .prefix("mara-webview-")
                    .tempdir()
                    .map_err(|error| {
                        Error::Runtime(format!("Could not create a private web profile: {error}"))
                    })?,
            ),
            Profile::Persistent(ref path) if !path.is_absolute() => {
                return Err(Error::Runtime(
                    "The web profile directory must be absolute.".into(),
                ));
            }
            Profile::Persistent(_) => None,
        };
        let folder = match (&profile, &private) {
            (Profile::Persistent(path), _) => HSTRING::from(path.as_os_str()),
            (_, Some(dir)) => HSTRING::from(dir.path().as_os_str()),
            _ => return Err(Error::Unavailable),
        };
        let weak = Rc::downgrade(self);
        let callback = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, environment| {
                if let Some(this) = weak.upgrade().filter(|this| this.epoch.get() == 1) {
                    let ready = result.and_then(|_| environment.ok_or_else(|| E_FAIL.into()));
                    if let Err(error) =
                        ready.and_then(|env| this.make_controller(env, sta, private))
                    {
                        this.fallback(setup_error("starting the browser environment", error));
                    }
                }
                Ok(())
            },
        ));
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: the options are still private to this UI thread. Use the installed runtime.
        unsafe {
            options.set_release_channels(COREWEBVIEW2_RELEASE_CHANNELS_STABLE);
        }
        let options: ICoreWebView2EnvironmentOptions = options.into();
        // SAFETY: the installed loader owns references to its callback and options.
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &callback)
        }
        .map_err(runtime)
    }

    fn make_controller(
        self: &Rc<Self>,
        environment: ICoreWebView2Environment,
        sta: Rc<Sta>,
        private: Option<tempfile::TempDir>,
    ) -> windows::core::Result<()> {
        let viewport = self
            .viewport
            .borrow()
            .clone()
            .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let native = environment.cast::<ICoreWebView2Environment10>()?;
        let weak = Rc::downgrade(self);
        let private_mode = private.is_some();
        let cleanup = private
            .map(|dir| profile::PrivateCleanup::arm(&environment, dir, sta.clone()))
            .transpose()?
            .map(Rc::new);
        let failed_cleanup = cleanup.clone();
        let env = environment.clone();
        let callback = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                let ready = result.and_then(|_| controller.ok_or_else(|| E_FAIL.into()));
                if ready.is_err()
                    && let Some(cleanup) = &failed_cleanup
                {
                    cleanup.start_failed();
                }
                let this = weak.upgrade().filter(|this| this.epoch.get() == 1);
                match (this, ready) {
                    (Some(this), Ok(controller)) => {
                        if let Err(error) = this.install(controller, &env, sta) {
                            this.fallback(setup_error("configuring the browser", error));
                        }
                    }
                    (Some(this), Err(error)) => {
                        this.fallback(setup_error("creating the WebView2 controller", error))
                    }
                    (None, Ok(controller)) => {
                        // SAFETY: the completion runs on the creating STA, even if the leaf has gone away.
                        unsafe {
                            let _ = controller.Close();
                        }
                    }
                    (None, Err(_)) => {}
                }
                Ok(())
            },
        ));
        // SAFETY: this is the creating STA; the child HWND and options are live for the call.
        let result = unsafe {
            native
                .CreateCoreWebView2ControllerOptions()
                .and_then(|options| {
                    options.SetProfileName(windows::core::w!("Mara"))?;
                    options.SetIsInPrivateModeEnabled(private_mode)?;
                    native.CreateCoreWebView2ControllerWithOptions(
                        viewport.window,
                        &options,
                        &callback,
                    )
                })
        };
        if result.is_err()
            && let Some(cleanup) = &cleanup
        {
            cleanup.start_failed();
        }
        result
    }

    fn install(
        self: &Rc<Self>,
        controller: ICoreWebView2Controller,
        env: &ICoreWebView2Environment,
        sta: Rc<Sta>,
    ) -> windows::core::Result<()> {
        // SAFETY: WebView2 delivered this controller on its creating STA.
        let web = unsafe { controller.CoreWebView2()? };
        let session = Rc::new(Session {
            controller,
            web,
            _sta: sta,
            ready: Cell::new(false),
            initial: Cell::new(true),
        });
        *self.session.borrow_mut() = Some(session.clone());
        events::install(self, &session, env)?;
        let scripts = self.shared.options.borrow().scripts.join("\n;\n");
        if scripts.is_empty() {
            session.ready.set(true);
        } else {
            let weak = Rc::downgrade(self);
            let web = session.web.clone();
            let session = Rc::downgrade(&session);
            let callback = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |result, _| {
                    if let Some((this, session)) = weak.upgrade().zip(session.upgrade()) {
                        match result {
                            Ok(()) => {
                                session.ready.set(true);
                                this.sync();
                            }
                            Err(error) => this.fallback(runtime(error)),
                        }
                    }
                    Ok(())
                },
            ));
            // SAFETY: WebView2 takes a reference to the callback until script registration finishes.
            unsafe { web.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(scripts), &callback)? };
        }
        self.sync();
        Ok(())
    }

    fn sync(&self) {
        let Some(viewport) = self.viewport.borrow().clone() else {
            return;
        };
        let place = self.wanted.borrow().clone();
        let shown = place.as_ref().is_some_and(|p| !p.covered);
        let Some(session) = self.session.borrow().clone() else {
            if !shown {
                viewport.show(false);
            }
            return;
        };
        let old = self.placed.replace(place.clone());
        let was = self.visible.replace(shown);
        if let Some(place) = place.as_ref().filter(|p| Some(*p) != old.as_ref())
            && let Err(error) = viewport.place(&session.controller, place, old.as_ref())
        {
            self.fallback(runtime(error));
            return;
        }
        if was
            && !shown
            && place.as_ref().is_some_and(|p| p.covered)
            && self.shared.status.try_get().is_some_and(|s| !s.loading)
        {
            let revision = self.revision.get().wrapping_add(1);
            self.revision.set(revision);
            let weak = self.shared.surface.borrow().clone();
            capture::capture(&session.web, self.image, revision, move |image| {
                if let Some(this) = weak.upgrade().filter(|this| {
                    this.revision.get() == revision
                        && !this.visible.get()
                        && this.session.borrow().is_some()
                }) {
                    this.shared.snapshot.set(image);
                    this.wake();
                }
            });
        }
        // SAFETY: both interfaces are bound to this thread and the viewport is alive.
        unsafe {
            if was != shown {
                if shown {
                    self.shared.snapshot.set(None);
                    if let Ok(suspension) = session.web.cast::<ICoreWebView2_3>() {
                        let _ = suspension.Resume();
                    }
                    viewport.show(true);
                    let _ = session.controller.SetIsVisible(true);
                } else {
                    // A click just before must not bring Mara's focus to a hidden page.
                    if self.focus.get() == Some(NativeFocus::Entered) {
                        self.focus.set(None);
                    }
                    viewport.relinquish_focus();
                    let _ = session.controller.SetIsVisible(false);
                    viewport.show(false);
                    if let Ok(suspension) = session.web.cast::<ICoreWebView2_3>() {
                        let weak = self.shared.surface.borrow().clone();
                        let api = suspension.clone();
                        let callback = TrySuspendCompletedHandler::create(Box::new(move |_, _| {
                            if weak.upgrade().is_some_and(|this| this.visible.get()) {
                                let _ = api.Resume();
                            }
                            Ok(())
                        }));
                        let _ = suspension.TrySuspend(&callback);
                    }
                }
            }
            let (focused, backward) = place
                .as_ref()
                .map_or((false, false), |p| (p.focused, p.focus_backward));
            let window_focused = viewport.parent_focused();
            let reason = match self
                .with_focus(|focus| focus.place(focused, backward, shown, window_focused))
            {
                Some(Step::First) => Some(COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT),
                Some(Step::Last) => Some(COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS),
                // Leaves the page's own focus where it is.
                Some(Step::Back) => Some(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC),
                Some(Step::Leave) => {
                    viewport.relinquish_focus();
                    None
                }
                // After restore, WM_SETFOCUS can leave Win32 focus on the parent HWND even
                // after MoveFocus ran during WM_SIZE. Re-enter the previous DOM element.
                None if focused
                    && shown
                    && window_focused
                    && !self.focused.get().is_held()
                    && viewport.parent_has_focus() =>
                {
                    Some(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
                }
                None => None,
            };
            if let Some(reason) = reason {
                let _ = session.controller.MoveFocus(reason);
            }
        }
        if session.ready.get() && shown {
            let commands = std::mem::take(&mut *self.shared.pending.borrow_mut());
            if session.initial.replace(false) {
                self.shared
                    .status
                    .update(|s| s.availability = Availability::Embedded);
                if !commands.iter().any(|c| matches!(c, Command::Navigate(_))) {
                    self.shared
                        .with_source(|source| self.navigate(&session.web, source));
                }
            }
            for command in commands {
                self.run(&session.web, command);
            }
        }
    }

    fn navigate(&self, web: &ICoreWebView2, source: &Source) {
        self.html_navigation.set(matches!(source, Source::Html(_)));
        // SAFETY: the arguments live through the call and input was validated before navigation.
        let result = unsafe {
            match source {
                Source::Url(url) => web.Navigate(&HSTRING::from(url)),
                Source::Html(html) => web.NavigateToString(&HSTRING::from(html)),
            }
        };
        if let Err(error) = result {
            self.html_navigation.set(false);
            self.shared.fail(runtime(error));
        }
    }

    fn run(&self, web: &ICoreWebView2, command: Command) {
        match command {
            Command::Navigate(source) => self.navigate(web, &source),
            Command::Message { origin, text } => {
                if self.navigation.get().is_none()
                    && string(|out| {
                        // SAFETY: output points to live storage and COM runs on the creating STA.
                        unsafe { web.Source(out) }
                    })
                    .ok()
                    .and_then(|url| Origin::parse(&url).ok())
                        == Some(origin)
                {
                    // SAFETY: origin matches the current document and text lives through the call.
                    if let Err(error) = unsafe { web.PostWebMessageAsString(&HSTRING::from(text)) }
                    {
                        self.shared.fail(runtime(error));
                    }
                }
            }
            Command::ClearData => {
                let weak = self.shared.surface.borrow().clone();
                let callback = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
                    if let Some(this) = weak.upgrade() {
                        this.emit(Event::DataCleared(result.map_err(runtime)));
                    }
                    Ok(())
                }));
                // SAFETY: profile methods run on the creating STA.
                let result = unsafe {
                    web.cast::<ICoreWebView2_13>()
                        .and_then(|api| api.Profile())
                        .and_then(|profile| profile.cast::<ICoreWebView2Profile2>())
                        .and_then(|profile| profile.ClearBrowsingDataAll(&callback))
                };
                if let Err(error) = result {
                    self.emit(Event::DataCleared(Err(runtime(error))));
                }
            }
        }
    }

    fn emit(&self, event: Event) {
        (self.shared.options.borrow().events)(event);
        self.wake();
    }
}

fn string(
    read: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>,
) -> windows::core::Result<String> {
    let mut value = PWSTR::null();
    let result = read(&mut value);
    let text = take_pwstr(value);
    result.map(|_| text)
}

fn runtime(error: windows::core::Error) -> Error {
    Error::Runtime(format!(
        "The embedded WebView2 browser could not run ({}). Open the page in your browser.",
        error.code()
    ))
}

fn setup_error(stage: &str, error: windows::core::Error) -> Error {
    Error::Runtime(format!(
        "WebView2 failed while {stage} ({}). Open the page in your browser.",
        error.code()
    ))
}
