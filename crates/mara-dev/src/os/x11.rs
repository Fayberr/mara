//! X11 (and Xwayland). Each call uses its own connection; they are rare.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, InputFocus, PropMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

fn atom(c: &RustConnection, name: &str) -> Option<u32> {
    Some(
        c.intern_atom(false, name.as_bytes())
            .ok()?
            .reply()
            .ok()?
            .atom,
    )
}

pub fn appear_quietly(window: u64, take_no_focus: bool) {
    if !take_no_focus {
        return;
    }
    let (Ok(window), Ok((c, _))) = (u32::try_from(window), x11rb::connect(None)) else {
        return;
    };
    // EWMH: a user time of zero asks the window manager not to focus it on map.
    if let Some(time) = atom(&c, "_NET_WM_USER_TIME") {
        let _ = c.change_property32(PropMode::REPLACE, window, time, AtomEnum::CARDINAL, &[0]);
        // A round trip: the property must be in place before the window maps.
        let _ = c.get_input_focus().map(|r| r.reply());
    }
}

/// Without a window manager's help the new window is simply on top, which with
/// the same content at the same place looks the same.
pub fn place_behind(_window: u64, _other: u64) {}

pub fn activate(window: u64) {
    let (Ok(window), Ok((c, screen))) = (u32::try_from(window), x11rb::connect(None)) else {
        return;
    };
    let Some(root) = c.setup().roots.get(screen).map(|s| s.root) else {
        return;
    };
    let managed = atom(&c, "_NET_SUPPORTING_WM_CHECK")
        .and_then(|check| {
            c.get_property(false, root, check, AtomEnum::WINDOW, 0, 1)
                .ok()?
                .reply()
                .ok()
        })
        .is_some_and(|reply| reply.value_len > 0);
    if managed {
        if let Some(active) = atom(&c, "_NET_ACTIVE_WINDOW") {
            // Source 2: sent on the user's behalf, not by the window itself.
            let event = ClientMessageEvent::new(32, window, active, [2, 0, 0, 0, 0]);
            let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
            let _ = c.send_event(false, root, mask, event);
        }
    } else {
        let _ = c.set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME);
    }
    let _ = c.get_input_focus().map(|r| r.reply());
}

pub fn vanish_quietly(_window: u64) {}
