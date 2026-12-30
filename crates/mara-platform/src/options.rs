use mara_types::{
    ClickThrough, EdgeReserve, FocusPolicy, MonitorPlacement, Point, SharedStr, Size, WindowLayer,
};
use std::fmt;

/// Identifies a window managed by the platform runner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(pub u64);

/// Selects the rendering backend for a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RenderMode {
    /// CPU rendering into a software buffer (lowest memory usage).
    #[default]
    LowRam,
    /// GPU rendering, Direct3D 11 on Windows and Vulkan elsewhere. Needs the
    /// `gpu` feature; a machine without a usable GPU draws on the CPU.
    LowCpu,
    /// Starts in `LowRam` and, with the `gpu` feature, moves a window to the
    /// GPU once it shows a shader that has no CPU implementation.
    Auto,
}

/// Controls whether the OS or the application draws the window frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Decorations {
    /// Native OS title bar and borders.
    #[default]
    System,
    /// Application-drawn title bar with native shadow, resize borders, and Snap Layouts where supported.
    Custom,
}

/// RGBA8 window icon pixels, row-major top-down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl WindowIcon {
    /// Builds an icon after verifying that `rgba.len() == width * height * 4`.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, PlatformError> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if expected != Some(rgba.len()) {
            return Err(PlatformError::InvalidIcon {
                width,
                height,
                len: rgba.len(),
            });
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }
}

/// Configuration for creating a native window. All lengths are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowOptions {
    pub title: SharedStr,
    pub size: Size,
    pub min_size: Option<Size>,
    pub max_size: Option<Size>,
    pub resizable: bool,
    pub decorations: Decorations,
    pub transparent: bool,
    pub icon: Option<WindowIcon>,
    pub position: Option<Point>,
    /// Where the window was last, as reported by `WindowEvent::Bounds`: the
    /// frame's top-left corner in physical desktop pixels. Ignored when no
    /// screen shows that place any more.
    pub screen_position: Option<(i32, i32)>,
    pub maximized: bool,
    pub always_on_top: bool,
    /// Click-through mode for this window.
    pub click_through: ClickThrough,
    /// Whether this window accepts keyboard focus.
    pub focus_policy: FocusPolicy,
    /// Whether this window appears in the taskbar and window switcher.
    pub show_in_taskbar: bool,
    /// Stacking layer relative to normal windows.
    pub layer: WindowLayer,
    /// Optional screen edge reservation (strut / AppBar).
    pub edge_reserve: Option<EdgeReserve>,
    /// Optional initial placement relative to a monitor corner or edge.
    pub monitor_placement: Option<MonitorPlacement>,
    pub render_mode: RenderMode,
}

impl Default for WindowOptions {
    fn default() -> Self {
        Self {
            title: SharedStr::from("Mara"),
            size: Size::new(960.0, 640.0),
            min_size: None,
            max_size: None,
            resizable: true,
            decorations: Decorations::System,
            transparent: false,
            icon: None,
            position: None,
            screen_position: None,
            maximized: false,
            always_on_top: false,
            click_through: ClickThrough::Normal,
            focus_policy: FocusPolicy::Normal,
            show_in_taskbar: true,
            layer: WindowLayer::Normal,
            edge_reserve: None,
            monitor_placement: None,
            render_mode: RenderMode::default(),
        }
    }
}

impl WindowOptions {
    /// Creates default options with the given title and logical size.
    pub fn new(title: impl Into<SharedStr>, size: Size) -> Self {
        Self {
            title: title.into(),
            size,
            ..Self::default()
        }
    }

    /// Resolves the effective stacking layer, honoring legacy `always_on_top`.
    pub fn effective_layer(&self) -> WindowLayer {
        if self.layer != WindowLayer::Normal {
            self.layer
        } else if self.always_on_top {
            WindowLayer::AlwaysOnTop
        } else {
            WindowLayer::Normal
        }
    }

    /// Returns `true` when any non-normal window building block is requested.
    pub fn has_desk_settings(&self) -> bool {
        self.click_through != ClickThrough::Normal
            || self.focus_policy != FocusPolicy::Normal
            || !self.show_in_taskbar
            || self.effective_layer() != WindowLayer::Normal
            || self.edge_reserve.is_some()
            || self.monitor_placement.is_some()
    }
}

/// Errors produced by windowing, presentation, or runner setup.
#[derive(Debug)]
pub enum PlatformError {
    EventLoop(String),
    Window(String),
    Surface(String),
    Present(String),
    InvalidIcon { width: u32, height: u32, len: usize },
    UnsupportedRenderMode(RenderMode),
    Closed,
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(msg) => write!(f, "event loop error: {msg}"),
            Self::Window(msg) => write!(f, "window error: {msg}"),
            Self::Surface(msg) => write!(f, "surface error: {msg}"),
            Self::Present(msg) => write!(f, "present error: {msg}"),
            Self::InvalidIcon { width, height, len } => {
                write!(
                    f,
                    "invalid icon buffer: expected {} bytes for {width}x{height}, got {len}",
                    u64::from(*width) * u64::from(*height) * 4
                )
            }
            Self::UnsupportedRenderMode(mode) => {
                write!(
                    f,
                    "render mode {mode:?} is not available in this build (enable the gpu feature)"
                )
            }
            Self::Closed => write!(f, "event loop has closed"),
        }
    }
}

impl std::error::Error for PlatformError {}

/// Validates that the requested render mode can run in this build.
pub(crate) fn validate_render_mode(mode: RenderMode) -> Result<(), PlatformError> {
    match mode {
        RenderMode::LowCpu if !cfg!(feature = "gpu") => {
            Err(PlatformError::UnsupportedRenderMode(mode))
        }
        _ => Ok(()),
    }
}
