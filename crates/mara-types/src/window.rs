//! What a UI and its native window tell each other about the window itself.

use crate::{IntRect, Point, Rect, SharedStr, Size};

/// Where a window is while it is neither maximized, fullscreen nor minimized.
/// Keep it to open the window the same way next time.
///
/// ```
/// use mara_types::{Size, WindowBounds};
/// let saved = WindowBounds {
///     position: Some((120, 80)),
///     size: Size::new(960.0, 640.0),
/// };
/// assert_eq!(saved.position, Some((120, 80)));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowBounds {
    /// Top-left corner of the window's frame in physical desktop pixels.
    /// `None` where the system does not say, which is the case on Wayland.
    pub position: Option<(i32, i32)>,
    /// Content size in logical pixels.
    pub size: Size,
}

/// How strongly a window asks to be looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Attention {
    /// Something new is waiting: the taskbar entry is marked.
    #[default]
    Normal,
    /// Something cannot wait, such as an incoming call.
    Urgent,
}

/// Controls which pointer clicks reach the window and which pass through below it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ClickThrough {
    /// Normal window: receives clicks across its full area.
    #[default]
    Normal,
    /// All clicks pass through to whatever window is below.
    All,
    /// Only these rectangles (logical pixels, relative to content top-left)
    /// receive clicks. Everything outside passes clicks through.
    Regions(Vec<Rect>),
}

/// Controls whether a window accepts keyboard focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FocusPolicy {
    /// Normal window: takes keyboard focus when shown or clicked.
    #[default]
    Normal,
    /// Never takes keyboard focus when shown or clicked.
    Never,
}

/// Stacking layer for a window relative to normal application windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowLayer {
    /// Behind normal windows (desktop layer).
    Desktop,
    /// Ordinary application window stacking order.
    #[default]
    Normal,
    /// Above normal application windows.
    AlwaysOnTop,
}

/// Which edge of a monitor to reserve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenEdge {
    Top,
    Bottom,
    Left,
    Right,
}

/// Reserves a strip along a monitor edge so maximized windows stay clear of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeReserve {
    pub edge: ScreenEdge,
    /// Reserved thickness in logical pixels at the target monitor's scale.
    pub thickness_logical: f32,
}

impl EdgeReserve {
    /// Creates an edge reservation with the given logical thickness.
    pub const fn new(edge: ScreenEdge, thickness_logical: f32) -> Self {
        Self {
            edge,
            thickness_logical,
        }
    }

    /// Reserves `thickness_logical` along the top edge.
    pub const fn top(thickness_logical: f32) -> Self {
        Self::new(ScreenEdge::Top, thickness_logical)
    }

    /// Reserves `thickness_logical` along the bottom edge.
    pub const fn bottom(thickness_logical: f32) -> Self {
        Self::new(ScreenEdge::Bottom, thickness_logical)
    }

    /// Reserves `thickness_logical` along the left edge.
    pub const fn left(thickness_logical: f32) -> Self {
        Self::new(ScreenEdge::Left, thickness_logical)
    }

    /// Reserves `thickness_logical` along the right edge.
    pub const fn right(thickness_logical: f32) -> Self {
        Self::new(ScreenEdge::Right, thickness_logical)
    }
}

/// Stable identifier for a connected monitor.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MonitorId(pub SharedStr);

impl MonitorId {
    /// Creates a monitor identifier from any string-like value.
    pub fn new(id: impl Into<SharedStr>) -> Self {
        Self(id.into())
    }

    /// Returns the identifier as a string slice.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// Physical and logical description of a connected monitor.
///
/// Fields ending in `_px` are physical desktop pixels. Logical helpers convert
/// using this monitor's own `scale`.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// Stable identifier for this monitor.
    pub id: MonitorId,
    /// Human-readable output name if provided by the OS.
    pub name: Option<SharedStr>,
    /// Full monitor bounds in physical desktop pixels.
    pub bounds_px: IntRect,
    /// Area left free by taskbars and docks, in physical desktop pixels.
    pub work_area_px: IntRect,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    /// Whether this is the primary monitor.
    pub primary: bool,
}

impl MonitorInfo {
    fn safe_scale(&self) -> f32 {
        if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    /// Full monitor size in logical pixels at this monitor's scale.
    pub fn logical_size(&self) -> Size {
        let s = self.safe_scale();
        Size::new(
            self.bounds_px.width as f32 / s,
            self.bounds_px.height as f32 / s,
        )
    }

    /// Work area rectangle in logical pixels relative to this monitor's top-left corner.
    ///
    /// Relative coordinates stay exact in mixed-DPI setups where the desktop origin
    /// uses another monitor's scale.
    pub fn logical_work_area_local(&self) -> Rect {
        let s = self.safe_scale();
        Rect::new(
            (self.work_area_px.x - self.bounds_px.x) as f32 / s,
            (self.work_area_px.y - self.bounds_px.y) as f32 / s,
            self.work_area_px.width as f32 / s,
            self.work_area_px.height as f32 / s,
        )
    }
}

/// Corner, edge, or center of a monitor or work area to anchor a window to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// Declarative placement of a window relative to a monitor corner or edge.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorPlacement {
    /// Target monitor id, or `None` for the primary monitor.
    pub monitor: Option<MonitorId>,
    /// Corner, edge, or center to align against.
    pub anchor: Anchor,
    /// Offset in logical pixels at the target monitor's scale.
    /// Positive values move inward from edge/corner anchors and right/down on centered axes.
    pub offset_logical: Point,
    /// When `true`, align inside `work_area_px`; when `false`, use full `bounds_px`.
    pub use_work_area: bool,
}

impl Default for MonitorPlacement {
    fn default() -> Self {
        Self::new(Anchor::TopLeft)
    }
}

impl MonitorPlacement {
    /// Creates a placement anchored to `anchor` on the primary monitor.
    pub const fn new(anchor: Anchor) -> Self {
        Self {
            monitor: None,
            anchor,
            offset_logical: Point::ZERO,
            use_work_area: false,
        }
    }

    /// Targets a specific monitor by stable id.
    pub fn monitor(mut self, id: MonitorId) -> Self {
        self.monitor = Some(id);
        self
    }

    /// Sets the offset in logical pixels at the target monitor's scale.
    pub fn offset(mut self, x_logical: f32, y_logical: f32) -> Self {
        self.offset_logical = Point::new(x_logical, y_logical);
        self
    }

    /// Aligns against the monitor's work area instead of its full bounds.
    pub fn in_work_area(mut self, enabled: bool) -> Self {
        self.use_work_area = enabled;
        self
    }
}

/// Whether the current display backend can honour a non-normal window setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Support {
    /// Fully supported on this backend.
    Supported,
    /// Supported with a limitation described in the message.
    Partial(&'static str),
    /// Cannot be honoured on this backend for the given reason.
    Unsupported(&'static str),
}

impl Support {
    /// Returns `true` when fully supported.
    pub const fn is_supported(self) -> bool {
        matches!(self, Self::Supported)
    }

    /// Returns `true` when supported fully or partially.
    pub const fn is_available(self) -> bool {
        !matches!(self, Self::Unsupported(_))
    }

    /// Returns the limitation or rejection reason, if any.
    pub const fn reason(self) -> Option<&'static str> {
        match self {
            Self::Supported => None,
            Self::Partial(msg) | Self::Unsupported(msg) => Some(msg),
        }
    }
}

/// Identifies a specific non-normal window capability or setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowSetting {
    ClickThroughAll,
    ClickThroughRegions,
    ClickThroughPerPixel,
    FocusPolicy,
    ShowInTaskbar,
    LayerDesktop,
    LayerAlwaysOnTop,
    EdgeReserve,
    MonitorList,
    MonitorWorkArea,
    MonitorPlacement,
}

/// Capabilities of the active windowing backend for non-normal windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowCapabilities {
    pub click_through_all: Support,
    pub click_through_regions: Support,
    pub click_through_per_pixel: Support,
    pub no_focus: Support,
    pub skip_taskbar: Support,
    pub layer_desktop: Support,
    pub layer_always_on_top: Support,
    pub edge_reserve: Support,
    pub monitor_list: Support,
    pub monitor_work_area: Support,
    pub monitor_placement: Support,
}

impl Default for WindowCapabilities {
    fn default() -> Self {
        const UNKNOWN: Support = Support::Unsupported("no windowing backend attached");
        Self {
            click_through_all: UNKNOWN,
            click_through_regions: UNKNOWN,
            click_through_per_pixel: UNKNOWN,
            no_focus: UNKNOWN,
            skip_taskbar: UNKNOWN,
            layer_desktop: UNKNOWN,
            layer_always_on_top: UNKNOWN,
            edge_reserve: UNKNOWN,
            monitor_list: UNKNOWN,
            monitor_work_area: UNKNOWN,
            monitor_placement: UNKNOWN,
        }
    }
}

impl WindowCapabilities {
    /// Looks up support for a specific setting.
    pub const fn support(&self, setting: WindowSetting) -> Support {
        match setting {
            WindowSetting::ClickThroughAll => self.click_through_all,
            WindowSetting::ClickThroughRegions => self.click_through_regions,
            WindowSetting::ClickThroughPerPixel => self.click_through_per_pixel,
            WindowSetting::FocusPolicy => self.no_focus,
            WindowSetting::ShowInTaskbar => self.skip_taskbar,
            WindowSetting::LayerDesktop => self.layer_desktop,
            WindowSetting::LayerAlwaysOnTop => self.layer_always_on_top,
            WindowSetting::EdgeReserve => self.edge_reserve,
            WindowSetting::MonitorList => self.monitor_list,
            WindowSetting::MonitorWorkArea => self.monitor_work_area,
            WindowSetting::MonitorPlacement => self.monitor_placement,
        }
    }
}
