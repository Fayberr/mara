//! The twelve things to try, each a page of its own.

mod color;
mod files;
mod lamp;
mod movement;
mod notice;
mod pointer;
pub mod system;
mod web;
pub mod window;

use crate::record::STEPS;
use crate::session::Probe;
use mara::prelude::*;

pub struct Guide {
    pub todo: &'static str,
    pub see: &'static str,
}

pub const NAMES: [&str; STEPS] = [
    "Title bar and edges",
    "Full screen",
    "Small window on top",
    "Choosing files",
    "Notification and badge",
    "Web page",
    "Settings of Windows",
    "Own mouse pointers",
    "Color from the screen",
    "3D lamp",
    "Movement",
    "Second screen",
];

pub const GUIDES: [Guide; STEPS] = [
    Guide {
        todo: "Please use this window like any other, and work through the list below. Also rest the pointer for a moment on the middle button at the top right.",
        see: "everything works as in other Windows programs, and Windows offers its window layouts at the middle button.",
    },
    Guide {
        todo: "Switch full screen on and off, once with the button and once with the key F11. Then make the window as large as possible with the middle button at the top right, and do it again.",
        see: "the program fills the whole screen, also over the taskbar, and afterwards the window is exactly where it was.",
    },
    Guide {
        todo: "Open the small window, then click another program, for example the Explorer. Then move the small window by pulling on it, and close it with its button.",
        see: "the small window stays above the other program all the time.",
    },
    Guide {
        todo: "Try each button once and choose anything you like. Your files are neither opened nor changed, only their names are shown here.",
        see: "the usual Windows dialogs, and afterwards the names of what you chose.",
    },
    Guide {
        todo: "Show the notification and click on it, then show it again and click its button. After that, switch the badge in the taskbar on and off. The notification is sent without a sound, but Windows may still play one.",
        see: "a notification at the edge of the screen, and a red 3, with a half filled bar, blue on Windows 11 and green before, on the program's icon in the taskbar.",
    },
    Guide {
        todo: "The framed area is a small web page. Press its button, type something, scroll it down to the end, and then make this window wider or narrower.",
        see: "the page looks sharp, stays inside its frame and follows the size of the window.",
    },
    Guide {
        todo: "Open each of the three Windows settings with its button, change it, look at this window, and then set it back to what it was.",
        see: "this window takes over the change at once, without being clicked.",
    },
    Guide {
        todo: "Move the pointer into each field and click exactly on the small cross in it. If you have a second screen, move the window there and do it again.",
        see: "a ring, an arrow and a large target in place of the usual pointer, sharp and without flickering.",
    },
    Guide {
        todo: "Each button starts picking a color from the screen. Pick one of the colored fields below, the way the button says.",
        see: "a magnifier that follows the pointer, and afterwards the same color in the small box below the fields.",
    },
    Guide {
        todo: "Turn the lamp with the mouse, zoom with the wheel and move it with the right mouse button. Click the lamp's head, pull the sliders, then let it turn by itself and keep your hands still for a few seconds.",
        see: "the lamp moves smoothly, and clicking its head switches the light.",
    },
    Guide {
        todo: "Click a picture to open it and click again to go back, also quickly in between. Then arrange the tiles anew a few times.",
        see: "the pictures glide and grow to their new place, and nothing jumps or flickers.",
    },
    Guide {
        todo: "Pull this window to your other screen and look at the samples below, then pull it back.",
        see: "text and lines are sharp on both screens, and everything keeps a fitting size.",
    },
];

pub fn page(cx: Scope, probe: Probe) -> Element {
    match probe.step {
        0 => window::edges(cx, probe),
        1 => window::full_screen(cx, probe),
        2 => window::small(cx, probe),
        3 => files::page(cx, probe),
        4 => notice::page(cx, probe),
        5 => web::page(cx, probe),
        6 => system::page(cx, probe),
        7 => pointer::page(cx, probe),
        8 => color::page(cx, probe),
        9 => lamp::page(cx, probe),
        10 => movement::page(cx, probe),
        _ => window::second_screen(cx, probe),
    }
    .shrink(0.0)
}
