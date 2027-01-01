//! Saving and restoring window placement safely across monitor changes.

use crate::Result;
use std::fs;
use std::path::Path;

/// A monitor work area in virtual desktop pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl MonitorRect {
    pub fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    pub fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    pub fn intersection_area(self, other: WindowPlacement) -> u64 {
        let x0 = i64::from(self.x).max(i64::from(other.x));
        let y0 = i64::from(self.y).max(i64::from(other.y));
        let x1 = self
            .right()
            .min(i64::from(other.x) + i64::from(other.width));
        let y1 = self
            .bottom()
            .min(i64::from(other.y) + i64::from(other.height));
        if x1 > x0 && y1 > y0 {
            ((x1 - x0) * (y1 - y0)) as u64
        } else {
            0
        }
    }
}

/// Serializable window rectangle and maximize state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// Ensures `saved` sits visibly inside one of `monitors`.
///
/// If a monitor shows enough of the window's top 48 pixels, an area of at least
/// 64x24, the window is clamped to that monitor. Otherwise it is centered on the first
/// monitor and shrunk to fit if needed.
pub fn clamp_to_monitors(
    saved: WindowPlacement,
    monitors: &[MonitorRect],
    min_width: u32,
    min_height: u32,
) -> WindowPlacement {
    let Some(&primary) = monitors.first() else {
        return WindowPlacement {
            width: saved.width.max(min_width),
            height: saved.height.max(min_height),
            ..saved
        };
    };

    let width = saved.width.max(min_width);
    let height = saved.height.max(min_height);
    let title_bar = WindowPlacement {
        height: height.min(48),
        width,
        ..saved
    };

    // Prefer the monitor that shows the most of the title bar area.
    let best = monitors
        .iter()
        .copied()
        .map(|m| (m, m.intersection_area(title_bar)))
        .filter(|(_, area)| *area >= 64 * 24)
        .max_by_key(|(_, area)| *area)
        .map(|(m, _)| m);

    match best {
        Some(m) => {
            let w = width.min(m.width).max(min_width.min(m.width));
            let h = height.min(m.height).max(min_height.min(m.height));
            let max_x = m.x.saturating_add(m.width.saturating_sub(w) as i32);
            let max_y = m.y.saturating_add(m.height.saturating_sub(h) as i32);
            WindowPlacement {
                x: saved.x.clamp(m.x, max_x),
                y: saved.y.clamp(m.y, max_y),
                width: w,
                height: h,
                maximized: saved.maximized,
            }
        }
        None => {
            let w = width.min(primary.width).max(min_width.min(primary.width));
            let h = height
                .min(primary.height)
                .max(min_height.min(primary.height));
            let x = primary.x.saturating_add(((primary.width - w) / 2) as i32);
            let y = primary.y.saturating_add(((primary.height - h) / 2) as i32);
            WindowPlacement {
                x,
                y,
                width: w,
                height: h,
                maximized: saved.maximized,
            }
        }
    }
}

/// Formats a placement as a compact JSON object.
pub fn format_placement(p: &WindowPlacement) -> String {
    format!(
        "{{\"x\":{},\"y\":{},\"width\":{},\"height\":{},\"maximized\":{}}}\n",
        p.x, p.y, p.width, p.height, p.maximized
    )
}

/// Parses a placement written by [`format_placement`].
pub fn parse_placement(text: &str) -> Option<WindowPlacement> {
    let inner = text.trim().strip_prefix('{')?.strip_suffix('}')?.trim();
    let mut x = None;
    let mut y = None;
    let mut width = None;
    let mut height = None;
    let mut maximized = None;
    for pair in inner.split(',') {
        let (k, v) = pair.split_once(':')?;
        let key = k.trim().trim_matches('"');
        let val = v.trim();
        match key {
            "x" => x = val.parse::<i32>().ok(),
            "y" => y = val.parse::<i32>().ok(),
            "width" => width = val.parse::<u32>().ok(),
            "height" => height = val.parse::<u32>().ok(),
            "maximized" => {
                maximized = match val {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    Some(WindowPlacement {
        x: x?,
        y: y?,
        width: width?,
        height: height?,
        maximized: maximized.unwrap_or(false),
    })
}

/// Atomically writes `placement` to `path` (creates parent directories if needed).
pub fn save_placement(path: &Path, placement: &WindowPlacement) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, format_placement(placement))?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Loads a saved placement from `path`. Returns `Ok(None)` when missing or invalid.
pub fn load_placement(path: &Path) -> Result<Option<WindowPlacement>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(parse_placement(&text)),
        // Not text at all is as invalid as text we cannot read.
        Err(err)
            if matches!(
                err.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData
            ) =>
        {
            Ok(None)
        }
        Err(err) => Err(err.into()),
    }
}

/// Lists connected monitor work areas in virtual desktop coordinates, the
/// primary one first: a window that was on a monitor that is gone goes there.
pub fn list_monitors() -> Result<Vec<MonitorRect>> {
    platform_list_monitors()
}

#[cfg(windows)]
fn platform_list_monitors() -> Result<Vec<MonitorRect>> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    };
    use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
    use windows::core::BOOL;

    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _hdc: HDC,
        _clip: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: `data` points to a live `Vec<MonitorRect>` for the duration of EnumDisplayMonitors.
        let list = unsafe { &mut *(data.0 as *mut Vec<MonitorRect>) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info.cbSize` is initialized as required by `GetMonitorInfoW`.
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let r = info.rcWork;
            let area = MonitorRect {
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(0) as u32,
                height: (r.bottom - r.top).max(0) as u32,
            };
            match info.dwFlags & MONITORINFOF_PRIMARY {
                0 => list.push(area),
                _ => list.insert(0, area),
            }
        }
        BOOL::from(true)
    }

    let mut monitors: Vec<MonitorRect> = Vec::new();
    // SAFETY: `collect` only accesses `monitors` synchronously before `EnumDisplayMonitors` returns.
    let ok = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM((&mut monitors as *mut Vec<MonitorRect>) as isize),
        )
    };
    if !ok.as_bool() {
        return Err(crate::DesktopError::Os("EnumDisplayMonitors failed".into()));
    }
    Ok(monitors)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_list_monitors() -> Result<Vec<MonitorRect>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;

    let (conn, screen_num) = x11rb::connect(None)
        .map_err(|e| crate::DesktopError::Os(format!("X11 connect failed: {e}")))?;
    let screen = conn
        .setup()
        .roots
        .get(screen_num)
        .ok_or_else(|| crate::DesktopError::Os("missing X11 root screen".into()))?;
    if let Ok(cookie) = conn.randr_get_monitors(screen.root, true)
        && let Ok(reply) = cookie.reply()
        && !reply.monitors.is_empty()
    {
        let mut monitors = reply.monitors;
        // Stable, so the others keep their order.
        monitors.sort_by_key(|m| !m.primary);
        return Ok(monitors
            .into_iter()
            .map(|m| MonitorRect {
                x: i32::from(m.x),
                y: i32::from(m.y),
                width: u32::from(m.width),
                height: u32::from(m.height),
            })
            .collect());
    }
    Ok(vec![MonitorRect {
        x: 0,
        y: 0,
        width: u32::from(screen.width_in_pixels),
        height: u32::from(screen.height_in_pixels),
    }])
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_list_monitors() -> Result<Vec<MonitorRect>> {
    Err(crate::DesktopError::Unsupported(
        "monitor enumeration not implemented on this OS",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_offscreen_window_to_primary() {
        let monitors = [
            MonitorRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            MonitorRect {
                x: 1920,
                y: 0,
                width: 1280,
                height: 720,
            },
        ];
        // Unplugged third monitor far to the right.
        let lost = WindowPlacement {
            x: 4000,
            y: 100,
            width: 800,
            height: 600,
            maximized: false,
        };
        let fixed = clamp_to_monitors(lost, &monitors, 400, 300);
        assert_eq!(fixed.x, (1920 - 800) / 2);
        assert_eq!(fixed.y, (1080 - 600) / 2);
        assert_eq!((fixed.width, fixed.height), (800, 600));

        // Window partially hanging off the second monitor stays on it.
        let edge = WindowPlacement {
            x: 2800,
            y: 50,
            width: 800,
            height: 900,
            maximized: true,
        };
        let clamped = clamp_to_monitors(edge, &monitors, 400, 300);
        assert_eq!(clamped.x, 1920 + 1280 - 800);
        assert_eq!(clamped.height, 720);
        assert!(clamped.maximized);
    }

    #[test]
    fn a_damaged_state_file_means_no_saved_place() {
        let path = std::env::temp_dir().join(format!("mara-window-state-{}", std::process::id()));
        for bytes in [&[0xff, 0xfe, 0x00][..], b"{", b"{:,}", b""] {
            std::fs::write(&path, bytes).expect("write");
            assert_eq!(load_placement(&path).expect("no error"), None, "{bytes:?}");
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn placement_roundtrips_json_like_text() {
        let p = WindowPlacement {
            x: -120,
            y: 42,
            width: 1024,
            height: 768,
            maximized: true,
        };
        assert_eq!(parse_placement(&format_placement(&p)), Some(p));
        assert_eq!(parse_placement("garbage"), None);
    }
}
