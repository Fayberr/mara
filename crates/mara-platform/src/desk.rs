//! Shared pure logic for non-normal windows: capabilities, monitor placement,
//! X11 strut geometry, and Win32 extended styles and AppBar rectangles.
//!
//! All coordinates suffixed with `_px` are physical desktop pixels. Logical
//! values are converted using the target monitor's own scale factor.

#[cfg(windows)]
use mara_types::EdgeReserve;
#[cfg(any(not(windows), test))]
use mara_types::SharedStr;
use mara_types::{
    Anchor, ClickThrough, FocusPolicy, IntRect, MonitorId, MonitorInfo, MonitorPlacement, Rect,
    ScreenEdge, Size, Support, WindowCapabilities, WindowLayer, WindowSetting,
};
use std::cell::RefCell;
#[cfg(not(windows))]
use winit::monitor::MonitorHandle;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Which display server backend owns a native window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BackendKind {
    Windows,
    X11,
    Wayland,
    Other,
}

pub(crate) fn detect_backend(window: &Window) -> BackendKind {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(_)) => BackendKind::Windows,
        Ok(RawWindowHandle::Xlib(_)) | Ok(RawWindowHandle::Xcb(_)) => BackendKind::X11,
        Ok(RawWindowHandle::Wayland(_)) => BackendKind::Wayland,
        _ => BackendKind::Other,
    }
}

/// Returns the non-normal window capabilities for the given backend.
pub(crate) const fn capabilities_for(backend: BackendKind) -> WindowCapabilities {
    match backend {
        BackendKind::Windows => WindowCapabilities {
            click_through_all: Support::Supported,
            click_through_regions: Support::Partial(
                "uses SetWindowRgn so clicks pass to other processes, which clips drawing outside regions",
            ),
            click_through_per_pixel: Support::Unsupported(
                "per-pixel alpha hit testing requires UpdateLayeredWindow; use ClickThrough::Regions",
            ),
            no_focus: Support::Supported,
            skip_taskbar: Support::Supported,
            layer_desktop: Support::Supported,
            layer_always_on_top: Support::Supported,
            edge_reserve: Support::Supported,
            monitor_list: Support::Supported,
            monitor_work_area: Support::Supported,
            monitor_placement: Support::Supported,
        },
        BackendKind::X11 => WindowCapabilities {
            click_through_all: Support::Supported,
            click_through_regions: Support::Supported,
            click_through_per_pixel: Support::Unsupported(
                "X11 SHAPE takes rectangle lists; scanning framebuffers per frame is too expensive, use ClickThrough::Regions",
            ),
            no_focus: Support::Partial(
                "sets ICCCM WM_HINTS input=0; requires a compliant window manager",
            ),
            skip_taskbar: Support::Partial(
                "sets _NET_WM_STATE_SKIP_TASKBAR and SKIP_PAGER; requires an EWMH window manager",
            ),
            layer_desktop: Support::Partial(
                "sets _NET_WM_WINDOW_TYPE_DESKTOP and _NET_WM_STATE_BELOW; requires an EWMH window manager",
            ),
            layer_always_on_top: Support::Partial(
                "sets _NET_WM_STATE_ABOVE and StackMode::ABOVE; requires an EWMH window manager",
            ),
            edge_reserve: Support::Partial(
                "sets _NET_WM_WINDOW_TYPE_DOCK and _NET_WM_STRUT_PARTIAL; requires an EWMH window manager",
            ),
            monitor_list: Support::Supported,
            monitor_work_area: Support::Partial(
                "intersects _NET_WORKAREA when a window manager publishes it, otherwise uses full monitor bounds",
            ),
            monitor_placement: Support::Supported,
        },
        BackendKind::Wayland => WindowCapabilities {
            click_through_all: Support::Unsupported(
                "Wayland input regions are not exposed by winit",
            ),
            click_through_regions: Support::Unsupported(
                "Wayland input regions are not exposed by winit",
            ),
            click_through_per_pixel: Support::Unsupported(
                "Wayland alpha input masks are not exposed by winit",
            ),
            no_focus: Support::Unsupported(
                "Wayland focus policy requires wlr-layer-shell or compositor rules",
            ),
            skip_taskbar: Support::Unsupported(
                "Wayland taskbar visibility is controlled by the compositor",
            ),
            layer_desktop: Support::Unsupported("Wayland desktop layer requires wlr-layer-shell"),
            layer_always_on_top: Support::Partial(
                "calls winit set_window_level; Wayland compositors usually ignore it",
            ),
            edge_reserve: Support::Unsupported("Wayland edge reservation requires wlr-layer-shell"),
            monitor_list: Support::Supported,
            monitor_work_area: Support::Unsupported(
                "Wayland work area is not exposed by winit; reports full monitor bounds",
            ),
            monitor_placement: Support::Unsupported(
                "Wayland clients cannot position top-level windows",
            ),
        },
        BackendKind::Other => WindowCapabilities {
            click_through_all: Support::Unsupported("unsupported windowing backend"),
            click_through_regions: Support::Unsupported("unsupported windowing backend"),
            click_through_per_pixel: Support::Unsupported("unsupported windowing backend"),
            no_focus: Support::Unsupported("unsupported windowing backend"),
            skip_taskbar: Support::Unsupported("unsupported windowing backend"),
            layer_desktop: Support::Unsupported("unsupported windowing backend"),
            layer_always_on_top: Support::Unsupported("unsupported windowing backend"),
            edge_reserve: Support::Unsupported("unsupported windowing backend"),
            monitor_list: Support::Unsupported("unsupported windowing backend"),
            monitor_work_area: Support::Unsupported("unsupported windowing backend"),
            monitor_placement: Support::Unsupported("unsupported windowing backend"),
        },
    }
}

/// Converts a logical pixel distance to physical pixels at `scale`.
pub(crate) fn scale_px(logical: f32, scale: f32) -> i32 {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    if !logical.is_finite() {
        return 0;
    }
    (logical * s).round() as i32
}

/// Converts a logical thickness (>= 0) to physical pixels at `scale`.
pub(crate) fn scale_thickness_px(thickness_logical: f32, scale: f32) -> i32 {
    scale_px(thickness_logical.max(0.0), scale).max(0)
}

/// Converts logical content rectangles into rounded-out physical rectangles.
#[cfg_attr(
    not(any(windows, all(unix, not(target_os = "macos")), test)),
    allow(dead_code)
)]
pub(crate) fn scale_rects_to_px(rects: &[Rect], scale: f32) -> Vec<IntRect> {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    rects
        .iter()
        .filter(|r| !r.is_empty())
        .map(|r| Rect::new(r.x * s, r.y * s, r.width * s, r.height * s).round_out())
        .filter(|r| !r.is_empty())
        .collect()
}

/// Produces a stable monitor id from an optional output name and bounds.
#[cfg_attr(
    not(any(all(unix, not(target_os = "macos")), target_os = "linux", test)),
    allow(dead_code)
)]
pub(crate) fn x11_monitor_id(name: Option<&str>, bounds_px: IntRect) -> MonitorId {
    if let Some(n) = name.filter(|s| !s.is_empty()) {
        MonitorId::new(n.to_owned())
    } else {
        MonitorId::new(format!(
            "pos:{},{}:{}x{}",
            bounds_px.x, bounds_px.y, bounds_px.width, bounds_px.height
        ))
    }
}

/// Produces a stable Windows monitor id from `szDevice`, falling back to `HMONITOR`.
#[cfg(any(windows, test))]
pub(crate) fn win32_monitor_id(device_name: &str, hmonitor: isize) -> MonitorId {
    if !device_name.is_empty() {
        MonitorId::new(device_name.to_owned())
    } else {
        MonitorId::new(format!("hmon:{hmonitor:#x}"))
    }
}

/// Builds basic `MonitorInfo` values from winit without extra OS connections.
#[cfg(not(windows))]
pub(crate) fn basic_monitors(
    monitors: impl IntoIterator<Item = MonitorHandle>,
    primary: Option<&MonitorHandle>,
    work_area_for: impl Fn(&MonitorHandle, IntRect) -> IntRect,
) -> Vec<MonitorInfo> {
    monitors
        .into_iter()
        .map(|m| {
            let pos = m.position();
            let size = m.size();
            let bounds_px = IntRect::new(pos.x, pos.y, size.width as i32, size.height as i32);
            let work_area_px = work_area_for(&m, bounds_px);
            let name_string = m.name();
            let id = x11_monitor_id(name_string.as_deref(), bounds_px);
            let is_primary = primary.is_some_and(|p| p == &m);
            MonitorInfo {
                id,
                name: name_string.map(SharedStr::from),
                bounds_px,
                work_area_px,
                scale: m.scale_factor() as f32,
                primary: is_primary,
            }
        })
        .collect()
}

/// Computes the physical top-left window position for `placement` inside `monitors`.
///
/// Falls back to the primary monitor (or the first monitor if none is marked primary)
/// when `placement.monitor` is `None` or no longer connected.
pub(crate) fn place_on_monitor<'a>(
    monitors: &'a [MonitorInfo],
    placement: &MonitorPlacement,
    window_logical_size: Size,
) -> Option<((i32, i32), &'a MonitorInfo)> {
    let target = placement
        .monitor
        .as_ref()
        .and_then(|id| monitors.iter().find(|m| &m.id == id))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())?;

    let rect = if placement.use_work_area && !target.work_area_px.is_empty() {
        target.work_area_px
    } else {
        target.bounds_px
    };
    let win_w = scale_px(window_logical_size.width, target.scale);
    let win_h = scale_px(window_logical_size.height, target.scale);
    let off_x = scale_px(placement.offset_logical.x, target.scale);
    let off_y = scale_px(placement.offset_logical.y, target.scale);

    let x = match placement.anchor {
        Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => rect.x + off_x,
        Anchor::Top | Anchor::Center | Anchor::Bottom => rect.x + (rect.width - win_w) / 2 + off_x,
        Anchor::TopRight | Anchor::Right | Anchor::BottomRight => rect.right() - win_w - off_x,
    };
    let y = match placement.anchor {
        Anchor::TopLeft | Anchor::Top | Anchor::TopRight => rect.y + off_y,
        Anchor::Left | Anchor::Center | Anchor::Right => rect.y + (rect.height - win_h) / 2 + off_y,
        Anchor::BottomLeft | Anchor::Bottom | Anchor::BottomRight => rect.bottom() - win_h - off_y,
    };
    Some(((x, y), target))
}

/// Computes EWMH `_NET_WM_STRUT_PARTIAL` (12 CARDINALs) relative to the virtual root screen.
///
/// Layout:
/// `[left, right, top, bottom, left_start_y, left_end_y, right_start_y, right_end_y, top_start_x, top_end_x, bottom_start_x, bottom_end_x]`
#[cfg_attr(not(any(all(unix, not(target_os = "macos")), test)), allow(dead_code))]
pub(crate) fn compute_x11_strut_partial(
    monitor_bounds_px: IntRect,
    root_size_px: (u32, u32),
    edge: ScreenEdge,
    thickness_px: i32,
) -> [u32; 12] {
    let thick = thickness_px.max(0);
    if thick == 0 || monitor_bounds_px.is_empty() {
        return [0; 12];
    }
    let root_w = root_size_px.0 as i64;
    let root_h = root_size_px.1 as i64;
    let mx = monitor_bounds_px.x as i64;
    let my = monitor_bounds_px.y as i64;
    let mr = monitor_bounds_px.right() as i64;
    let mb = monitor_bounds_px.bottom() as i64;
    let start_x = mx.clamp(0, root_w) as u32;
    let end_x = (mr - 1).clamp(0, (root_w - 1).max(0)) as u32;
    let start_y = my.clamp(0, root_h) as u32;
    let end_y = (mb - 1).clamp(0, (root_h - 1).max(0)) as u32;

    let mut out = [0u32; 12];
    match edge {
        ScreenEdge::Left => {
            out[0] = (mx.max(0) + thick as i64) as u32;
            out[4] = start_y;
            out[5] = end_y;
        }
        ScreenEdge::Right => {
            out[1] = ((root_w - mr).max(0) + thick as i64) as u32;
            out[6] = start_y;
            out[7] = end_y;
        }
        ScreenEdge::Top => {
            out[2] = (my.max(0) + thick as i64) as u32;
            out[8] = start_x;
            out[9] = end_x;
        }
        ScreenEdge::Bottom => {
            out[3] = ((root_h - mb).max(0) + thick as i64) as u32;
            out[10] = start_x;
            out[11] = end_x;
        }
    }
    out
}

/// Copied extended-style flags passed to OS calls after releasing any state borrow.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DeskExStyleFlags {
    pub(crate) click_through_all: bool,
    pub(crate) no_focus: bool,
    pub(crate) show_in_taskbar: bool,
}

/// Ownership tracking for extended style bits mutated by Mara.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExStyleOwnership {
    /// True when Mara turned `WS_EX_LAYERED` on for `ClickThrough::All`.
    pub(crate) owns_layered: bool,
    /// True when Mara cleared `WS_EX_APPWINDOW` while hiding from the taskbar.
    pub(crate) restore_appwindow: bool,
}

/// Result of patching a live `GWL_EXSTYLE` value.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ExStylePatch {
    pub(crate) style: u32,
    pub(crate) ownership: ExStyleOwnership,
}

/// Planned Win32 AppBar action executed after dropping any state borrow.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AppBarAction {
    None,
    RegisterAndPosition(EdgeReserve),
    Position(EdgeReserve),
    Remove,
}

/// Resolved Win32 z-order target for `SetWindowPos`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Win32ZOrder {
    Bottom,
    NotTopmost,
    Topmost,
}

/// Mutates state in a short borrow, returns a copied plan, and executes the OS
/// call only after the borrow is released so synchronous callbacks never panic.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn update_desk_and_apply<S, Plan, R>(
    cell: &RefCell<S>,
    plan: impl FnOnce(&mut S) -> Plan,
    apply: impl FnOnce(Plan) -> R,
) -> R {
    let planned = {
        let mut guard = cell.borrow_mut();
        plan(&mut guard)
    };
    apply(planned)
}

/// Patches only Mara-owned bits in a live Win32 `GWL_EXSTYLE` value, preserving
/// unrelated flags set by winit or the OS.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn patch_win32_ex_style(
    current: u32,
    flags: DeskExStyleFlags,
    mut ownership: ExStyleOwnership,
) -> ExStylePatch {
    // Win32 constants kept local so unit tests run on every platform.
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_APPWINDOW: u32 = 0x0004_0000;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

    let mut ex = current & !(WS_EX_TRANSPARENT | WS_EX_NOACTIVATE);

    if flags.click_through_all {
        ex |= WS_EX_TRANSPARENT;
        if (current & WS_EX_LAYERED) == 0 {
            ex |= WS_EX_LAYERED;
            ownership.owns_layered = true;
        }
    } else if ownership.owns_layered {
        ex &= !WS_EX_LAYERED;
        ownership.owns_layered = false;
    }

    if flags.no_focus {
        ex |= WS_EX_NOACTIVATE;
    }

    if flags.show_in_taskbar {
        ex &= !WS_EX_TOOLWINDOW;
        if ownership.restore_appwindow {
            ex |= WS_EX_APPWINDOW;
            ownership.restore_appwindow = false;
        }
    } else {
        if (current & WS_EX_APPWINDOW) != 0 {
            ownership.restore_appwindow = true;
        }
        ex &= !WS_EX_APPWINDOW;
        ex |= WS_EX_TOOLWINDOW;
    }

    ExStylePatch {
        style: ex,
        ownership,
    }
}

/// Resolves the Win32 z-order target, demoting an `AlwaysOnTop` bar behind a
/// fullscreen app when `ABN_FULLSCREENAPP` is active.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) const fn resolve_win32_layer(layer: WindowLayer, fullscreen_app: bool) -> Win32ZOrder {
    match layer {
        WindowLayer::Desktop => Win32ZOrder::Bottom,
        WindowLayer::Normal => Win32ZOrder::NotTopmost,
        WindowLayer::AlwaysOnTop if fullscreen_app => Win32ZOrder::Bottom,
        WindowLayer::AlwaysOnTop => Win32ZOrder::Topmost,
    }
}

/// Returns `true` when an AppBar rectangle actually changed and should be
/// re-submitted via `ABM_SETPOS` / `SetWindowPos`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) const fn should_update_appbar_rect(last: Option<IntRect>, next: IntRect) -> bool {
    match last {
        Some(prev) => {
            prev.x != next.x
                || prev.y != next.y
                || prev.width != next.width
                || prev.height != next.height
        }
        None => true,
    }
}

/// Ensures every monitor in `monitors` has a distinct `MonitorId`.
///
/// Unique ids stay untouched; duplicate ids receive `#2`, `#3`, ... suffixes.
pub(crate) fn deduplicate_monitor_ids(monitors: &mut [MonitorInfo]) {
    let mut seen: Vec<(MonitorId, usize)> = Vec::new();
    for mon in monitors.iter_mut() {
        if let Some((_, count)) = seen.iter_mut().find(|(id, _)| id == &mon.id) {
            *count += 1;
            let suffix = *count;
            let base = mon.id.as_str().to_owned();
            mon.id = MonitorId::new(format!("{base}#{suffix}"));
        } else {
            seen.push((mon.id.clone(), 1));
        }
    }
}

/// Computes the target Win32 `GWL_EXSTYLE` bits from base style and desk flags.
#[cfg(test)]
pub(crate) fn compute_win32_ex_style(
    base: u32,
    click_through_all: bool,
    no_focus: bool,
    show_in_taskbar: bool,
) -> u32 {
    patch_win32_ex_style(
        base,
        DeskExStyleFlags {
            click_through_all,
            no_focus,
            show_in_taskbar,
        },
        ExStyleOwnership::default(),
    )
    .style
}

/// Computes the initial Win32 AppBar rectangle along `edge` inside `monitor_bounds_px`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn compute_win32_appbar_rect(
    monitor_bounds_px: IntRect,
    edge: ScreenEdge,
    thickness_px: i32,
) -> IntRect {
    let t = thickness_px.max(0);
    match edge {
        ScreenEdge::Top => IntRect::new(
            monitor_bounds_px.x,
            monitor_bounds_px.y,
            monitor_bounds_px.width,
            t,
        ),
        ScreenEdge::Bottom => IntRect::new(
            monitor_bounds_px.x,
            monitor_bounds_px.bottom() - t,
            monitor_bounds_px.width,
            t,
        ),
        ScreenEdge::Left => IntRect::new(
            monitor_bounds_px.x,
            monitor_bounds_px.y,
            t,
            monitor_bounds_px.height,
        ),
        ScreenEdge::Right => IntRect::new(
            monitor_bounds_px.right() - t,
            monitor_bounds_px.y,
            t,
            monitor_bounds_px.height,
        ),
    }
}

/// Clamps the free edge of a rectangle returned by `SHAppBarMessage(ABM_QUERYPOS)`
/// so the bar keeps its requested thickness after Windows shifts the fixed edge.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn win32_clamp_appbar_rect(
    queried_px: IntRect,
    edge: ScreenEdge,
    thickness_px: i32,
) -> IntRect {
    let t = thickness_px.max(0);
    match edge {
        ScreenEdge::Top => IntRect::new(queried_px.x, queried_px.y, queried_px.width, t),
        ScreenEdge::Bottom => {
            IntRect::new(queried_px.x, queried_px.bottom() - t, queried_px.width, t)
        }
        ScreenEdge::Left => IntRect::new(queried_px.x, queried_px.y, t, queried_px.height),
        ScreenEdge::Right => {
            IntRect::new(queried_px.right() - t, queried_px.y, t, queried_px.height)
        }
    }
}

/// Checks if a requested setting is unsupported and returns `(setting, reason)`.
pub(crate) fn check_click_through(
    caps: &WindowCapabilities,
    mode: &ClickThrough,
) -> Option<(WindowSetting, &'static str)> {
    match mode {
        ClickThrough::Normal => None,
        ClickThrough::All => caps
            .click_through_all
            .reason()
            .filter(|_| !caps.click_through_all.is_available())
            .map(|r| (WindowSetting::ClickThroughAll, r)),
        ClickThrough::Regions(_) => caps
            .click_through_regions
            .reason()
            .filter(|_| !caps.click_through_regions.is_available())
            .map(|r| (WindowSetting::ClickThroughRegions, r)),
    }
}

pub(crate) fn check_focus_policy(
    caps: &WindowCapabilities,
    policy: FocusPolicy,
) -> Option<(WindowSetting, &'static str)> {
    match policy {
        FocusPolicy::Normal => None,
        FocusPolicy::Never => (!caps.no_focus.is_available())
            .then(|| caps.no_focus.reason())
            .flatten()
            .map(|r| (WindowSetting::FocusPolicy, r)),
    }
}

pub(crate) fn check_show_in_taskbar(
    caps: &WindowCapabilities,
    show: bool,
) -> Option<(WindowSetting, &'static str)> {
    if show || caps.skip_taskbar.is_available() {
        None
    } else {
        caps.skip_taskbar
            .reason()
            .map(|r| (WindowSetting::ShowInTaskbar, r))
    }
}

pub(crate) fn check_layer(
    caps: &WindowCapabilities,
    layer: WindowLayer,
) -> Option<(WindowSetting, &'static str)> {
    match layer {
        WindowLayer::Normal => None,
        WindowLayer::Desktop => (!caps.layer_desktop.is_available())
            .then(|| caps.layer_desktop.reason())
            .flatten()
            .map(|r| (WindowSetting::LayerDesktop, r)),
        WindowLayer::AlwaysOnTop => (!caps.layer_always_on_top.is_available())
            .then(|| caps.layer_always_on_top.reason())
            .flatten()
            .map(|r| (WindowSetting::LayerAlwaysOnTop, r)),
    }
}

pub(crate) fn check_edge_reserve(
    caps: &WindowCapabilities,
    active: bool,
) -> Option<(WindowSetting, &'static str)> {
    if !active || caps.edge_reserve.is_available() {
        None
    } else {
        caps.edge_reserve
            .reason()
            .map(|r| (WindowSetting::EdgeReserve, r))
    }
}

pub(crate) fn check_placement(caps: &WindowCapabilities) -> Option<(WindowSetting, &'static str)> {
    if caps.monitor_placement.is_available() {
        None
    } else {
        caps.monitor_placement
            .reason()
            .map(|r| (WindowSetting::MonitorPlacement, r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::Point;

    fn sample_monitors() -> Vec<MonitorInfo> {
        vec![
            MonitorInfo {
                id: MonitorId::new("DP-1"),
                name: Some(SharedStr::from("DP-1")),
                bounds_px: IntRect::new(0, 0, 1920, 1080),
                work_area_px: IntRect::new(0, 32, 1920, 1000),
                scale: 1.0,
                primary: true,
            },
            MonitorInfo {
                id: MonitorId::new("DP-2"),
                name: Some(SharedStr::from("DP-2")),
                bounds_px: IntRect::new(1920, 0, 2560, 1440),
                work_area_px: IntRect::new(1920, 40, 2560, 1340),
                scale: 1.25,
                primary: false,
            },
            MonitorInfo {
                id: MonitorId::new("HDMI-1"),
                name: Some(SharedStr::from("HDMI-1")),
                bounds_px: IntRect::new(-1600, 120, 1600, 900),
                work_area_px: IntRect::new(-1600, 120, 1600, 900),
                scale: 1.25,
                primary: false,
            },
        ]
    }

    #[test]
    fn mixed_dpi_monitor_placement_uses_target_monitor_scale() {
        let monitors = sample_monitors();

        // 200x100 logical window on DP-2 (scale 1.25 => 250x125 px), inset 16x20 logical (20x25 px)
        // from BottomRight of work area (1920, 40, 2560x1340 => right=4480, bottom=1380).
        let placement = MonitorPlacement::new(Anchor::BottomRight)
            .monitor(MonitorId::new("DP-2"))
            .offset(16.0, 20.0)
            .in_work_area(true);
        let (pos, target) =
            place_on_monitor(&monitors, &placement, Size::new(200.0, 100.0)).expect("placed");
        assert_eq!(target.id.as_str(), "DP-2");
        assert_eq!(pos, (4480 - 250 - 20, 1380 - 125 - 25));

        // Centered on HDMI-1 (negative x, scale 1.25): 320x160 logical => 400x200 px.
        let centered = MonitorPlacement::new(Anchor::Center).monitor(MonitorId::new("HDMI-1"));
        let (pos, _) =
            place_on_monitor(&monitors, &centered, Size::new(320.0, 160.0)).expect("placed");
        assert_eq!(pos, (-1600 + (1600 - 400) / 2, 120 + (900 - 200) / 2));

        // Unknown monitor falls back to primary.
        let fallback = MonitorPlacement::new(Anchor::TopLeft).monitor(MonitorId::new("missing"));
        let (pos, target) =
            place_on_monitor(&monitors, &fallback, Size::new(100.0, 40.0)).expect("placed");
        assert_eq!(target.id.as_str(), "DP-1");
        assert_eq!(pos, (0, 0));

        // Local logical work area ignores desktop origin scaling differences.
        let local = monitors[1].logical_work_area_local();
        assert_eq!(local, Rect::new(0.0, 32.0, 2048.0, 1072.0));
        assert_eq!(monitors[1].logical_size(), Size::new(2048.0, 1152.0));
    }

    #[test]
    fn scale_125_regions_and_thickness_round_accurately() {
        assert_eq!(scale_thickness_px(32.0, 1.25), 40);
        assert_eq!(scale_thickness_px(33.0, 1.25), 41);
        assert_eq!(scale_thickness_px(-10.0, 1.25), 0);

        let rects = [
            Rect::new(10.0, 20.0, 100.0, 40.0),
            Rect::new(0.0, 0.0, 0.0, 10.0), // empty, dropped
        ];
        let scaled = scale_rects_to_px(&rects, 1.25);
        assert_eq!(scaled, vec![IntRect::new(12, 25, 126, 50)]);
    }

    #[test]
    fn x11_strut_partial_accounts_for_virtual_root_geometry() {
        // Dual monitor: DP-1 (0,0,1920,1080) + DP-2 (1920,0,2560,1440) => root 4480x1440.
        let root = (4480, 1440);
        let dp2 = IntRect::new(1920, 0, 2560, 1440);
        let thick = scale_thickness_px(40.0, 1.25); // 50 px

        let top = compute_x11_strut_partial(dp2, root, ScreenEdge::Top, thick);
        assert_eq!(top, [0, 0, 50, 0, 0, 0, 0, 0, 1920, 4479, 0, 0]);

        let dp1 = IntRect::new(0, 0, 1920, 1080);
        let bottom = compute_x11_strut_partial(dp1, root, ScreenEdge::Bottom, 48);
        // Bottom edge of dp1 is 1080, root height is 1440 => gap of 360 + 48 = 408.
        assert_eq!(bottom, [0, 0, 0, 408, 0, 0, 0, 0, 0, 0, 0, 1919]);

        let left = compute_x11_strut_partial(dp2, root, ScreenEdge::Left, 60);
        assert_eq!(left, [1980, 0, 0, 0, 0, 1439, 0, 0, 0, 0, 0, 0]);

        let right = compute_x11_strut_partial(dp1, root, ScreenEdge::Right, 60);
        // Right edge of dp1 is 1920, root width is 4480 => gap of 2560 + 60 = 2620.
        assert_eq!(right, [0, 2620, 0, 0, 0, 0, 0, 1079, 0, 0, 0, 0]);
    }

    #[test]
    fn win32_ex_style_bits_combine_independently() {
        const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
        const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
        const WS_EX_APPWINDOW: u32 = 0x0004_0000;
        const WS_EX_LAYERED: u32 = 0x0008_0000;
        const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

        let base = WS_EX_APPWINDOW;
        let overlay = compute_win32_ex_style(base, true, true, false);
        assert_ne!(overlay & WS_EX_TRANSPARENT, 0);
        assert_ne!(overlay & WS_EX_LAYERED, 0);
        assert_ne!(overlay & WS_EX_NOACTIVATE, 0);
        assert_ne!(overlay & WS_EX_TOOLWINDOW, 0);
        assert_eq!(overlay & WS_EX_APPWINDOW, 0);

        let restored = compute_win32_ex_style(base, false, false, true);
        assert_eq!(restored & WS_EX_TRANSPARENT, 0);
        assert_eq!(restored & WS_EX_NOACTIVATE, 0);
        assert_eq!(restored & WS_EX_TOOLWINDOW, 0);
        assert_ne!(restored & WS_EX_APPWINDOW, 0);
    }

    #[test]
    fn win32_appbar_rect_and_querypos_clamping() {
        let mon = IntRect::new(1920, 0, 2560, 1440);
        let thick = scale_thickness_px(40.0, 1.25); // 50 px
        let top = compute_win32_appbar_rect(mon, ScreenEdge::Top, thick);
        assert_eq!(top, IntRect::new(1920, 0, 2560, 50));

        // Simulate another top bar taking 30 px: Windows pushes top edge to y=30.
        let queried = IntRect::new(1920, 30, 2560, 20);
        assert_eq!(
            win32_clamp_appbar_rect(queried, ScreenEdge::Top, thick),
            IntRect::new(1920, 30, 2560, 50)
        );

        let right = compute_win32_appbar_rect(mon, ScreenEdge::Right, 64);
        assert_eq!(right, IntRect::new(4416, 0, 64, 1440));
        let queried_right = IntRect::new(4400, 0, 30, 1440);
        assert_eq!(
            win32_clamp_appbar_rect(queried_right, ScreenEdge::Right, 64),
            IntRect::new(4366, 0, 64, 1440)
        );
        assert_eq!(
            win32_monitor_id(r"\\.\DISPLAY2", 0x1234).as_str(),
            r"\\.\DISPLAY2"
        );
        assert_eq!(win32_monitor_id("", 0x1234).as_str(), "hmon:0x1234");
    }

    #[test]
    fn wayland_reports_unsupported_settings_explicitly() {
        let caps = capabilities_for(BackendKind::Wayland);
        assert!(!caps.click_through_all.is_available());
        assert!(!caps.click_through_regions.is_available());
        assert!(!caps.no_focus.is_available());
        assert!(!caps.skip_taskbar.is_available());
        assert!(!caps.layer_desktop.is_available());
        assert!(!caps.edge_reserve.is_available());
        assert!(!caps.monitor_placement.is_available());
        assert!(caps.monitor_list.is_supported());
        assert!(caps.layer_always_on_top.is_available());
        assert!(check_click_through(&caps, &ClickThrough::All).is_some());
        assert!(check_edge_reserve(&caps, true).is_some());
        assert!(check_placement(&caps).is_some());
        assert_eq!(check_focus_policy(&caps, FocusPolicy::Normal), None);
        assert_eq!(check_layer(&caps, WindowLayer::Normal), None);
        assert_eq!(check_show_in_taskbar(&caps, true), None);
        assert_eq!(
            check_click_through(
                &caps,
                &ClickThrough::Regions(vec![Rect::new(0.0, 0.0, 1.0, 1.0)])
            ),
            Some((
                WindowSetting::ClickThroughRegions,
                "Wayland input regions are not exposed by winit"
            ))
        );
        let _ = Point::ZERO;
    }

    #[test]
    fn reentrant_os_callback_sees_updated_state_without_borrow_panic() {
        #[derive(Default)]
        struct FakeState {
            flags: DeskExStyleFlags,
            observed_in_callback: bool,
        }

        let cell = RefCell::new(FakeState::default());
        update_desk_and_apply(
            &cell,
            |s| {
                s.flags.no_focus = true;
                s.flags
            },
            |flags| {
                // Simulate synchronous subclass_proc re-entering with borrow() and borrow_mut().
                assert!(cell.borrow().flags.no_focus);
                cell.borrow_mut().observed_in_callback = flags.no_focus;
            },
        );
        assert!(cell.borrow().observed_in_callback);
    }

    #[test]
    fn ex_style_patch_preserves_unrelated_and_winit_bits() {
        const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
        const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
        const WS_EX_TOPMOST: u32 = 0x0000_0008;
        const WS_EX_APPWINDOW: u32 = 0x0004_0000;
        const WS_EX_LAYERED: u32 = 0x0008_0000;
        const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
        const WS_EX_LAYOUTRTL: u32 = 0x0040_0000;

        // Apply overlay flags onto a window with TOPMOST + APPWINDOW + RTL.
        let initial = WS_EX_TOPMOST | WS_EX_APPWINDOW | WS_EX_LAYOUTRTL;
        let overlay = DeskExStyleFlags {
            click_through_all: true,
            no_focus: true,
            show_in_taskbar: false,
        };
        let p1 = patch_win32_ex_style(initial, overlay, ExStyleOwnership::default());
        assert_ne!(p1.style & WS_EX_TRANSPARENT, 0);
        assert_ne!(p1.style & WS_EX_LAYERED, 0);
        assert_ne!(p1.style & WS_EX_NOACTIVATE, 0);
        assert_ne!(p1.style & WS_EX_TOOLWINDOW, 0);
        assert_eq!(p1.style & WS_EX_APPWINDOW, 0);
        assert_ne!(p1.style & WS_EX_TOPMOST, 0, "unrelated TOPMOST preserved");
        assert_ne!(p1.style & WS_EX_LAYOUTRTL, 0, "unrelated RTL preserved");
        assert!(p1.ownership.owns_layered);
        assert!(p1.ownership.restore_appwindow);

        // Simulate winit adding an unrelated bit (e.g. WS_EX_CLIENTEDGE = 0x200)
        // and dropping WS_EX_NOACTIVATE; re-patching restores our bits and keeps winit's.
        const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
        let after_winit = (p1.style & !WS_EX_NOACTIVATE) | WS_EX_CLIENTEDGE;
        let p2 = patch_win32_ex_style(after_winit, overlay, p1.ownership);
        assert_ne!(p2.style & WS_EX_NOACTIVATE, 0);
        assert_ne!(p2.style & WS_EX_CLIENTEDGE, 0);

        // Turn everything back to normal: owned LAYERED removed, APPWINDOW restored.
        let normal = DeskExStyleFlags {
            click_through_all: false,
            no_focus: false,
            show_in_taskbar: true,
        };
        let p3 = patch_win32_ex_style(p2.style, normal, p2.ownership);
        assert_eq!(p3.style & WS_EX_TRANSPARENT, 0);
        assert_eq!(p3.style & WS_EX_LAYERED, 0);
        assert_eq!(p3.style & WS_EX_NOACTIVATE, 0);
        assert_eq!(p3.style & WS_EX_TOOLWINDOW, 0);
        assert_ne!(p3.style & WS_EX_APPWINDOW, 0);
        assert_ne!(p3.style & WS_EX_CLIENTEDGE, 0);
        assert!(!p3.ownership.owns_layered);
        assert!(!p3.ownership.restore_appwindow);

        // Pre-existing WS_EX_LAYERED must NOT be cleared when disabling click-through.
        let pre_layered = patch_win32_ex_style(WS_EX_LAYERED, overlay, ExStyleOwnership::default());
        assert!(!pre_layered.ownership.owns_layered);
        let cleared = patch_win32_ex_style(pre_layered.style, normal, pre_layered.ownership);
        assert_ne!(cleared.style & WS_EX_LAYERED, 0);
    }

    #[test]
    fn fullscreen_app_demotes_and_restores_top_bar() {
        assert_eq!(
            resolve_win32_layer(WindowLayer::AlwaysOnTop, false),
            Win32ZOrder::Topmost
        );
        assert_eq!(
            resolve_win32_layer(WindowLayer::AlwaysOnTop, true),
            Win32ZOrder::Bottom
        );
        assert_eq!(
            resolve_win32_layer(WindowLayer::Desktop, false),
            Win32ZOrder::Bottom
        );
        assert_eq!(
            resolve_win32_layer(WindowLayer::Normal, true),
            Win32ZOrder::NotTopmost
        );
    }

    #[test]
    fn two_appbars_converge_without_poschanged_loop() {
        let mon = IntRect::new(0, 0, 1920, 1080);
        let mut bar_a_last = None;
        let mut bar_b_last = None;
        let mut updates = 0;

        // First bar sits at y=0..40; second bar sits at y=40..80 after querypos shifts it.
        let rect_a = compute_win32_appbar_rect(mon, ScreenEdge::Top, 40);
        let rect_b = win32_clamp_appbar_rect(IntRect::new(0, 40, 1920, 40), ScreenEdge::Top, 40);

        for _ in 0..8 {
            let mut changed = false;
            if should_update_appbar_rect(bar_a_last, rect_a) {
                bar_a_last = Some(rect_a);
                updates += 1;
                changed = true;
            }
            if should_update_appbar_rect(bar_b_last, rect_b) {
                bar_b_last = Some(rect_b);
                updates += 1;
                changed = true;
            }
            if !changed {
                break;
            }
        }
        assert_eq!(updates, 2, "bars must settle after one update each");
        assert!(!should_update_appbar_rect(bar_a_last, rect_a));
    }

    #[test]
    fn identical_monitors_get_distinct_ids() {
        let mut monitors = vec![
            MonitorInfo {
                id: MonitorId::new("DELL-U2720Q"),
                name: Some(SharedStr::from("DELL-U2720Q")),
                bounds_px: IntRect::new(0, 0, 3840, 2160),
                work_area_px: IntRect::new(0, 0, 3840, 2160),
                scale: 1.5,
                primary: true,
            },
            MonitorInfo {
                id: MonitorId::new("DELL-U2720Q"),
                name: Some(SharedStr::from("DELL-U2720Q")),
                bounds_px: IntRect::new(3840, 0, 3840, 2160),
                work_area_px: IntRect::new(3840, 0, 3840, 2160),
                scale: 1.5,
                primary: false,
            },
            MonitorInfo {
                id: MonitorId::new("LG-27GN950"),
                name: Some(SharedStr::from("LG-27GN950")),
                bounds_px: IntRect::new(-1920, 0, 1920, 1080),
                work_area_px: IntRect::new(-1920, 0, 1920, 1080),
                scale: 1.0,
                primary: false,
            },
        ];
        deduplicate_monitor_ids(&mut monitors);
        assert_eq!(monitors[0].id.as_str(), "DELL-U2720Q");
        assert_eq!(monitors[1].id.as_str(), "DELL-U2720Q#2");
        assert_eq!(monitors[2].id.as_str(), "LG-27GN950");
    }
}
