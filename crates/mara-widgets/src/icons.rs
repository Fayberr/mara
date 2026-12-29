//! A small set of icons as filled paths on a 16 by 16 grid, so they take the
//! text color. Any path data on the same grid works where an icon is accepted.

/// ```
/// use mara_widgets::{button, icons};
/// let save = button("Save").icon(icons::CHECK).primary();
/// ```
pub const CHECK: &str = "M12.97 4.22a.75.75 0 0 1 .06 1.06l-5.5 6a.75.75 0 0 1-1.08.02l-3-3a.75.75 \
                         0 1 1 1.06-1.06l2.45 2.45 4.95-5.41a.75.75 0 0 1 1.06-.06Z";
/// A horizontal bar, as for a mixed checkbox.
pub const MINUS: &str = "M3.75 7.2h8.5a.8.8 0 0 1 0 1.6h-8.5a.8.8 0 0 1 0-1.6Z";
pub const PLUS: &str = "M8 2.75a.75.75 0 0 1 .75.75v3.75h3.75a.75.75 0 0 1 0 1.5H8.75v3.75a.75.75 \
                        0 0 1-1.5 0V8.75H3.5a.75.75 0 0 1 0-1.5h3.75V3.5A.75.75 0 0 1 8 2.75Z";
pub const CLOSE: &str = "M4.22 4.22a.75.75 0 0 1 1.06 0L8 6.94l2.72-2.72a.75.75 0 1 1 1.06 \
                         1.06L9.06 8l2.72 2.72a.75.75 0 1 1-1.06 1.06L8 9.06l-2.72 2.72a.75.75 0 \
                         0 1-1.06-1.06L6.94 8 4.22 5.28a.75.75 0 0 1 0-1.06Z";
pub const SEARCH: &str = "M7 2a5 5 0 0 1 3.96 8.06l2.82 2.82a.75.75 0 0 1-1.06 1.06l-2.82-2.82A5 \
                          5 0 1 1 7 2Zm0 1.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7Z";
pub const TRASH: &str = "M6.25 2h3.5c.55 0 1 .45 1 1v.5h2.5a.65.65 0 0 1 0 1.3h-.56l-.55 7.9c-.05.73\
                         -.66 1.3-1.4 1.3H5.26c-.74 0-1.35-.57-1.4-1.3l-.55-7.9h-.56a.65.65 0 0 1 0\
                         -1.3h2.5V3c0-.55.45-1 1-1Zm-1.63 2.8.53 7.8c0 .05.05.1.1.1h5.5c.05 0 .1-.05\
                         .1-.1l.53-7.8H4.62Z";
pub const ARROW_RIGHT: &str = "M8.72 3.22a.75.75 0 0 1 1.06 0l4.25 4.25a.75.75 0 0 1 0 1.06l-4.25 \
                               4.25a.75.75 0 0 1-1.06-1.06l2.97-2.97H2.75a.75.75 0 0 1 0-1.5h8.94L\
                               8.72 4.28a.75.75 0 0 1 0-1.06Z";

pub const CHEVRON_DOWN: &str = "M4.22 6.22a.75.75 0 0 1 1.06 0L8 8.94l2.72-2.72a.75.75 0 1 1 \
                                1.06 1.06l-3.25 3.25a.75.75 0 0 1-1.06 0L4.22 7.28a.75.75 0 0 1 \
                                0-1.06Z";
pub const CHEVRON_RIGHT: &str = "M6.22 4.22a.75.75 0 0 1 1.06 0l3.25 3.25a.75.75 0 0 1 0 \
                                 1.06l-3.25 3.25a.75.75 0 0 1-1.06-1.06L8.94 8 6.22 5.28a.75.75 \
                                 0 0 1 0-1.06Z";
/// A dot in a circle's place: information.
pub const INFO: &str = "M8 1.5a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13ZM8 6.9a.85.85 0 0 0-.85.85v3\
                        a.85.85 0 0 0 1.7 0v-3A.85.85 0 0 0 8 6.9Zm0-2.65a1 1 0 1 0 0 2 1 1 0 0 0 \
                        0-2Z";
pub const SUCCESS: &str = "M8 1.5a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13Zm2.72 4.22L7 9.44 5.28 \
                           7.72a.75.75 0 0 0-1.06 1.06l2.25 2.25a.75.75 0 0 0 1.06 0l4.25-4.25a.75\
                           .75 0 0 0-1.06-1.06Z";
pub const WARNING: &str = "M6.7 2.4c.58-1 2.02-1 2.6 0l5.03 8.7c.58 1-.14 2.25-1.3 2.25H2.97c-1.16 \
                           0-1.88-1.25-1.3-2.25ZM8 5.4a.75.75 0 0 0-.75.75v2.6a.75.75 0 0 0 1.5 \
                           0v-2.6A.75.75 0 0 0 8 5.4Zm0 4.75a.9.9 0 1 0 0 1.8.9.9 0 0 0 0-1.8Z";
pub const INBOX: &str = "M4.3 2.5h7.4c.6 0 1.14.36 1.37.92l1.36 3.3c.05.11.07.23.07.35v4.43a2 2 0 \
                         0 1-2 2h-9a2 2 0 0 1-2-2V7.07c0-.12.02-.24.07-.35l1.36-3.3c.23-.56.77-.92 \
                         1.37-.92ZM4.43 4 3.2 7h2.55c.33 0 .62.22.72.53a1.6 1.6 0 0 0 3.06 0 \
                         .75.75 0 0 1 .72-.53h2.55l-1.23-3ZM3 8.5v3c0 .28.22.5.5.5h9a.5.5 0 0 0 \
                         .5-.5v-3h-2.2a3.1 3.1 0 0 1-5.6 0Z";
pub const FOLDER: &str = "M2 4.5A1.75 1.75 0 0 1 3.75 2.75h2.2c.46 0 .91.18 1.24.51L8.18 \
                          4.25h4.07A1.75 1.75 0 0 1 14 6v5.75a1.75 1.75 0 0 1-1.75 1.75h-8.5A1.75 \
                          1.75 0 0 1 2 11.75ZM3.75 4.1a.4.4 0 0 0-.4.4v7.25c0 .22.18.4.4.4h8.5a.4\
                          .4 0 0 0 .4-.4V6a.4.4 0 0 0-.4-.4H7.62L6.23 4.22a.4.4 0 0 0-.28-.12Z";
pub const COPY: &str = "M6 1.75h5.5A1.75 1.75 0 0 1 13.25 3.5V9a1.75 1.75 0 0 1-1.75 1.75H11v-1.5h\
                        .5a.25.25 0 0 0 .25-.25V3.5a.25.25 0 0 0-.25-.25H6a.25.25 0 0 0-.25.25V4h\
                        -1.5v-.5A1.75 1.75 0 0 1 6 1.75ZM4.5 5.25H10A1.75 1.75 0 0 1 11.75 7v5.5A1\
                        .75 1.75 0 0 1 10 14.25H4.5a1.75 1.75 0 0 1-1.75-1.75V7A1.75 1.75 0 0 1 \
                        4.5 5.25Zm0 1.5a.25.25 0 0 0-.25.25v5.5c0 .14.11.25.25.25H10a.25.25 0 0 0 \
                        .25-.25V7a.25.25 0 0 0-.25-.25Z";
pub const PENCIL: &str = "M10.04 3.14A2 2 0 0 1 12.86 5.96L6.01 12.82 2.54 13.46l.64-3.47ZM11.91 \
                          5.01A.65.65 0 0 0 10.99 4.09L4.41 10.67 3.88 12.12l1.45-.53Z";

#[cfg(test)]
mod tests {
    use mara_scene::Path;

    #[test]
    fn every_icon_parses_and_fits_its_grid() {
        for icon in [
            super::CHECK,
            super::MINUS,
            super::PLUS,
            super::CLOSE,
            super::SEARCH,
            super::TRASH,
            super::ARROW_RIGHT,
            super::CHEVRON_DOWN,
            super::CHEVRON_RIGHT,
            super::INFO,
            super::SUCCESS,
            super::WARNING,
            super::INBOX,
            super::FOLDER,
            super::COPY,
            super::PENCIL,
        ] {
            let bounds = Path::from_svg(icon)
                .expect("valid path data")
                .bounds()
                .expect("not empty");
            assert!(bounds.x >= 0.0 && bounds.y >= 0.0, "{icon}: {bounds:?}");
            assert!(bounds.right() <= 16.0 && bounds.bottom() <= 16.0, "{icon}");
        }
    }
}
