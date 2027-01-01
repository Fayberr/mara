//! An optional layout element for system web content.

mod browser;
#[cfg(any(windows, test))]
mod focus;
mod policy;
#[cfg(windows)]
mod win;

pub use browser::open_in_browser;
pub use policy::{Decision, Error, Navigation, NavigationKind, Origin, Permission, Source};

use mara_reactive::{Signal, signal};
use mara_types::Color;
use mara_ui::StyleParts;
use mara_ui::prelude::*;
use std::{cell::RefCell, fmt, path::PathBuf, rc::Rc};

/// Where the browser stores data. Private is the default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    #[default]
    Private,
    /// An app-owned absolute directory, ideally shared by that app's views.
    Persistent(PathBuf),
}

/// Whether the page has an embedded surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Starting,
    Embedded,
    External,
}

/// Current browser state, independent of the window title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub availability: Availability,
    pub loading: bool,
    pub url: Option<String>,
    pub title: String,
    pub error: Option<Error>,
}

/// Activity reported by the embedded browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    NavigationStarted(String),
    NavigationFinished { url: String, success: bool },
    NavigationBlocked(String),
    TitleChanged(String),
    Message { origin: Origin, text: String },
    DataCleared(Result<(), Error>),
    Failed(Error),
}

type NavigationPolicy = dyn Fn(Navigation<'_>) -> Decision;
type PermissionPolicy = dyn Fn(&Origin, Permission) -> bool;

struct Options {
    policy: Box<NavigationPolicy>,
    permission: Box<PermissionPolicy>,
    events: Box<dyn Fn(Event)>,
    message_origins: Vec<Origin>,
    scripts: Vec<String>,
    user_agent: Option<String>,
    zoom: f64,
    background: Color,
    profile: Profile,
    downloads: bool,
    dev_tools: bool,
    muted: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            policy: Box::new(|request| match request.kind {
                NavigationKind::Page | NavigationKind::Frame => Decision::Allow,
                NavigationKind::Popup => Decision::Deny,
            }),
            permission: Box::new(|_, _| false),
            events: Box::new(|_| {}),
            message_origins: Vec::new(),
            scripts: Vec::new(),
            user_agent: None,
            zoom: 1.0,
            background: Color::WHITE,
            profile: Profile::Private,
            downloads: false,
            dev_tools: false,
            muted: false,
        }
    }
}

struct Shared {
    status: Signal<Status>,
    source: RefCell<Source>,
    options: RefCell<Options>,
    #[cfg(windows)]
    pending: RefCell<Vec<win::Command>>,
    #[cfg(windows)]
    wake: RefCell<Option<std::sync::Arc<dyn Fn() + Send + Sync>>>,
    #[cfg(windows)]
    surface: RefCell<std::rc::Weak<win::Inner>>,
    #[cfg(windows)]
    snapshot: Signal<Option<mara_scene::Image>>,
}

impl Shared {
    fn decision(&self, url: &str, kind: NavigationKind, user_initiated: bool) -> Decision {
        if policy::http_url(url).is_err() {
            return Decision::Deny;
        }
        let options = self.options.borrow();
        (options.policy)(Navigation {
            url,
            kind,
            user_initiated,
        })
    }

    fn fail(&self, error: Error) {
        self.status.update(|status| {
            status.loading = false;
            status.error = Some(error.clone());
        });
        (self.options.borrow().events)(Event::Failed(error));
    }

    /// Hands the current source to `load`, which can reach app callbacks.
    #[cfg(any(windows, test))]
    fn with_source(&self, load: impl FnOnce(&Source)) {
        // Not borrowed during the call: a failed load is reported to the app,
        // which may set another source.
        let source = self.source.borrow().clone();
        load(&source);
    }

    #[cfg(windows)]
    fn queue(&self, command: win::Command) {
        self.pending.borrow_mut().push(command);
        if let Some(wake) = self.wake.borrow().as_ref() {
            wake();
        }
    }
}

/// Controls a mounted browser on the UI thread.
#[derive(Clone)]
pub struct WebViewHandle(Rc<Shared>);

impl fmt::Debug for WebViewHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebViewHandle").finish_non_exhaustive()
    }
}

impl WebViewHandle {
    /// Reactive status for a title label, progress indicator or error message.
    pub fn status(&self) -> Signal<Status> {
        self.0.status
    }

    /// Replaces the page, or changes the page offered by the browser fallback.
    pub fn navigate(&self, source: impl Into<Source>) -> Result<(), Error> {
        let source = source.into();
        source.validate()?;
        if self.0.status.try_get().is_none() {
            return Err(Error::Unavailable);
        }
        *self.0.source.borrow_mut() = source.clone();
        #[cfg(windows)]
        self.0.queue(win::Command::Navigate(source));
        self.0.status.update(|s| s.error = None);
        Ok(())
    }

    /// Posts a string to the current allowed top-level origin.
    pub fn post_message(&self, text: impl Into<String>) -> Result<(), Error> {
        let text = text.into();
        if text.len() > policy::MAX_MESSAGE || text.contains('\0') {
            return Err(Error::InvalidMessage);
        }
        let status = self.0.status.try_get().ok_or(Error::Unavailable)?;
        if status.loading || status.availability != Availability::Embedded {
            return Err(Error::Unavailable);
        }
        let origin = status
            .url
            .as_deref()
            .and_then(|url| Origin::parse(url).ok());
        let Some(origin) =
            origin.filter(|origin| self.0.options.borrow().message_origins.contains(origin))
        else {
            return Err(Error::OriginDenied);
        };
        #[cfg(windows)]
        self.0.queue(win::Command::Message { origin, text });
        #[cfg(not(windows))]
        let _ = origin;
        Ok(())
    }

    /// Starts clearing data for the embedded browser profile.
    pub fn clear_data(&self) -> Result<(), Error> {
        if self
            .0
            .status
            .try_get()
            .is_none_or(|s| s.availability != Availability::Embedded)
        {
            return Err(Error::Unavailable);
        }
        #[cfg(windows)]
        self.0.queue(win::Command::ClearData);
        Ok(())
    }

    /// Opens the requested source in the system browser.
    pub fn open_outside(&self) -> Result<(), Error> {
        let source = self.0.source.borrow().clone();
        if let Source::Url(url) = &source
            && self.0.decision(url, NavigationKind::Page, true) == Decision::Deny
        {
            return Err(Error::OriginDenied);
        }
        open_in_browser(&source)
    }
}

/// A system browser in a Mara layout. Use `handle` to navigate or observe state.
#[derive(Debug)]
pub struct WebView {
    root: Element,
    handle: WebViewHandle,
}

/// Creates a web-view element in the current Mara scope.
///
/// Pass a URL, or use `Source::html` for a string of HTML.
pub fn webview(source: impl Into<Source>) -> WebView {
    let source = source.into();
    let error = source.validate().err();
    let shared = Rc::new(Shared {
        status: signal(Status {
            availability: if cfg!(windows) && error.is_none() {
                Availability::Starting
            } else {
                Availability::External
            },
            loading: false,
            url: None,
            title: String::new(),
            error,
        }),
        source: RefCell::new(source),
        options: RefCell::new(Options::default()),
        #[cfg(windows)]
        pending: RefCell::default(),
        #[cfg(windows)]
        wake: RefCell::default(),
        #[cfg(windows)]
        surface: RefCell::default(),
        #[cfg(windows)]
        snapshot: signal(None),
    });
    let handle = WebViewHandle(shared);
    let fallback = handle.clone();
    let root = stack().width(pct(100.0)).height(pct(100.0));
    #[cfg(windows)]
    let root = root.child(win::element(handle.0.clone()));
    let root = root.child(dynamic(move |_| {
        let status = fallback.status().get();
        if status.availability != Availability::External {
            return row();
        }
        let handle = fallback.clone();
        let explanation = match status.error.as_ref() {
            Some(Error::Runtime(_)) => "The embedded browser is unavailable.".into(),
            Some(error) => error.to_string(),
            None => "This page opens in your browser.".into(),
        };
        column()
            .width(pct(100.0))
            .height(pct(100.0))
            .padding(16.0)
            .center()
            .gap(10.0)
            .child(text(explanation))
            .child(
                mara_widgets::button("Open in browser")
                    .test_id("webview-open-browser")
                    .on_click(move || {
                        if let Err(error) = handle.open_outside() {
                            handle.0.fail(error);
                        }
                    }),
            )
    }));
    WebView { root, handle }
}

impl WebView {
    pub fn handle(&self) -> WebViewHandle {
        self.handle.clone()
    }

    pub fn navigation_policy(self, policy: impl Fn(Navigation<'_>) -> Decision + 'static) -> Self {
        self.handle.0.options.borrow_mut().policy = Box::new(policy);
        self
    }

    pub fn permission_policy(self, policy: impl Fn(&Origin, Permission) -> bool + 'static) -> Self {
        self.handle.0.options.borrow_mut().permission = Box::new(policy);
        self
    }

    pub fn on_event(self, callback: impl Fn(Event) + 'static) -> Self {
        self.handle.0.options.borrow_mut().events = Box::new(callback);
        self
    }

    pub fn allow_messages_from(self, origin: Origin) -> Self {
        self.handle
            .0
            .options
            .borrow_mut()
            .message_origins
            .push(origin);
        self
    }

    /// Installs code before page scripts. It runs in every document, including frames.
    pub fn document_start(self, script: impl Into<String>) -> Self {
        self.handle
            .0
            .options
            .borrow_mut()
            .scripts
            .push(script.into());
        self
    }

    pub fn user_agent(self, agent: impl Into<String>) -> Self {
        self.handle.0.options.borrow_mut().user_agent = Some(agent.into());
        self
    }

    pub fn zoom(self, zoom: f64) -> Self {
        if zoom.is_finite() {
            self.handle.0.options.borrow_mut().zoom = zoom.clamp(0.25, 5.0);
        }
        self
    }

    pub fn background(self, color: Color) -> Self {
        self.handle.0.options.borrow_mut().background = color;
        self
    }

    pub fn profile(self, profile: Profile) -> Self {
        self.handle.0.options.borrow_mut().profile = profile;
        self
    }

    pub fn allow_downloads(self, allow: bool) -> Self {
        self.handle.0.options.borrow_mut().downloads = allow;
        self
    }

    /// Enables the developer tools in debug builds.
    pub fn dev_tools(self, enabled: bool) -> Self {
        self.handle.0.options.borrow_mut().dev_tools = cfg!(debug_assertions) && enabled;
        self
    }

    pub fn muted(self, muted: bool) -> Self {
        self.handle.0.options.borrow_mut().muted = muted;
        self
    }
}

impl Styled for WebView {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl IntoElement for WebView {
    fn into_element(self) -> Element {
        self.root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_callback_reached_while_loading_may_navigate() {
        let _app = mara_testing::TestApp::builder()
            .size(100.0, 100.0)
            .build(|_| {
                let view = webview("https://one.test/");
                let handle = view.handle();
                handle.0.with_source(|source| {
                    // What an app does when it hears that a load failed.
                    assert_eq!(handle.navigate("https://two.test/"), Ok(()));
                    assert_eq!(source, &Source::from("https://one.test/"));
                });
                view
            });
    }
}

/// The public API typically used by an app.
pub mod prelude {
    pub use crate::{
        Availability, Decision, Event as WebViewEvent, Navigation, NavigationKind, Origin,
        Permission, Profile, Source, WebView, WebViewHandle, webview,
    };
}
