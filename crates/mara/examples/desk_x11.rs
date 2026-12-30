//! X11 verification for non-normal window building blocks on a private Xvfb server.
//!
//! Run with: `scripts/cargo run -p mara --example desk_x11`
//! (Lives in `examples/` rather than `tests/` so it runs on the main thread
//! without editing `crates/mara/Cargo.toml` to add `harness = false`.)
//!
//! Reads back ICCCM/EWMH properties (`_NET_WM_WINDOW_TYPE`, `_NET_WM_STATE`,
//! `_NET_WM_STRUT_PARTIAL`, `_NET_WM_STRUT`, `WM_HINTS`, `override_redirect`)
//! and X SHAPE input rectangles, verifies with real XTEST clicks that clicks
//! outside an input region (or anywhere under `ClickThrough::All`) reach the
//! window underneath, and confirms zero idle wakeups once settled.
//!
//! Xvfb runs without a window manager, so effects that require an EWMH window
//! manager (keeping maximized windows clear of struts, honoring `SKIP_TASKBAR`
//! and `ABOVE`/`BELOW` stacking, and refusing keyboard focus on `WM_HINTS`) are
//! verified by property read-back rather than live WM behavior.

#[cfg(all(unix, not(target_os = "macos")))]
fn main() {
    x11::run();
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {
    println!("desk_x11: X11 test only runs on Unix");
}

#[cfg(all(unix, not(target_os = "macos")))]
mod x11 {
    use mara::prelude::*;
    use std::cell::Cell;
    use std::io::Read;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, OnceLock};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::shape::{ConnectionExt as _, SK};
    use x11rb::protocol::xproto::{
        AtomEnum, ButtonIndex, ConfigureWindowAux, ConnectionExt as _, MapState, Rectangle,
        StackMode,
    };
    use x11rb::protocol::xtest::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;

    const NORMAL_TITLE: &str = "mara desk normal";
    const DOCK_TITLE: &str = "mara desk dock";
    const WIDGET_TITLE: &str = "mara desk widget";
    const OVERLAY_TITLE: &str = "mara desk overlay";
    const BELOW_TITLE: &str = "mara desk below";

    static OVERLAY_CLICKS: AtomicUsize = AtomicUsize::new(0);
    static BELOW_CLICKS: AtomicUsize = AtomicUsize::new(0);
    static SWITCH_ALL_TX: OnceLock<SignalSender<bool>> = OnceLock::new();
    static CLEAR_STRUT_TX: OnceLock<SignalSender<bool>> = OnceLock::new();

    struct Xvfb {
        _child: Child,
        display: String,
    }

    fn start_xvfb() -> Option<Xvfb> {
        let mut child = Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                "1280x960x24",
                "-nolisten",
                "tcp",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut out = child.stdout.take()?;
        let mut buf = [0u8; 32];
        let n = out.read(&mut buf).ok()?;
        let num = std::str::from_utf8(&buf[..n]).ok()?.trim();
        if num.is_empty() {
            return None;
        }
        Some(Xvfb {
            _child: child,
            display: format!(":{num}"),
        })
    }

    fn intern(conn: &RustConnection, name: &str) -> u32 {
        conn.intern_atom(false, name.as_bytes())
            .expect("intern")
            .reply()
            .expect("intern reply")
            .atom
    }

    fn prop_u32(conn: &RustConnection, win: u32, atom: u32, ty: AtomEnum) -> Vec<u32> {
        let reply = conn
            .get_property(false, win, atom, ty, 0, 64)
            .expect("get_property")
            .reply()
            .expect("get_property reply");
        reply.value32().map(|it| it.collect()).unwrap_or_default()
    }

    fn window_title(conn: &RustConnection, win: u32) -> String {
        let net_name = intern(conn, "_NET_WM_NAME");
        let reply = conn
            .get_property(false, win, net_name, AtomEnum::ANY, 0, 256)
            .ok()
            .and_then(|c| c.reply().ok());
        if let Some(r) = reply
            && !r.value.is_empty()
        {
            return String::from_utf8_lossy(&r.value).into_owned();
        }
        let reply = conn
            .get_property(false, win, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 256)
            .ok()
            .and_then(|c| c.reply().ok());
        reply
            .map(|r| String::from_utf8_lossy(&r.value).into_owned())
            .unwrap_or_default()
    }

    fn find_window(conn: &RustConnection, root: u32, title: &str) -> Option<u32> {
        let tree = conn.query_tree(root).ok()?.reply().ok()?;
        for win in tree.children {
            if window_title(conn, win) == title
                && let Ok(attr) = conn.get_window_attributes(win).ok()?.reply()
                && attr.map_state == MapState::VIEWABLE
            {
                return Some(win);
            }
        }
        None
    }

    fn wait_window(conn: &RustConnection, root: u32, title: &str) -> u32 {
        let start = Instant::now();
        loop {
            if let Some(id) = find_window(conn, root, title) {
                return id;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "timed out waiting for window {title:?}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn click_at(conn: &RustConnection, root: u32, x: i16, y: i16) {
        conn.xtest_fake_input(6, 0, 0, root, x, y, 0)
            .expect("motion");
        conn.flush().expect("flush");
        std::thread::sleep(Duration::from_millis(40));
        conn.xtest_fake_input(4, ButtonIndex::M1.into(), 0, root, x, y, 0)
            .expect("press");
        conn.flush().expect("flush");
        std::thread::sleep(Duration::from_millis(40));
        conn.xtest_fake_input(5, ButtonIndex::M1.into(), 0, root, x, y, 0)
            .expect("release");
        conn.flush().expect("flush");
        std::thread::sleep(Duration::from_millis(120));
    }

    fn input_rects(conn: &RustConnection, win: u32) -> Vec<Rectangle> {
        conn.shape_get_rectangles(win, SK::INPUT)
            .expect("shape_get_rectangles")
            .reply()
            .expect("shape_get_rectangles reply")
            .rectangles
    }

    fn sleeps() -> u64 {
        let path = format!("/proc/self/task/{}/status", std::process::id());
        let status = std::fs::read_to_string(path).unwrap_or_default();
        status
            .lines()
            .find_map(|l| l.strip_prefix("voluntary_ctxt_switches:"))
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or_default()
    }

    pub fn run() {
        let Some(xvfb) = start_xvfb() else {
            println!("desk_x11: Xvfb unavailable, skipped");
            return;
        };
        // SAFETY: single-threaded before launching driver thread and event loop.
        unsafe {
            std::env::set_var("DISPLAY", &xvfb.display);
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("WINIT_X11_SCALE_FACTOR");
        }
        let _keep = Arc::new(xvfb);

        let driver = std::thread::spawn(move || {
            let outcome = std::panic::catch_unwind(drive);
            match outcome {
                Ok(()) => std::process::exit(0),
                Err(err) => {
                    eprintln!("desk_x11 failed: {err:?}");
                    std::process::exit(1);
                }
            }
        });

        let normal = Window::new(NORMAL_TITLE)
            .size(160.0, 100.0)
            .position(20.0, 120.0)
            .reduced_motion(true);
        let dock = Window::new(DOCK_TITLE)
            .size(1280.0, 40.0)
            .frameless(true)
            .focus_policy(FocusPolicy::Never)
            .show_in_taskbar(false)
            .layer(WindowLayer::AlwaysOnTop)
            .edge_reserve(EdgeReserve::top(40.0))
            .on_monitor(MonitorPlacement::new(Anchor::Top))
            .reduced_motion(true);
        let widget = Window::new(WIDGET_TITLE)
            .size(200.0, 120.0)
            .position(980.0, 760.0)
            .frameless(true)
            .show_in_taskbar(false)
            .layer(WindowLayer::Desktop)
            .reduced_motion(true);
        let below = Window::new(BELOW_TITLE)
            .size(240.0, 120.0)
            .position(200.0, 200.0)
            .frameless(true)
            .reduced_motion(true);
        let overlay = Window::new(OVERLAY_TITLE)
            .size(240.0, 120.0)
            .position(200.0, 200.0)
            .frameless(true)
            .transparent(true)
            .focus_policy(FocusPolicy::Never)
            .show_in_taskbar(false)
            .layer(WindowLayer::AlwaysOnTop)
            .click_through(ClickThrough::Regions(vec![Rect::new(
                0.0, 0.0, 100.0, 60.0,
            )]))
            .reduced_motion(true);

        let app = App::new()
            .window(normal, |_cx| column().full().bg(Color::hex(0xeeeeee)))
            .window(dock, dock_view)
            .window(widget, |_cx| column().full().bg(Color::hex(0x1e293b)))
            .window(below, |_cx| {
                column().full().bg(Color::hex(0x2563eb)).on_click(|| {
                    BELOW_CLICKS.fetch_add(1, Ordering::SeqCst);
                })
            })
            .window(overlay, overlay_view);

        if let Err(e) = app.run() {
            panic!("app.run failed: {e}");
        }
        let _ = driver.join();
    }

    fn dock_view(cx: Scope) -> Element {
        let win = use_window();
        let clear = cx.signal(false);
        let _ = CLEAR_STRUT_TX.set(clear.sender());
        let cleared = Cell::new(false);
        cx.effect(move || {
            if clear.get() && !cleared.replace(true) {
                win.set_edge_reserve(None);
            }
        });
        column().full().bg(Color::hex(0x0f172a))
    }

    fn overlay_view(cx: Scope) -> Element {
        let win = use_window();
        let switch = cx.signal(false);
        let _ = SWITCH_ALL_TX.set(switch.sender());
        let switched = Cell::new(false);
        cx.effect(move || {
            if switch.get() && !switched.replace(true) {
                win.set_click_through(ClickThrough::All);
            }
        });
        column().full().bg(Color::TRANSPARENT).on_click(|| {
            OVERLAY_CLICKS.fetch_add(1, Ordering::SeqCst);
        })
    }

    fn drive() {
        let (conn, screen_num) = x11rb::connect(None).expect("connect Xvfb");
        let root = conn.setup().roots[screen_num].root;

        let normal_id = wait_window(&conn, root, NORMAL_TITLE);
        let dock_id = wait_window(&conn, root, DOCK_TITLE);
        let widget_id = wait_window(&conn, root, WIDGET_TITLE);
        let below_id = wait_window(&conn, root, BELOW_TITLE);
        let overlay_id = wait_window(&conn, root, OVERLAY_TITLE);

        // Place overlay directly above `below` even without a WM.
        let _ = conn.configure_window(
            overlay_id,
            &ConfigureWindowAux::new()
                .x(200)
                .y(200)
                .stack_mode(StackMode::ABOVE),
        );
        let _ = conn.configure_window(below_id, &ConfigureWindowAux::new().x(200).y(200));
        conn.flush().expect("flush");
        std::thread::sleep(Duration::from_millis(150));

        let atom_type = intern(&conn, "_NET_WM_WINDOW_TYPE");
        let type_dock = intern(&conn, "_NET_WM_WINDOW_TYPE_DOCK");
        let type_desktop = intern(&conn, "_NET_WM_WINDOW_TYPE_DESKTOP");
        let atom_state = intern(&conn, "_NET_WM_STATE");
        let state_above = intern(&conn, "_NET_WM_STATE_ABOVE");
        let state_below = intern(&conn, "_NET_WM_STATE_BELOW");
        let state_skip_taskbar = intern(&conn, "_NET_WM_STATE_SKIP_TASKBAR");
        let state_skip_pager = intern(&conn, "_NET_WM_STATE_SKIP_PAGER");
        let atom_strut_partial = intern(&conn, "_NET_WM_STRUT_PARTIAL");
        let atom_strut = intern(&conn, "_NET_WM_STRUT");
        let atom_wm_hints = intern(&conn, "WM_HINTS");

        // Normal window has no strut and stays managed.
        let normal_attr = conn
            .get_window_attributes(normal_id)
            .expect("normal attr")
            .reply()
            .expect("normal attr reply");
        assert!(!normal_attr.override_redirect);
        assert!(prop_u32(&conn, normal_id, atom_strut_partial, AtomEnum::CARDINAL).is_empty());

        // Dock properties.
        let dock_attr = conn
            .get_window_attributes(dock_id)
            .expect("dock attr")
            .reply()
            .expect("dock attr reply");
        assert!(
            !dock_attr.override_redirect,
            "dock must stay managed for WM struts"
        );
        assert_eq!(
            prop_u32(&conn, dock_id, atom_type, AtomEnum::ATOM),
            vec![type_dock]
        );
        let dock_states = prop_u32(&conn, dock_id, atom_state, AtomEnum::ATOM);
        assert!(
            dock_states.contains(&state_skip_taskbar),
            "dock missing SKIP_TASKBAR"
        );
        assert!(
            dock_states.contains(&state_skip_pager),
            "dock missing SKIP_PAGER"
        );
        assert!(dock_states.contains(&state_above), "dock missing ABOVE");
        let dock_hints = prop_u32(&conn, dock_id, atom_wm_hints, AtomEnum::WM_HINTS);
        assert!(dock_hints.len() >= 2, "dock missing WM_HINTS");
        assert_ne!(dock_hints[0] & 1, 0, "dock InputHint flag unset");
        assert_eq!(dock_hints[1], 0, "dock WM_HINTS input should be 0");
        assert_eq!(
            prop_u32(&conn, dock_id, atom_strut_partial, AtomEnum::CARDINAL),
            vec![0, 0, 40, 0, 0, 0, 0, 0, 0, 1279, 0, 0]
        );
        assert_eq!(
            prop_u32(&conn, dock_id, atom_strut, AtomEnum::CARDINAL),
            vec![0, 0, 40, 0]
        );

        // Widget properties.
        let widget_attr = conn
            .get_window_attributes(widget_id)
            .expect("widget attr")
            .reply()
            .expect("widget attr reply");
        assert!(!widget_attr.override_redirect);
        assert_eq!(
            prop_u32(&conn, widget_id, atom_type, AtomEnum::ATOM),
            vec![type_desktop]
        );
        let widget_states = prop_u32(&conn, widget_id, atom_state, AtomEnum::ATOM);
        assert!(widget_states.contains(&state_below), "widget missing BELOW");
        assert!(
            widget_states.contains(&state_skip_taskbar),
            "widget missing SKIP_TASKBAR"
        );

        // Overlay input shape read-back and click-through proof.
        let rects = input_rects(&conn, overlay_id);
        assert_eq!(rects.len(), 1, "expected 1 input rect, got {rects:?}");
        assert_eq!(
            (rects[0].x, rects[0].y, rects[0].width, rects[0].height),
            (0, 0, 100, 60)
        );

        // Click at (200 + 180, 200 + 80) is outside overlay's input region -> hits window below.
        click_at(&conn, root, 380, 280);
        assert_eq!(
            BELOW_CLICKS.load(Ordering::SeqCst),
            1,
            "transparent click must hit below"
        );
        assert_eq!(
            OVERLAY_CLICKS.load(Ordering::SeqCst),
            0,
            "transparent click must miss overlay"
        );

        // Click at (200 + 40, 200 + 30) is inside overlay's input region -> hits overlay.
        click_at(&conn, root, 240, 230);
        assert_eq!(
            OVERLAY_CLICKS.load(Ordering::SeqCst),
            1,
            "region click must hit overlay"
        );
        assert_eq!(
            BELOW_CLICKS.load(Ordering::SeqCst),
            1,
            "region click must not pass through"
        );

        // Switch overlay to ClickThrough::All and verify empty input shape + pass-through.
        SWITCH_ALL_TX.get().expect("switch tx").set(true);
        let start = Instant::now();
        while !input_rects(&conn, overlay_id).is_empty() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "ClickThrough::All did not clear shape"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
        click_at(&conn, root, 240, 230);
        assert_eq!(
            BELOW_CLICKS.load(Ordering::SeqCst),
            2,
            "ClickThrough::All must pass clicks"
        );
        assert_eq!(
            OVERLAY_CLICKS.load(Ordering::SeqCst),
            1,
            "ClickThrough::All must ignore clicks"
        );

        // Clear edge reserve at runtime and verify strut properties are removed.
        CLEAR_STRUT_TX.get().expect("clear tx").set(true);
        let start = Instant::now();
        while !prop_u32(&conn, dock_id, atom_strut_partial, AtomEnum::CARDINAL).is_empty() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "strut was not deleted"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
        assert!(prop_u32(&conn, dock_id, atom_strut, AtomEnum::CARDINAL).is_empty());

        // Verify the event loop sleeps with zero idle wakeups once settled.
        std::thread::sleep(Duration::from_millis(2600));
        let start_sleeps = sleeps();
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(sleeps() - start_sleeps, 0, "event loop woke up while idle");

        println!("desk_x11: all property, click-through, and idle checks passed");
    }
}
