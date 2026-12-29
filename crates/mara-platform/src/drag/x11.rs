//! X11 XDND v5 drag-and-drop source (with optional preview window).

use super::{DragOutcome, LocalWindow, encode_png, encode_uri_list};
use mara_types::{ClipboardImage, DragData, DragRequest, DragResult, Point};
use std::time::{Duration, Instant};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Window;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt, CreateWindowAux, EventMask, GrabMode,
    ImageFormat, PropMode, SelectionNotifyEvent, SelectionRequestEvent, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const XDND_VERSION: u32 = 5;

struct Atoms {
    xdnd_selection: Atom,
    xdnd_aware: Atom,
    xdnd_type_list: Atom,
    xdnd_enter: Atom,
    xdnd_position: Atom,
    xdnd_status: Atom,
    xdnd_leave: Atom,
    xdnd_drop: Atom,
    xdnd_finished: Atom,
    xdnd_action_copy: Atom,
    xdnd_action_list: Atom,
    text_uri_list: Atom,
    utf8_string: Atom,
    text_plain_utf8: Atom,
    text_plain: Atom,
    image_png: Atom,
    image_rgba: Atom,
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
            xdnd_selection: get("XdndSelection")?,
            xdnd_aware: get("XdndAware")?,
            xdnd_type_list: get("XdndTypeList")?,
            xdnd_enter: get("XdndEnter")?,
            xdnd_position: get("XdndPosition")?,
            xdnd_status: get("XdndStatus")?,
            xdnd_leave: get("XdndLeave")?,
            xdnd_drop: get("XdndDrop")?,
            xdnd_finished: get("XdndFinished")?,
            xdnd_action_copy: get("XdndActionCopy")?,
            xdnd_action_list: get("XdndActionList")?,
            text_uri_list: get("text/uri-list")?,
            utf8_string: get("UTF8_STRING")?,
            text_plain_utf8: get("text/plain;charset=utf-8")?,
            text_plain: get("text/plain")?,
            image_png: get("image/png")?,
            image_rgba: get("image/x-rgba")?,
        })
    }
}

pub(crate) fn start_drag(
    window: &Window,
    request: &DragRequest,
    own_windows: &[LocalWindow],
) -> DragOutcome {
    let raw = window.window_handle().map(|h| h.as_raw());
    let is_x11 = matches!(
        raw,
        Ok(RawWindowHandle::Xlib(_)) | Ok(RawWindowHandle::Xcb(_))
    );
    if !is_x11 {
        // Honest Wayland limitation: winit 0.30.13 only exposes `xdg_toplevel()`,
        // not `wl_seat`, `wl_data_device_manager`, or the button-press serial
        // required by `wl_data_device.start_drag`.
        static WARN: std::sync::Once = std::sync::Once::new();
        WARN.call_once(|| {
            eprintln!(
                "mara-platform: external drag-out is unavailable on Wayland under winit 0.30.13 \
                 (missing wl_seat, wl_data_device_manager, and input serial)"
            );
        });
        return DragOutcome::Done(DragResult::Cancelled);
    }

    release_press_grab(window);
    run_xdnd(request, own_windows).unwrap_or(DragOutcome::Done(DragResult::Cancelled))
}

/// Since the button went down in one of winit's windows, the server holds the
/// pointer for winit's connection and refuses the drag's own grab, made on
/// another one. Only the holder can give it up.
fn release_press_grab(window: &Window) {
    let Ok(RawDisplayHandle::Xlib(handle)) = window.display_handle().map(|h| h.as_raw()) else {
        return;
    };
    let (Some(display), Ok(xlib)) = (handle.display, x11_dl::xlib::Xlib::open()) else {
        return;
    };
    let display = display.as_ptr().cast();
    // SAFETY: winit's display stays open while `window` lives, and winit
    // initialized Xlib for use from threads.
    unsafe {
        (xlib.XUngrabPointer)(display, x11_dl::xlib::CurrentTime);
        // The server has to have let go before the other connection asks.
        (xlib.XSync)(display, x11_dl::xlib::False);
    }
}

fn offered_types(atoms: &Atoms, data: &DragData) -> Vec<Atom> {
    match data {
        DragData::Files(_) => vec![atoms.text_uri_list],
        DragData::Text(_) => vec![
            atoms.utf8_string,
            atoms.text_plain_utf8,
            atoms.text_plain,
            u32::from(AtomEnum::STRING),
        ],
        DragData::Image(_) => vec![atoms.image_png, atoms.image_rgba],
        _ => Vec::new(),
    }
}

fn payload_for_target(atoms: &Atoms, data: &DragData, target: Atom) -> Option<(Atom, Vec<u8>)> {
    match data {
        DragData::Files(paths) if target == atoms.text_uri_list => {
            Some((atoms.text_uri_list, encode_uri_list(paths)))
        }
        DragData::Text(text)
            if target == atoms.utf8_string
                || target == atoms.text_plain_utf8
                || target == atoms.text_plain
                || target == u32::from(AtomEnum::STRING) =>
        {
            Some((target, text.as_bytes().to_vec()))
        }
        DragData::Image(image) if target == atoms.image_png => {
            Some((atoms.image_png, encode_png(image)?))
        }
        DragData::Image(image) if target == atoms.image_rgba && image.has_valid_len() => {
            let mut bytes = Vec::with_capacity(8 + image.rgba.len());
            bytes.extend_from_slice(&image.width.to_le_bytes());
            bytes.extend_from_slice(&image.height.to_le_bytes());
            bytes.extend_from_slice(&image.rgba);
            Some((atoms.image_rgba, bytes))
        }
        _ => None,
    }
}

fn run_xdnd(request: &DragRequest, own_windows: &[LocalWindow]) -> Option<DragOutcome> {
    run_xdnd_on(None, request, own_windows)
}

fn run_xdnd_on(
    display: Option<&str>,
    request: &DragRequest,
    own_windows: &[LocalWindow],
) -> Option<DragOutcome> {
    let (conn, screen_num) = RustConnection::connect(display).ok()?;
    let screen = conn.setup().roots.get(screen_num)?;
    let root = screen.root;
    let depth = screen.root_depth;
    let atoms = Atoms::intern(&conn)?;
    let types = offered_types(&atoms, &request.data);
    if types.is_empty() {
        return None;
    }

    let source = conn.generate_id().ok()?;
    conn.create_window(
        depth,
        source,
        root,
        -100,
        -100,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new().override_redirect(1),
    )
    .ok()?;
    conn.change_property32(
        PropMode::REPLACE,
        source,
        atoms.xdnd_type_list,
        AtomEnum::ATOM,
        &types,
    )
    .ok()?;
    conn.change_property32(
        PropMode::REPLACE,
        source,
        atoms.xdnd_action_list,
        AtomEnum::ATOM,
        &[atoms.xdnd_action_copy],
    )
    .ok()?;
    conn.set_selection_owner(source, atoms.xdnd_selection, x11rb::CURRENT_TIME)
        .ok()?;
    let owner = conn
        .get_selection_owner(atoms.xdnd_selection)
        .ok()?
        .reply()
        .ok()?
        .owner;
    if owner != source {
        let _ = conn.destroy_window(source);
        return None;
    }

    let preview = request
        .image
        .as_ref()
        .and_then(|img| create_preview(&conn, root, depth, screen.root_visual, img));
    let hotspot = match (&request.image, request.hotspot) {
        (Some(_), Some(pt)) => (pt.x.round() as i32, pt.y.round() as i32),
        (Some(img), None) => ((img.width / 2) as i32, (img.height / 2) as i32),
        (None, _) => (0, 0),
    };

    let grab = conn
        .grab_pointer(
            false,
            root,
            EventMask::POINTER_MOTION | EventMask::BUTTON_RELEASE,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        )
        .ok()?
        .reply()
        .ok()?;
    let grabbed = grab.status == x11rb::protocol::xproto::GrabStatus::SUCCESS;
    let kb_grabbed = conn
        .grab_keyboard(
            false,
            root,
            x11rb::CURRENT_TIME,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
        )
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|r| r.status == x11rb::protocol::xproto::GrabStatus::SUCCESS);

    let mut current_target: Option<u32> = None;
    let mut target_accepts = false;
    let mut drop_pos: (i32, i32);
    let mut outcome = DragOutcome::Done(DragResult::Cancelled);
    let mut awaiting_finish = false;
    let mut finish_deadline = Instant::now();

    // The margins of popup windows, and tooltips, take no pointer, and the
    // search for a target must look through them as the server does.
    let mut skip: Vec<u32> = own_windows
        .iter()
        .flat_map(|w| w.popups.iter().map(|p| p.native))
        .collect();
    skip.extend(preview.map(|(w, _, _)| w));
    // A drop on one of the own popups is routed directly, so nothing under it
    // is a target.
    let target_at = |conn: &RustConnection, pos: (i32, i32)| {
        if hit_popup(own_windows, pos).is_some() {
            return None;
        }
        find_xdnd_target(conn, root, atoms.xdnd_aware, pos, &skip)
    };

    let move_preview = |conn: &RustConnection, rx: i32, ry: i32| {
        if let Some((win, _, _)) = preview {
            let _ = conn.configure_window(
                win,
                &x11rb::protocol::xproto::ConfigureWindowAux::new()
                    .x(rx - hotspot.0)
                    .y(ry - hotspot.1),
            );
        }
    };

    // Query initial pointer position so even an immediate release resolves a target.
    if let Some(ptr) = conn.query_pointer(root).ok().and_then(|c| c.reply().ok()) {
        drop_pos = (ptr.root_x as i32, ptr.root_y as i32);
        move_preview(&conn, drop_pos.0, drop_pos.1);
        if let Some(target) = target_at(&conn, drop_pos) {
            send_enter(&conn, source, target, &atoms, &types);
            send_position(&conn, source, target, &atoms, drop_pos, x11rb::CURRENT_TIME);
            current_target = Some(target);
        }
    }
    let _ = conn.flush();

    let drag_deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if awaiting_finish && Instant::now() >= finish_deadline {
            break;
        }
        if !awaiting_finish && Instant::now() >= drag_deadline {
            break;
        }
        let event = match conn.poll_for_event().ok().flatten() {
            Some(ev) => ev,
            None => {
                if !grabbed && !awaiting_finish {
                    // Pointer grab failed (e.g. compositor held it): release immediately.
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
        };
        match event {
            Event::SelectionRequest(req) => {
                answer_selection_request(&conn, &atoms, &request.data, &req);
                let _ = conn.flush();
            }
            Event::MotionNotify(ev) if !awaiting_finish => {
                drop_pos = (ev.root_x as i32, ev.root_y as i32);
                move_preview(&conn, drop_pos.0, drop_pos.1);
                let next_target = target_at(&conn, drop_pos);
                if next_target != current_target {
                    if let Some(old) = current_target {
                        send_leave(&conn, source, old, &atoms);
                    }
                    target_accepts = false;
                    if let Some(new_t) = next_target {
                        send_enter(&conn, source, new_t, &atoms, &types);
                    }
                    current_target = next_target;
                }
                if let Some(target) = current_target {
                    send_position(&conn, source, target, &atoms, drop_pos, ev.time);
                }
                let _ = conn.flush();
            }
            Event::KeyPress(ev) if ev.detail == 9 && !awaiting_finish => {
                // X11 keycode 9 is Escape.
                if let Some(old) = current_target.take() {
                    send_leave(&conn, source, old, &atoms);
                }
                break;
            }
            Event::ClientMessage(msg) => {
                if msg.type_ == atoms.xdnd_status {
                    let data = msg.data.as_data32();
                    if current_target == Some(data[0]) {
                        target_accepts = (data[1] & 1) != 0;
                    }
                } else if msg.type_ == atoms.xdnd_finished {
                    let data = msg.data.as_data32();
                    if (data[1] & 1) != 0 || awaiting_finish {
                        outcome = DragOutcome::Done(DragResult::Completed);
                    }
                    break;
                }
            }
            Event::ButtonRelease(ev) if !awaiting_finish => {
                drop_pos = (ev.root_x as i32, ev.root_y as i32);
                if let Some(local) = hit_local_window(own_windows, drop_pos) {
                    if let Some(old) = current_target.take() {
                        send_leave(&conn, source, old, &atoms);
                    }
                    let local_pos = Point::new(
                        ((drop_pos.0 - local.origin.0) as f64 / local.scale) as f32,
                        ((drop_pos.1 - local.origin.1) as f64 / local.scale) as f32,
                    );
                    outcome = DragOutcome::LocalDrop {
                        target: local.id,
                        position: local_pos,
                        data: request.data.clone(),
                    };
                    break;
                }
                let target = current_target.or_else(|| target_at(&conn, drop_pos));
                if let Some(target) = target
                    && target_accepts
                {
                    if let Some((win, _, _)) = preview {
                        let _ = conn.unmap_window(win);
                    }
                    send_drop(&conn, source, target, &atoms, ev.time);
                    let _ = conn.flush();
                    awaiting_finish = true;
                    finish_deadline = Instant::now() + Duration::from_millis(1500);
                } else {
                    if let Some(target) = target {
                        send_leave(&conn, source, target, &atoms);
                    }
                    break;
                }
            }
            _ => {}
        }
    }

    if kb_grabbed {
        let _ = conn.ungrab_keyboard(x11rb::CURRENT_TIME);
    }
    if grabbed {
        let _ = conn.ungrab_pointer(x11rb::CURRENT_TIME);
    }
    if let Some((win, gc, _)) = preview {
        let _ = conn.free_gc(gc);
        let _ = conn.destroy_window(win);
    }
    let _ = conn.destroy_window(source);
    let _ = conn.sync();
    Some(outcome)
}

/// The window one of whose popups takes the pointer at `pos`.
fn hit_popup(own_windows: &[LocalWindow], pos: (i32, i32)) -> Option<&LocalWindow> {
    own_windows.iter().find(|w| {
        w.popups.iter().any(|p| {
            let r = p.input;
            pos.0 >= r.x && pos.1 >= r.y && pos.0 < r.right() && pos.1 < r.bottom()
        })
    })
}

/// The own window a release at `root_pos` drops on. Popups are on top.
fn hit_local_window(own_windows: &[LocalWindow], root_pos: (i32, i32)) -> Option<&LocalWindow> {
    hit_popup(own_windows, root_pos).or_else(|| {
        own_windows.iter().find(|w| {
            root_pos.0 >= w.origin.0
                && root_pos.1 >= w.origin.1
                && root_pos.0 < w.origin.0 + w.size.0 as i32
                && root_pos.1 < w.origin.1 + w.size.1 as i32
        })
    })
}

fn find_xdnd_target(
    conn: &RustConnection,
    root: u32,
    xdnd_aware: Atom,
    pos: (i32, i32),
    skip: &[u32],
) -> Option<u32> {
    let mut stack = vec![(root, 0i32, 0i32)];
    let mut found = None;
    while let Some((win, ox, oy)) = stack.pop() {
        let Some(tree) = conn.query_tree(win).ok().and_then(|c| c.reply().ok()) else {
            continue;
        };
        for &child in tree.children.iter().rev() {
            if skip.contains(&child) {
                continue;
            }
            let Some(attr) = conn
                .get_window_attributes(child)
                .ok()
                .and_then(|c| c.reply().ok())
            else {
                continue;
            };
            if attr.map_state != x11rb::protocol::xproto::MapState::VIEWABLE {
                continue;
            }
            let Some(geom) = conn.get_geometry(child).ok().and_then(|c| c.reply().ok()) else {
                continue;
            };
            let cx = ox + geom.x as i32;
            let cy = oy + geom.y as i32;
            if pos.0 >= cx
                && pos.1 >= cy
                && pos.0 < cx + geom.width as i32
                && pos.1 < cy + geom.height as i32
            {
                if has_xdnd_aware(conn, child, xdnd_aware) {
                    found = Some(child);
                }
                stack.push((child, cx, cy));
                break;
            }
        }
    }
    found
}

fn has_xdnd_aware(conn: &RustConnection, win: u32, xdnd_aware: Atom) -> bool {
    conn.get_property(false, win, xdnd_aware, AtomEnum::ATOM, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        .is_some_and(|version| version >= 3)
}

fn create_preview(
    conn: &RustConnection,
    root: u32,
    depth: u8,
    visual: u32,
    image: &ClipboardImage,
) -> Option<(u32, u32, u32)> {
    if !image.has_valid_len() || image.width == 0 || image.height == 0 {
        return None;
    }
    let w = u16::try_from(image.width.min(512)).ok()?;
    let h = u16::try_from(image.height.min(512)).ok()?;
    let win = conn.generate_id().ok()?;
    conn.create_window(
        depth,
        win,
        root,
        0,
        0,
        w,
        h,
        0,
        WindowClass::INPUT_OUTPUT,
        visual,
        &CreateWindowAux::new().override_redirect(1),
    )
    .ok()?;
    let gc = conn.generate_id().ok()?;
    conn.create_gc(gc, win, &Default::default()).ok()?;
    let mut bgrx = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = (y * image.width as usize + x) * 4;
            let [r, g, b, a] = [
                image.rgba[i],
                image.rgba[i + 1],
                image.rgba[i + 2],
                image.rgba[i + 3],
            ];
            let premul = |c: u8| ((c as u16 * a as u16) / 255) as u8;
            bgrx.extend_from_slice(&[premul(b), premul(g), premul(r), a]);
        }
    }
    let _ = conn.put_image(ImageFormat::Z_PIXMAP, win, gc, w, h, 0, 0, 0, depth, &bgrx);
    let _ = conn.map_window(win);
    Some((win, gc, visual))
}

fn answer_selection_request(
    conn: &RustConnection,
    atoms: &Atoms,
    data: &DragData,
    req: &SelectionRequestEvent,
) {
    let mut property = x11rb::NONE;
    if req.selection == atoms.xdnd_selection
        && let Some((kind, bytes)) = payload_for_target(atoms, data, req.target)
    {
        let prop = if req.property == x11rb::NONE {
            req.target
        } else {
            req.property
        };
        if conn
            .change_property8(PropMode::REPLACE, req.requestor, prop, kind, &bytes)
            .is_ok()
        {
            property = prop;
        }
    }
    let notify = SelectionNotifyEvent {
        response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: req.time,
        requestor: req.requestor,
        selection: req.selection,
        target: req.target,
        property,
    };
    let _ = conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify);
}

fn send_enter(conn: &RustConnection, source: u32, target: u32, atoms: &Atoms, types: &[Atom]) {
    let more = u32::from(types.len() > 3);
    let data = [
        source,
        (XDND_VERSION << 24) | more,
        types.first().copied().unwrap_or(0),
        types.get(1).copied().unwrap_or(0),
        types.get(2).copied().unwrap_or(0),
    ];
    let msg = ClientMessageEvent::new(32, target, atoms.xdnd_enter, data);
    let _ = conn.send_event(false, target, EventMask::NO_EVENT, msg);
}

fn send_position(
    conn: &RustConnection,
    source: u32,
    target: u32,
    atoms: &Atoms,
    pos: (i32, i32),
    time: u32,
) {
    let packed = (((pos.0 as u16) as u32) << 16) | ((pos.1 as u16) as u32);
    let msg = ClientMessageEvent::new(
        32,
        target,
        atoms.xdnd_position,
        [source, 0, packed, time, atoms.xdnd_action_copy],
    );
    let _ = conn.send_event(false, target, EventMask::NO_EVENT, msg);
}

fn send_leave(conn: &RustConnection, source: u32, target: u32, atoms: &Atoms) {
    let msg = ClientMessageEvent::new(32, target, atoms.xdnd_leave, [source, 0, 0, 0, 0]);
    let _ = conn.send_event(false, target, EventMask::NO_EVENT, msg);
}

fn send_drop(conn: &RustConnection, source: u32, target: u32, atoms: &Atoms, time: u32) {
    let msg = ClientMessageEvent::new(32, target, atoms.xdnd_drop, [source, 0, time, 0, 0]);
    let _ = conn.send_event(false, target, EventMask::NO_EVENT, msg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};

    struct Xvfb(std::process::Child, String);

    impl Xvfb {
        fn start() -> Self {
            let mut child = Command::new("Xvfb")
                .args([
                    "-displayfd",
                    "1",
                    "-screen",
                    "0",
                    "800x600x24",
                    "-nolisten",
                    "tcp",
                    "-noreset",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("Xvfb must be installed");
            let mut line = String::new();
            BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut line)
                .unwrap();
            Xvfb(child, format!(":{}", line.trim()))
        }
    }

    impl Drop for Xvfb {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn run_helper_drag(display: &str, request: DragRequest, want_atom: &str) -> Vec<u8> {
        let received: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
        let rec_clone = received.clone();
        let disp = display.to_string();
        let atom_name = want_atom.to_string();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (status_tx, status_rx) = std::sync::mpsc::channel();
        let mut status_tx = Some(status_tx);

        let target_thread = std::thread::spawn(move || {
            let (conn, screen_num) = RustConnection::connect(Some(&disp)).unwrap();
            let screen = &conn.setup().roots[screen_num];
            let atoms = Atoms::intern(&conn).unwrap();
            let want = conn
                .intern_atom(false, atom_name.as_bytes())
                .unwrap()
                .reply()
                .unwrap()
                .atom;
            let recv_prop = conn
                .intern_atom(false, b"MARA_TEST_DROP")
                .unwrap()
                .reply()
                .unwrap()
                .atom;
            let win = conn.generate_id().unwrap();
            conn.create_window(
                screen.root_depth,
                win,
                screen.root,
                100,
                100,
                300,
                300,
                0,
                WindowClass::INPUT_OUTPUT,
                screen.root_visual,
                &CreateWindowAux::new().override_redirect(1),
            )
            .unwrap();
            conn.change_property32(
                PropMode::REPLACE,
                win,
                atoms.xdnd_aware,
                AtomEnum::ATOM,
                &[5],
            )
            .unwrap();
            conn.map_window(win).unwrap();
            conn.flush().unwrap();
            ready_tx.send(win).unwrap();

            let mut src_win = 0u32;
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if let Some(ev) = conn.poll_for_event().ok().flatten() {
                    match ev {
                        Event::ClientMessage(msg) if msg.type_ == atoms.xdnd_position => {
                            let d = msg.data.as_data32();
                            src_win = d[0];
                            let status = ClientMessageEvent::new(
                                32,
                                src_win,
                                atoms.xdnd_status,
                                [win, 1, 0, 0, atoms.xdnd_action_copy],
                            );
                            conn.send_event(false, src_win, EventMask::NO_EVENT, status)
                                .unwrap();
                            conn.flush().unwrap();
                            if let Some(tx) = status_tx.take() {
                                let _ = tx.send(());
                            }
                        }
                        Event::ClientMessage(msg) if msg.type_ == atoms.xdnd_drop => {
                            let d = msg.data.as_data32();
                            src_win = d[0];
                            conn.convert_selection(
                                win,
                                atoms.xdnd_selection,
                                want,
                                recv_prop,
                                d[2],
                            )
                            .unwrap();
                            conn.flush().unwrap();
                        }
                        Event::SelectionNotify(ev) => {
                            if ev.property != x11rb::NONE {
                                let reply = conn
                                    .get_property(true, win, ev.property, AtomEnum::ANY, 0, 65536)
                                    .unwrap()
                                    .reply()
                                    .unwrap();
                                *rec_clone.lock().unwrap() = Some(reply.value);
                            }
                            let finished = ClientMessageEvent::new(
                                32,
                                src_win,
                                atoms.xdnd_finished,
                                [win, 1, atoms.xdnd_action_copy, 0, 0],
                            );
                            // Wait for the X server to execute SendEvent before closing `conn`.
                            conn.send_event(false, src_win, EventMask::NO_EVENT, finished)
                                .unwrap()
                                .check()
                                .unwrap();
                            break;
                        }
                        _ => {}
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });

        let _target_win = ready_rx.recv().unwrap();
        // Move cursor onto the target window (250, 250) and release button 1 only after
        // the target has replied with XdndStatus, avoiding timing races under load.
        let disp_for_input = display.to_string();
        let mut child = Command::new("python3")
            .args([
                "-c",
                r#"
import ctypes, sys, time
dpy = sys.argv[1].encode()
x11 = ctypes.CDLL("libX11.so.6")
xtst = ctypes.CDLL("libXtst.so.6")
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
xtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
d = x11.XOpenDisplay(dpy)
assert d
xtst.XTestFakeMotionEvent(d, -1, 200, 200, 0)
xtst.XTestFakeButtonEvent(d, 1, 1, 0)
x11.XSync(d, 0)
print("READY", flush=True)
sys.stdin.readline()
xtst.XTestFakeMotionEvent(d, -1, 250, 250, 0)
x11.XSync(d, 0)
sys.stdin.readline()
xtst.XTestFakeButtonEvent(d, 1, 0, 0)
x11.XSync(d, 0)
x11.XCloseDisplay(d)
"#,
                &disp_for_input,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn XTest helper");
        let mut ready_line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready_line)
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        std::thread::spawn(move || {
            use std::io::Write;
            std::thread::sleep(Duration::from_millis(60));
            let _ = writeln!(stdin);
            let _ = stdin.flush();
            let _ = status_rx.recv_timeout(Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(30));
            let _ = writeln!(stdin);
            let _ = stdin.flush();
        });
        let outcome = run_xdnd_on(Some(display), &request, &[]).expect("xdnd outcome");
        let _ = child.wait();
        assert!(matches!(outcome, DragOutcome::Done(DragResult::Completed)));
        target_thread.join().unwrap();
        let data = received.lock().unwrap().take();
        data.expect("target window must receive selection payload")
    }

    #[test]
    fn xdnd_transfers_files_text_and_png_with_preview() {
        let xvfb = Xvfb::start();

        let files = run_helper_drag(
            &xvfb.1,
            DragRequest::files(vec![PathBuf::from("/tmp/mara test.txt")]),
            "text/uri-list",
        );
        assert_eq!(
            String::from_utf8(files).unwrap(),
            "file:///tmp/mara%20test.txt\r\n"
        );

        let text = run_helper_drag(&xvfb.1, DragRequest::text("Hello XDND"), "UTF8_STRING");
        assert_eq!(String::from_utf8(text).unwrap(), "Hello XDND");

        let img = ClipboardImage {
            width: 4,
            height: 4,
            rgba: std::sync::Arc::from(vec![200u8; 4 * 4 * 4]),
        };
        let png = run_helper_drag(
            &xvfb.1,
            DragRequest::image(img.clone()).with_image(img),
            "image/png",
        );
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn mara_to_mara_local_drop_routes_with_scaled_coords() {
        let xvfb = Xvfb::start();
        let target_id = crate::options::WindowId(7);
        let own = [LocalWindow {
            id: target_id,
            origin: (100, 100),
            size: (300, 200),
            scale: 1.25,
            // One popup that reaches below the window.
            popups: vec![crate::drag::LocalPopup {
                native: 0,
                input: mara_types::IntRect::new(150, 280, 100, 60),
            }],
        }];
        assert_eq!(
            hit_local_window(&own, (200, 320)).map(|w| w.id),
            Some(target_id)
        );
        assert_eq!(hit_local_window(&own, (260, 320)).map(|w| w.id), None);
        assert_eq!(hit_local_window(&own, (99, 150)).map(|w| w.id), None);
        assert_eq!(
            hit_local_window(&own, (225, 200)).map(|w| w.id),
            Some(target_id)
        );

        let disp = xvfb.1.clone();
        let mut child = Command::new("python3")
            .args([
                "-c",
                r#"
import ctypes, sys
x11 = ctypes.CDLL("libX11.so.6")
xtst = ctypes.CDLL("libXtst.so.6")
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
xtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
d = x11.XOpenDisplay(sys.argv[1].encode())
assert d
xtst.XTestFakeMotionEvent(d, -1, 50, 50, 0)
xtst.XTestFakeButtonEvent(d, 1, 1, 0)
x11.XSync(d, 0)
print("READY", flush=True)
sys.stdin.readline()
xtst.XTestFakeMotionEvent(d, -1, 225, 200, 0)
xtst.XTestFakeButtonEvent(d, 1, 0, 0)
x11.XSync(d, 0)
x11.XCloseDisplay(d)
"#,
                &disp,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn XTest helper");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        std::thread::spawn(move || {
            use std::io::Write;
            std::thread::sleep(Duration::from_millis(60));
            let _ = writeln!(stdin);
            let _ = stdin.flush();
        });
        let outcome =
            run_xdnd_on(Some(&xvfb.1), &DragRequest::text("cross-window"), &own).expect("outcome");
        let _ = child.wait();
        match outcome {
            DragOutcome::LocalDrop {
                target,
                position,
                data,
            } => {
                assert_eq!(target, target_id);
                assert!((position.x - 100.0).abs() < 0.01);
                assert!((position.y - 80.0).abs() < 0.01);
                assert_eq!(data, DragData::Text("cross-window".into()));
            }
            other => panic!("expected LocalDrop, got {other:?}"),
        }
    }
}
