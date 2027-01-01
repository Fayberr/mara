use super::{Inner, Session, string};
use crate::{Decision, Event, NavigationKind, Origin, Permission, browser, policy};
use mara_scene::host::native::NativeFocus;
use std::rc::Rc;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_F1, VK_F4, VK_F24, VK_LCONTROL, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_MENU, VK_PACKET, VK_PROCESSKEY, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
    VK_RWIN, VK_SHIFT,
};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, w};

pub(super) fn install(
    view: &Rc<Inner>,
    session: &Session,
    env: &ICoreWebView2Environment,
) -> windows::core::Result<()> {
    let web = &session.web;
    let controller = &session.controller;

    // Event interfaces own their closures until Close. Only a weak reference can
    // point back to the view, so late results have no owner and cannot revive it.
    macro_rules! listen {
        ($api:expr, $method:ident, $handler:ident, |$this:ident, $sender:ident, $args:ident| $body:block) => {{
            let weak = Rc::downgrade(view);
            let epoch = view.epoch.get();
            let callback = $handler::create(Box::new(move |$sender, $args| {
                let Some($this) = weak.upgrade().filter(|v| v.epoch.get() == epoch) else {
                    return Ok(());
                };
                // SAFETY: WebView2 dispatches these interfaces on the controller's STA;
                // each out parameter in the body points to local initialized storage.
                #[allow(unused_unsafe)]
                unsafe {
                    $body
                }
                Ok(())
            }));
            let mut token = 0_i64;
            // SAFETY: registration takes a COM reference and writes a token to this local.
            $api.$method(&callback, &mut token)?;
        }};
    }

    // SAFETY: all interfaces are from the current STA. Install every restriction
    // before allowing the first document to navigate.
    unsafe {
        let options = view.shared.options.borrow();
        controller.SetIsVisible(false)?;
        controller.SetZoomFactor(options.zoom)?;
        let c = options.background.to_premul_bgra8().to_be_bytes();
        controller
            .cast::<ICoreWebView2Controller2>()?
            .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: c[1],
                G: c[2],
                B: c[3],
            })?;
        let settings = web.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(!options.message_origins.is_empty())?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(cfg!(debug_assertions) && options.dev_tools)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(cfg!(debug_assertions) && options.dev_tools)?;
        let personal = settings.cast::<ICoreWebView2Settings4>()?;
        personal.SetIsPasswordAutosaveEnabled(false)?;
        personal.SetIsGeneralAutofillEnabled(false)?;
        if let Some(agent) = &options.user_agent {
            settings
                .cast::<ICoreWebView2Settings2>()?
                .SetUserAgent(&HSTRING::from(agent))?;
        }
        web.cast::<ICoreWebView2_8>()?.SetIsMuted(options.muted)?;
        drop(options);

        listen!(
            web,
            add_NavigationStarting,
            NavigationStartingEventHandler,
            |this, _sender, args| {
                if let Some(args) = args {
                    navigation(&this, args, NavigationKind::Page)?;
                }
            }
        );
        listen!(
            web,
            add_FrameNavigationStarting,
            NavigationStartingEventHandler,
            |this, _sender, args| {
                if let Some(args) = args {
                    navigation(&this, args, NavigationKind::Frame)?;
                }
            }
        );
        listen!(
            web,
            add_NavigationCompleted,
            NavigationCompletedEventHandler,
            |this, sender, args| {
                if let Some(args) = args {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    if this.navigation.get() != Some(id) {
                        return Ok(());
                    }
                    this.navigation.set(None);
                    let mut success = BOOL(0);
                    args.IsSuccess(&mut success)?;
                    let url = sender
                        .and_then(|web| string(|o| web.Source(o)).ok())
                        .unwrap_or_default();
                    this.shared.status.update(|status| {
                        status.loading = false;
                        status.url = Some(url.clone());
                    });
                    this.emit(Event::NavigationFinished {
                        url,
                        success: success.as_bool(),
                    });
                }
            }
        );
        listen!(
            web,
            add_DocumentTitleChanged,
            DocumentTitleChangedEventHandler,
            |this, sender, _args| {
                if let Some(web) = sender {
                    let title = string(|o| web.DocumentTitle(o))?;
                    this.shared
                        .status
                        .update(|status| status.title = title.clone());
                    this.emit(Event::TitleChanged(title));
                }
            }
        );
        listen!(
            web,
            add_WebMessageReceived,
            WebMessageReceivedEventHandler,
            |this, sender, args| {
                let (Some(web), Some(args)) = (sender, args) else {
                    return Ok(());
                };
                let Ok(origin) = Origin::parse(&string(|o| args.Source(o))?) else {
                    return Ok(());
                };
                if !this
                    .shared
                    .options
                    .borrow()
                    .message_origins
                    .contains(&origin)
                    || Origin::parse(&string(|o| web.Source(o))?).ok().as_ref() != Some(&origin)
                    || this.navigation.get().is_some()
                {
                    return Ok(());
                }
                if let Ok(text) = string(|o| args.TryGetWebMessageAsString(o))
                    && text.len() <= policy::MAX_MESSAGE
                {
                    this.emit(Event::Message { origin, text });
                }
            }
        );
        listen!(
            web,
            add_NewWindowRequested,
            NewWindowRequestedEventHandler,
            |this, _sender, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                    let url = string(|o| args.Uri(o))?;
                    let mut initiated = BOOL(0);
                    args.IsUserInitiated(&mut initiated)?;
                    let action =
                        this.shared
                            .decision(&url, NavigationKind::Popup, initiated.as_bool());
                    if initiated.as_bool()
                        && matches!(action, Decision::Allow | Decision::OpenOutside)
                    {
                        if let Err(error) = browser::launch(&url) {
                            this.shared.fail(error);
                        }
                    } else {
                        this.emit(Event::NavigationBlocked(url));
                    }
                }
            }
        );
        listen!(
            web.cast::<ICoreWebView2_4>()?,
            add_DownloadStarting,
            DownloadStartingEventHandler,
            |this, _sender, args| {
                if let Some(args) = args
                    && !this.shared.options.borrow().downloads
                {
                    args.SetCancel(true)?;
                    args.SetHandled(true)?;
                }
            }
        );
        listen!(
            web.cast::<ICoreWebView2_18>()?,
            add_LaunchingExternalUriScheme,
            LaunchingExternalUriSchemeEventHandler,
            |_this, _sender, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                }
            }
        );
        listen!(
            web.cast::<ICoreWebView2_14>()?,
            add_ServerCertificateErrorDetected,
            ServerCertificateErrorDetectedEventHandler,
            |_this, _sender, args| {
                if let Some(args) = args {
                    args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)?;
                }
            }
        );
        listen!(
            web,
            add_PermissionRequested,
            PermissionRequestedEventHandler,
            |this, _sender, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                        .SetSavesInProfile(false)?;
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                    args.PermissionKind(&mut kind)?;
                    let permission = match kind {
                        COREWEBVIEW2_PERMISSION_KIND_CAMERA => Permission::Camera,
                        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Permission::Microphone,
                        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => Permission::Location,
                        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => Permission::Notifications,
                        _ => Permission::Other,
                    };
                    if permission != Permission::Other
                        && let Ok(origin) = Origin::parse(&string(|o| args.Uri(o))?)
                        && (this.shared.options.borrow().permission)(&origin, permission)
                    {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
                    }
                }
            }
        );

        let filter = web.cast::<ICoreWebView2_22>()?;
        filter.AddWebResourceRequestedFilterWithRequestSourceKinds(
            w!("file://*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?;
        let environment = env.clone();
        let file = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let denied = environment.CreateWebResourceResponse(
                    None,
                    403,
                    w!("Forbidden"),
                    PCWSTR::null(),
                )?;
                args.SetResponse(&denied)?;
            }
            Ok(())
        }));
        web.add_WebResourceRequested(&file, &mut 0_i64)?;

        listen!(
            controller,
            add_AcceleratorKeyPressed,
            AcceleratorKeyPressedEventHandler,
            |this, _sender, args| {
                if let Some(args) = args
                    && this.visible.get()
                {
                    forward_accelerator(&this, args)?;
                }
            }
        );
        listen!(
            controller,
            add_GotFocus,
            FocusChangedEventHandler,
            |this, _sender, _args| {
                this.with_focus(|focus| focus.got());
                if this.focus.get().is_none() {
                    this.focus.set(Some(NativeFocus::Entered));
                    this.wake();
                }
            }
        );
        listen!(
            controller,
            add_LostFocus,
            FocusChangedEventHandler,
            |this, _sender, _args| {
                this.with_focus(|focus| focus.lost());
            }
        );
        listen!(
            controller,
            add_MoveFocusRequested,
            MoveFocusRequestedEventHandler,
            |this, _sender, args| {
                if let Some(args) = args {
                    let mut reason = COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
                    args.Reason(&mut reason)?;
                    let direction = match reason {
                        COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT => NativeFocus::Next,
                        COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS => NativeFocus::Previous,
                        _ => return Ok(()),
                    };
                    args.SetHandled(true)?;
                    this.focus.set(Some(direction));
                    this.wake();
                }
            }
        );
    }
    Ok(())
}

fn forward_accelerator(
    view: &Inner,
    args: ICoreWebView2AcceleratorKeyPressedEventArgs,
) -> windows::core::Result<()> {
    // SAFETY: the callback runs on the controller's STA and each out pointer is local.
    let (key, kind, lparam, control, alt, alt_gr) = unsafe {
        let mut key = 0;
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
        let mut lparam = 0;
        args.VirtualKey(&mut key)?;
        args.KeyEventKind(&mut kind)?;
        args.KeyEventLParam(&mut lparam)?;
        let down = |key: VIRTUAL_KEY| GetKeyState(i32::from(key.0)) < 0;
        let control = down(VK_CONTROL);
        let alt = down(VK_MENU) || lparam & (1 << 29) != 0;
        (
            VIRTUAL_KEY(key as u16),
            kind,
            lparam,
            control,
            alt,
            control && down(VK_RMENU),
        )
    };
    if alt_gr
        || (alt && key == VK_F4)
        || matches!(
            key,
            VK_SHIFT
                | VK_LSHIFT
                | VK_RSHIFT
                | VK_CONTROL
                | VK_LCONTROL
                | VK_RCONTROL
                | VK_MENU
                | VK_LMENU
                | VK_RMENU
                | VK_LWIN
                | VK_RWIN
                | VK_PACKET
                | VK_PROCESSKEY
        )
        || !(key == VK_ESCAPE || (VK_F1.0..=VK_F24.0).contains(&key.0) || control || alt)
    {
        return Ok(());
    }
    let pressed = matches!(
        kind,
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN | COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
    );
    if let Some(viewport) = view.viewport.borrow().as_ref() {
        viewport.post_accelerator(pressed, key, lparam);
    }
    // Leave Handled untouched. WebView2 raises this event before the DOM sees the key.
    Ok(())
}

fn navigation(
    view: &Inner,
    args: ICoreWebView2NavigationStartingEventArgs,
    kind: NavigationKind,
) -> windows::core::Result<()> {
    // SAFETY: this is called from a WebView2 navigation event on its owning STA.
    unsafe {
        args.SetCancel(true)?;
        let url = string(|o| args.Uri(o))?;
        let mut initiated = BOOL(0);
        args.IsUserInitiated(&mut initiated)?;
        let html = kind == NavigationKind::Page
            && view.html_navigation.replace(false)
            && url == "about:blank";
        let action = if html {
            Decision::Allow
        } else {
            view.shared.decision(&url, kind, initiated.as_bool())
        };
        match action {
            Decision::Allow => {
                if kind == NavigationKind::Page {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    view.navigation.set(Some(id));
                    view.shared.status.update(|status| {
                        status.loading = true;
                        status.url = Some(url.clone());
                        status.error = None;
                    });
                    view.emit(Event::NavigationStarted(url));
                }
                args.SetCancel(false)?;
            }
            Decision::Deny => view.emit(Event::NavigationBlocked(url)),
            Decision::OpenOutside => {
                if kind == NavigationKind::Page
                    && let Err(error) = browser::launch(&url)
                {
                    view.shared.fail(error);
                }
                view.emit(Event::NavigationBlocked(url));
            }
        }
        Ok(())
    }
}
