//! Line icons on a 20 by 20 grid, all drawn with the same stroke.

use mara::prelude::*;

pub const HASH: &str = "M8 3.5 6.2 16.5 M13.8 3.5 12 16.5 M4 7.5h13 M3 12.5h13";
pub const MEGAPHONE: &str =
    "M3 8.5v3l3 .5 8 4V4L6 8 3 8.5Z M6 12l1 5h2.5l-.8-4.4 M17 8.5a2.5 2.5 0 0 1 0 3";
pub const SPEAKER: &str =
    "M3 8h3l4-4v12l-4-4H3Z M13 7a4 4 0 0 1 0 6 M15.2 4.8a7.2 7.2 0 0 1 0 10.4";
pub const CHEVRON_DOWN: &str = "M5 8l5 5 5-5";
pub const CHEVRON_RIGHT: &str = "M8 5l5 5-5 5";
pub const SEARCH: &str = "M13.5 8.5a5 5 0 1 1-10 0 5 5 0 0 1 10 0Z M12.2 12.2 17 17";
pub const PEOPLE: &str = "M13 16c0-3-2.2-4.5-5-4.5S3 13 3 16 M8 9.5a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z M13 3.8a3 3 0 0 1 0 5.6 M14.5 11.7c1.6.7 2.5 2.1 2.5 4.3";
pub const PANEL: &str = "M3 4h14v12H3Z M8 4v12";
pub const GEAR: &str = "M10 12.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z M10 2.8l1 2.3 2.5-.8.8 2.5 2.3 1-1.2 2.2 1.2 2.2-2.3 1-.8 2.5-2.5-.8-1 2.3-1-2.3-2.5.8-.8-2.5-2.3-1L4.6 10 3.4 7.8l2.3-1 .8-2.5 2.5.8Z";
pub const SEND: &str = "M3 9.5 17 3l-4.5 14-3-5.5Z M9.5 11.5 17 3";
pub const REPLY: &str = "M8.5 4.5 3.5 9l5 4.5 M3.5 9H11c3.6 0 5.5 2.2 5.5 6";
pub const SMILE: &str = "M17.2 10a7.2 7.2 0 1 1-14.4 0 7.2 7.2 0 0 1 14.4 0Z M7 12c.7 1.2 1.7 1.8 3 1.8s2.3-.6 3-1.8 M7.6 8v.2 M12.4 8v.2";
pub const EDIT: &str =
    "M4 16l.8-3.4L13 4.4a1.7 1.7 0 0 1 2.6 0 1.7 1.7 0 0 1 0 2.6L7.4 15.2Z M11.8 5.6l2.6 2.6";
pub const THREAD: &str = "M4 4h12v8.5H10L6.5 16v-3.5H4Z M7 7h6 M7 9.8h4";
pub const CLOSE: &str = "M5 5l10 10 M15 5 5 15";
pub const DOWN: &str = "M10 3.5v12 M5 11l5 5 5-5";
pub const CLIP: &str = "M15.5 9.5l-5.8 5.8a3.3 3.3 0 0 1-4.7-4.7l6.4-6.4a2.2 2.2 0 0 1 3.1 3.1l-6.3 6.3a1.1 1.1 0 0 1-1.6-1.6L12 6.6";
pub const STICKER: &str = "M10 3a7 7 0 1 0 7 7h-4a3 3 0 0 1-3-3Z M10 3l7 7";
pub const BELL_OFF: &str =
    "M5 14V9a5 5 0 0 1 8-4 M15 9v5 M3.5 14h13 M8.5 16.5a1.6 1.6 0 0 0 3 0 M3.5 3.5l13 13";
pub const PIN: &str = "M7.5 3.5h5l-.6 4.3 2.6 2.7H5.5l2.6-2.7Z M10 10.5V17";
pub const AT: &str =
    "M13 10a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z M13 7v4.2a2 2 0 0 0 4 0V10a7 7 0 1 0-3 5.7";
pub const DIRECT: &str = "M4 4.5h12v9H9l-4 3v-3H4Z";
pub const POP_OUT: &str = "M11 4h5v5 M16 4l-7 7 M14 11.5V16H4V6h4.5";
pub const PHONE_OFF: &str =
    "M3.5 11.5c3.6-3.6 9.4-3.6 13 0l-2 2.3-2.4-1.3v-1.8a7.5 7.5 0 0 0-4.2 0v1.8l-2.4 1.3Z";
pub const MIC: &str = "M10 3a2.3 2.3 0 0 0-2.3 2.3v4.4a2.3 2.3 0 0 0 4.6 0V5.3A2.3 2.3 0 0 0 10 3Z M5.5 9.5a4.5 4.5 0 0 0 9 0 M10 14v3";
pub const MIC_OFF: &str = "M12.3 8V5.3a2.3 2.3 0 0 0-4.6-.3 M7.7 7.7v2a2.3 2.3 0 0 0 4 1.6 M5.5 9.5a4.5 4.5 0 0 0 7.3 3.5 M14.5 9.5a4.5 4.5 0 0 1-.3 1.6 M10 14v3 M3.5 3.5l13 13";
pub const HEADPHONES: &str = "M4 15v-5a6 6 0 0 1 12 0v5 M4 12h2.5v4.5H4Z M13.5 12H16v4.5h-2.5Z";
pub const COPY: &str = "M7 7h9v9H7Z M13 7V4H4v9h3";
pub const FILE: &str = "M5 3h7l3 3v11H5Z M12 3v3h3 M7.5 10h5 M7.5 13h5";
pub const WARN: &str = "M10 3 18 17H2Z M10 8.5v4 M10 14.8v.2";
pub const INVITE: &str = "M11 16c0-3-1.8-4.5-4.5-4.5S2 13 2 16 M6.5 9.5a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z M14.5 7v6 M11.5 10h6";

pub const LINK: &str = "M8.6 11.4a3 3 0 0 0 4.2 0l2.6-2.6a3 3 0 0 0-4.2-4.2l-1.1 1.1 M11.4 8.6a3 3 0 0 0-4.2 0l-2.6 2.6a3 3 0 0 0 4.2 4.2l1.1-1.1";
pub const UNREAD: &str =
    "M10.5 4.5H3.5v9h3v3l4-3h6V9.5 M15 6.5a2.2 2.2 0 1 0 0-4.4 2.2 2.2 0 0 0 0 4.4Z";
pub const TRASH: &str = "M4 6h12 M8 6V3.8h4V6 M5.5 6l.7 10.5h7.6l.7-10.5 M8.4 9v4.5 M11.6 9v4.5";
pub const CHECK: &str = "M4 10.5l4 4 8-9";
pub const PLUS: &str = "M10 4v12 M4 10h12";
pub const HOME: &str = "M3.5 9 10 3.5 16.5 9v7.5h-13Z M8 16.5v-4.5h4v4.5";

/// The icon of a menu entry, in the menu's icon color.
pub fn menu_glyph(data: &'static str) -> impl Fn() -> Element {
    move || glyph(data, 16.0)
}

/// An icon in the color of the text around it.
pub fn glyph(data: &'static str, size: f32) -> Element {
    mara::picture::icon(data)
        .view_box(0.0, 0.0, 20.0, 20.0)
        .stroke_current(1.55)
        .size(size)
        .shrink(0.0)
        .pointer_events(false)
        .into_element()
}
