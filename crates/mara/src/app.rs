use crate::Window;
use crate::context::{Opening, ViewFn, WindowHost, erase_view};
use mara_platform::{
    AfterPresentCallback, PlatformError, RunnerHandle, WindowId, WindowOptions, WindowSpec,
    run_many_with_after_present,
};
use mara_reactive::Scope;
use mara_types::{ColorScheme, SharedStr};
use mara_ui::{IntoElement, UiConfig};
use std::cell::RefCell;

thread_local! {
    static CURRENT_RUNNER: RefCell<Option<RunnerHandle>> = const { RefCell::new(None) };
}

struct RunnerGuard;
impl Drop for RunnerGuard {
    fn drop(&mut self) {
        CURRENT_RUNNER.with(|slot| {
            *slot.borrow_mut() = None;
        });
    }
}

/// Result type returned by [`App::run`] and [`open_window`].
pub type Result<T> = std::result::Result<T, PlatformError>;

pub(crate) type MountFn =
    Box<dyn FnOnce(WindowId, UiConfig, Opening, Option<ColorScheme>) -> WindowHost>;

pub(crate) struct WindowEntry {
    pub options: WindowOptions,
    pub config: UiConfig,
    pub after_present: Option<AfterPresentCallback>,
    pub opening: Opening,
    pub mount: MountFn,
}

#[cfg_attr(not(feature = "headless"), allow(dead_code))]
pub(crate) struct SceneEntry {
    pub name: SharedStr,
    pub window: WindowEntry,
}

impl WindowEntry {
    fn new<E, F>(window: Window<impl Into<Option<AfterPresentCallback>>>, view: F) -> Self
    where
        E: IntoElement + 'static,
        F: FnOnce(Scope) -> E + 'static,
    {
        let view = erase_view(window.reads(), view);
        let (options, config, after_present) = window.into_parts();
        Self::erased(options, config, after_present, view)
    }

    fn erased(
        options: WindowOptions,
        config: UiConfig,
        after_present: Option<AfterPresentCallback>,
        view: ViewFn,
    ) -> Self {
        let opening = Opening::of(&options);
        let title = options.title.clone();
        let mount: MountFn = Box::new(move |id, cfg, open, scheme| {
            WindowHost::new_with_options(id, title, cfg, open, scheme, view)
        });
        Self {
            options,
            config,
            after_present,
            opening,
            mount,
        }
    }
}

/// Opens an additional window from inside an event handler or view running on the UI thread.
pub fn open_window<E, F>(
    window: Window<impl Into<Option<AfterPresentCallback>>>,
    view: F,
) -> Result<WindowId>
where
    E: IntoElement + 'static,
    F: FnOnce(Scope) -> E + 'static,
{
    let view = erase_view(window.reads(), view);
    let (options, config, after_present) = window.into_parts();
    open_erased(options, config, after_present, view)
}

fn open_erased(
    options: WindowOptions,
    config: UiConfig,
    after_present: Option<AfterPresentCallback>,
    view: ViewFn,
) -> Result<WindowId> {
    let handle = CURRENT_RUNNER.with(|slot| slot.borrow().clone());
    if let Some(handle) = handle {
        let opening = Opening::of(&options);
        return handle.open_window_with_after_present(options, after_present, move |id| {
            let title = SharedStr::from("");
            Box::new(WindowHost::new_with_options(
                id, title, config, opening, None, view,
            ))
        });
    }
    #[cfg(feature = "headless")]
    {
        let entry = WindowEntry::erased(options, config, after_present, view);
        if let Some(id) = crate::headless_bridge::try_open_window(entry) {
            return Ok(id);
        }
    }
    #[cfg(not(feature = "headless"))]
    let _ = view;
    Err(PlatformError::Closed)
}

/// Closes an open window by its [`WindowId`].
pub fn close_window(id: WindowId) -> Result<()> {
    let handle = CURRENT_RUNNER.with(|slot| slot.borrow().clone());
    if let Some(handle) = handle {
        return handle.close_window(id);
    }
    #[cfg(feature = "headless")]
    if crate::headless_bridge::try_close_window(id) {
        return Ok(());
    }
    Err(PlatformError::Closed)
}

/// Top-level Mara application builder.
///
/// ```no_run
/// use mara::prelude::*;
///
/// fn home(_cx: Scope) -> Element {
///     column().padding(24.0).child("Hello from Mara")
/// }
///
/// fn main() -> mara::Result<()> {
///     App::new().window(Window::new("Home").size(640.0, 480.0), home).run()
/// }
/// ```
#[derive(Default)]
pub struct App {
    windows: Vec<WindowEntry>,
    scenes: Vec<SceneEntry>,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("window_count", &self.windows.len())
            .field("scene_count", &self.scenes.len())
            .finish()
    }
}

impl App {
    /// Creates an empty application with no windows yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a window and its root view function.
    pub fn window<E, F>(
        mut self,
        window: Window<impl Into<Option<AfterPresentCallback>>>,
        view: F,
    ) -> Self
    where
        E: IntoElement + 'static,
        F: FnOnce(Scope) -> E + 'static,
    {
        self.windows.push(WindowEntry::new(window, view));
        self
    }

    /// Registers a named preview scene for headless inspection (`--scene <name>`).
    ///
    /// Always available regardless of whether the `headless` feature is enabled.
    pub fn scene<E, F>(mut self, name: impl Into<SharedStr>, window: Window, view: F) -> Self
    where
        E: IntoElement + 'static,
        F: FnOnce(Scope) -> E + 'static,
    {
        self.scenes.push(SceneEntry {
            name: name.into(),
            window: WindowEntry::new(window, view),
        });
        self
    }

    /// Mounts this application's windows into a headless session without opening OS windows.
    #[cfg(feature = "headless")]
    pub fn headless(self) -> mara_headless::HeadlessSession {
        crate::headless_bridge::build_session(self.windows, self.scenes)
    }

    /// Runs the native event loop until all windows close.
    ///
    /// When compiled with the `headless` feature and invoked with headless CLI flags
    /// (such as `--snap`, `--tree`, `--lint`, `--script`, `--strip`, `--video`, or
    /// `--headless-daemon`), intercepts startup and runs headlessly unless
    /// `MARA_HEADLESS_DISABLE=1` is set.
    pub fn run(self) -> Result<()> {
        #[cfg(feature = "headless")]
        {
            let disabled = std::env::var_os("MARA_HEADLESS_DISABLE").as_deref()
                == Some(std::ffi::OsStr::new("1"));
            if !disabled && mara_headless::cli::has_headless_args(std::env::args_os()) {
                let code = crate::headless_bridge::run_cli(self.windows, self.scenes);
                if code != 0 {
                    std::process::exit(code);
                }
                return Ok(());
            }
        }
        let _guard = RunnerGuard;
        let specs: Vec<(WindowSpec, _)> = self
            .windows
            .into_iter()
            .map(|entry| {
                let WindowEntry {
                    options,
                    config,
                    after_present,
                    opening,
                    mount,
                } = entry;
                let factory = Box::new(move |id, handle: RunnerHandle| {
                    CURRENT_RUNNER.with(|slot| {
                        let mut guard = slot.borrow_mut();
                        if guard.is_none() {
                            *guard = Some(handle);
                        }
                    });
                    Box::new(mount(id, config, opening, None))
                        as Box<dyn mara_scene::host::WindowContent>
                });
                ((options, factory as _), after_present)
            })
            .collect();
        #[cfg(feature = "dev")]
        crate::dev::install(specs.len());
        run_many_with_after_present(specs)
    }
}
