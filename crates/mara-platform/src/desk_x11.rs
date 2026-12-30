//! X11 implementation of non-normal window building blocks.
//!
//! Opens its connection lazily only when a window requests a non-normal setting
//! or queries `_NET_WORKAREA`, so normal windows pay zero extra sockets or startup
//! work. Keeps `override_redirect = false` so EWMH window managers honor
//! `_NET_WM_WINDOW_TYPE`, `_NET_WM_STATE`, `_NET_WM_STRUT_PARTIAL`, and `WM_HINTS`.

use crate::desk::{
    basic_monitors, compute_x11_strut_partial, scale_rects_to_px, scale_thickness_px,
};
use mara_types::{
    ClickThrough, EdgeReserve, FocusPolicy, IntRect, MonitorInfo, ScreenEdge, WindowLayer,
};
use std::rc::Rc;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, CLIENT_MESSAGE_EVENT, ClientMessageEvent, ClipOrdering, ConfigureWindowAux,
    ConnectionExt as _, EventMask, PropMode, Rectangle, StackMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const NET_WM_STATE_REMOVE: u32 = 0;
const NET_WM_STATE_ADD: u32 = 1;
const WM_HINTS_INPUT_HINT: u32 = 1;

fn native_id(window: &Window) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

struct Atoms {
    wm_hints: u32,
    window_type: u32,
    type_normal: u32,
    type_dock: u32,
    type_desktop: u32,
    wm_state: u32,
    state_above: u32,
    state_below: u32,
    state_skip_taskbar: u32,
    state_skip_pager: u32,
    strut: u32,
    strut_partial: u32,
    workarea: u32,
    current_desktop: u32,
    supporting_wm_check: u32,
}

impl Atoms {
    fn intern(conn: &RustConnection) -> Option<Self> {
        let get = |name: &str| {
            conn.intern_atom(false, name.as_bytes())
                .ok()?
                .reply()
                .ok()
                .map(|r| r.atom)
        };
        Some(Self {
            wm_hints: get("WM_HINTS")?,
            window_type: get("_NET_WM_WINDOW_TYPE")?,
            type_normal: get("_NET_WM_WINDOW_TYPE_NORMAL")?,
            type_dock: get("_NET_WM_WINDOW_TYPE_DOCK")?,
            type_desktop: get("_NET_WM_WINDOW_TYPE_DESKTOP")?,
            wm_state: get("_NET_WM_STATE")?,
            state_above: get("_NET_WM_STATE_ABOVE")?,
            state_below: get("_NET_WM_STATE_BELOW")?,
            state_skip_taskbar: get("_NET_WM_STATE_SKIP_TASKBAR")?,
            state_skip_pager: get("_NET_WM_STATE_SKIP_PAGER")?,
            strut: get("_NET_WM_STRUT")?,
            strut_partial: get("_NET_WM_STRUT_PARTIAL")?,
            workarea: get("_NET_WORKAREA")?,
            current_desktop: get("_NET_CURRENT_DESKTOP")?,
            supporting_wm_check: get("_NET_SUPPORTING_WM_CHECK")?,
        })
    }
}

/// Lazy X11 helper shared across windows on the event loop thread.
pub(crate) struct X11Desk {
    conn: Rc<RustConnection>,
    root: u32,
    root_size: (u32, u32),
    atoms: Atoms,
}

impl X11Desk {
    /// Connects to the X display and interns required atoms.
    pub(crate) fn connect(window: &Window) -> Option<Self> {
        native_id(window)?;
        let (conn, screen_num) = x11rb::connect(None).ok()?;
        let screen = conn.setup().roots.get(screen_num)?;
        let root = screen.root;
        let root_size = (
            u32::from(screen.width_in_pixels),
            u32::from(screen.height_in_pixels),
        );
        let atoms = Atoms::intern(&conn)?;
        Some(Self {
            conn: Rc::new(conn),
            root,
            root_size,
            atoms,
        })
    }

    fn refresh_root_size(&mut self) {
        if let Ok(cookie) = self.conn.get_geometry(self.root)
            && let Ok(geom) = cookie.reply()
        {
            self.root_size = (u32::from(geom.width), u32::from(geom.height));
        }
    }

    fn has_ewmh_wm(&self) -> bool {
        let Ok(cookie) = self.conn.get_property(
            false,
            self.root,
            self.atoms.supporting_wm_check,
            AtomEnum::WINDOW,
            0,
            1,
        ) else {
            return false;
        };
        let Ok(reply) = cookie.reply() else {
            return false;
        };
        reply
            .value32()
            .and_then(|mut it| it.next())
            .is_some_and(|id| id != x11rb::NONE)
    }

    fn cardinals(&self, window: u32, property: u32) -> Option<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, window, property, AtomEnum::CARDINAL, 0, 64)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.collect())
    }

    fn desktop_workarea(&self) -> Option<IntRect> {
        let current = self
            .cardinals(self.root, self.atoms.current_desktop)
            .and_then(|v| v.first().copied())
            .unwrap_or(0) as usize;
        let all = self.cardinals(self.root, self.atoms.workarea)?;
        let &[x, y, width, height] = all.as_chunks::<4>().0.get(current)?;
        let area = IntRect::new(
            x as i32,
            y as i32,
            width.min(1 << 16) as i32,
            height.min(1 << 16) as i32,
        );
        (!area.is_empty()).then_some(area)
    }

    /// Lists connected monitors with `_NET_WORKAREA` intersected where published.
    pub(crate) fn list_monitors(&self, window: &Window) -> Vec<MonitorInfo> {
        let free = self.desktop_workarea();
        let primary = window.primary_monitor();
        let mut monitors = basic_monitors(
            window.available_monitors(),
            primary.as_ref(),
            |_, bounds| free.and_then(|f| bounds.intersect(f)).unwrap_or(bounds),
        );
        crate::desk::deduplicate_monitor_ids(&mut monitors);
        monitors
    }

    /// Applies the X SHAPE input region for click-through.
    pub(crate) fn apply_click_through(
        &self,
        window: &Window,
        mode: &ClickThrough,
        scale: f32,
    ) -> bool {
        let Some(id) = native_id(window) else {
            return false;
        };
        let res = match mode {
            ClickThrough::Normal => {
                self.conn
                    .shape_mask(shape::SO::SET, shape::SK::INPUT, id, 0, 0, x11rb::NONE)
            }
            ClickThrough::All => self.conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::INPUT,
                ClipOrdering::UNSORTED,
                id,
                0,
                0,
                &[],
            ),
            ClickThrough::Regions(rects) => {
                let xrects: Vec<Rectangle> = scale_rects_to_px(rects, scale)
                    .into_iter()
                    .map(|r| Rectangle {
                        x: r.x.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                        y: r.y.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                        width: r.width.clamp(0, u16::MAX as i32) as u16,
                        height: r.height.clamp(0, u16::MAX as i32) as u16,
                    })
                    .collect();
                self.conn.shape_rectangles(
                    shape::SO::SET,
                    shape::SK::INPUT,
                    ClipOrdering::UNSORTED,
                    id,
                    0,
                    0,
                    &xrects,
                )
            }
        };
        res.is_ok() && self.conn.flush().is_ok()
    }

    /// Updates ICCCM `WM_HINTS` `InputHint` so compliant WMs avoid focusing the window.
    pub(crate) fn apply_focus_policy(&self, window: &Window, policy: FocusPolicy) -> bool {
        let Some(id) = native_id(window) else {
            return false;
        };
        let mut hints = [0u32; 9];
        if let Ok(cookie) =
            self.conn
                .get_property(false, id, self.atoms.wm_hints, AtomEnum::WM_HINTS, 0, 9)
            && let Ok(reply) = cookie.reply()
            && let Some(values) = reply.value32()
        {
            for (dst, src) in hints.iter_mut().zip(values) {
                *dst = src;
            }
        }
        hints[0] |= WM_HINTS_INPUT_HINT;
        hints[1] = u32::from(policy == FocusPolicy::Normal);
        self.conn
            .change_property32(
                PropMode::REPLACE,
                id,
                self.atoms.wm_hints,
                AtomEnum::WM_HINTS,
                &hints,
            )
            .is_ok()
            && self.conn.flush().is_ok()
    }

    /// Sets `_NET_WM_WINDOW_TYPE` based on layer and edge reservation.
    pub(crate) fn apply_window_type(
        &self,
        window: &Window,
        layer: WindowLayer,
        has_edge_reserve: bool,
    ) -> bool {
        let Some(id) = native_id(window) else {
            return false;
        };
        let kind = if has_edge_reserve {
            self.atoms.type_dock
        } else if layer == WindowLayer::Desktop {
            self.atoms.type_desktop
        } else {
            self.atoms.type_normal
        };
        self.conn
            .change_property32(
                PropMode::REPLACE,
                id,
                self.atoms.window_type,
                AtomEnum::ATOM,
                &[kind],
            )
            .is_ok()
            && self.conn.flush().is_ok()
    }

    /// Sets `_NET_WM_STATE` atoms for taskbar visibility and stacking layer.
    pub(crate) fn apply_wm_state(
        &self,
        window: &Window,
        mapped: bool,
        show_in_taskbar: bool,
        layer: WindowLayer,
    ) -> bool {
        let Some(id) = native_id(window) else {
            return false;
        };
        let skip = !show_in_taskbar;
        let above = layer == WindowLayer::AlwaysOnTop;
        let below = layer == WindowLayer::Desktop;

        if mapped && self.has_ewmh_wm() {
            self.send_state_msg(
                id,
                self.atoms.state_skip_taskbar,
                self.atoms.state_skip_pager,
                skip,
            );
            self.send_state_msg(id, self.atoms.state_above, 0, above);
            self.send_state_msg(id, self.atoms.state_below, 0, below);
        } else {
            let mut atoms: Vec<u32> = Vec::new();
            if let Ok(cookie) =
                self.conn
                    .get_property(false, id, self.atoms.wm_state, AtomEnum::ATOM, 0, 32)
                && let Ok(reply) = cookie.reply()
                && let Some(values) = reply.value32()
            {
                for atom in values {
                    if atom != self.atoms.state_above
                        && atom != self.atoms.state_below
                        && atom != self.atoms.state_skip_taskbar
                        && atom != self.atoms.state_skip_pager
                    {
                        atoms.push(atom);
                    }
                }
            }
            if skip {
                atoms.push(self.atoms.state_skip_taskbar);
                atoms.push(self.atoms.state_skip_pager);
            }
            if above {
                atoms.push(self.atoms.state_above);
            }
            if below {
                atoms.push(self.atoms.state_below);
            }
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                id,
                self.atoms.wm_state,
                AtomEnum::ATOM,
                &atoms,
            );
        }

        // Direct stack order hint works even without a window manager.
        let stack = match layer {
            WindowLayer::Desktop => Some(StackMode::BELOW),
            WindowLayer::AlwaysOnTop => Some(StackMode::ABOVE),
            WindowLayer::Normal => None,
        };
        if let Some(mode) = stack {
            let _ = self
                .conn
                .configure_window(id, &ConfigureWindowAux::new().stack_mode(mode));
        }
        self.conn.flush().is_ok()
    }

    fn send_state_msg(&self, window: u32, atom1: u32, atom2: u32, enable: bool) {
        let action = if enable {
            NET_WM_STATE_ADD
        } else {
            NET_WM_STATE_REMOVE
        };
        let event = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window,
            type_: self.atoms.wm_state,
            data: [action, atom1, atom2, 1, 0].into(),
        };
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
            event,
        );
    }

    /// Sets or clears `_NET_WM_STRUT_PARTIAL` and `_NET_WM_STRUT`, updating window type.
    pub(crate) fn apply_edge_reserve(
        &mut self,
        window: &Window,
        monitor_bounds_px: IntRect,
        reserve: Option<EdgeReserve>,
        layer: WindowLayer,
        scale: f32,
    ) -> bool {
        let Some(id) = native_id(window) else {
            return false;
        };
        match reserve {
            Some(res) => {
                self.refresh_root_size();
                let thickness_px = scale_thickness_px(res.thickness_logical, scale);
                let partial = compute_x11_strut_partial(
                    monitor_bounds_px,
                    self.root_size,
                    res.edge,
                    thickness_px,
                );
                let legacy = [partial[0], partial[1], partial[2], partial[3]];
                let _ = self.apply_window_type(window, layer, true);
                let ok1 = self
                    .conn
                    .change_property32(
                        PropMode::REPLACE,
                        id,
                        self.atoms.strut_partial,
                        AtomEnum::CARDINAL,
                        &partial,
                    )
                    .is_ok();
                let ok2 = self
                    .conn
                    .change_property32(
                        PropMode::REPLACE,
                        id,
                        self.atoms.strut,
                        AtomEnum::CARDINAL,
                        &legacy,
                    )
                    .is_ok();
                let _ = self.conn.flush();
                ok1 && ok2
            }
            None => {
                let _ = self.conn.delete_property(id, self.atoms.strut_partial);
                let _ = self.conn.delete_property(id, self.atoms.strut);
                let _ = self.apply_window_type(window, layer, false);
                self.conn.flush().is_ok()
            }
        }
    }

    /// Moves a window to physical coordinates directly on X11.
    pub(crate) fn set_position_px(&self, window: &Window, x: i32, y: i32) {
        if let Some(id) = native_id(window) {
            let _ = self
                .conn
                .configure_window(id, &ConfigureWindowAux::new().x(x).y(y));
            let _ = self.conn.flush();
        }
    }
}

/// Maps a `ScreenEdge` to a human-readable tag for diagnostics.
#[allow(dead_code)]
pub(crate) const fn edge_name(edge: ScreenEdge) -> &'static str {
    match edge {
        ScreenEdge::Top => "top",
        ScreenEdge::Bottom => "bottom",
        ScreenEdge::Left => "left",
        ScreenEdge::Right => "right",
    }
}
