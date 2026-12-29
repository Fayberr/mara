//! Popup windows on X11: override-redirect windows the window manager leaves
//! alone, painted through a server pixmap that is their background, so that
//! the server shows the content the moment they are mapped. Without a
//! compositor there is no translucency: the window is then cut to its content,
//! with no shadow and square corners.

use super::Frame;
use mara_scene::Damage;
use mara_scene::host::PopupKind;
use mara_types::IntRect;
use std::rc::Rc;
use winit::monitor::MonitorHandle;
use winit::platform::x11::{WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClipOrdering, ConfigureWindowAux, ConnectionExt as _,
    ImageFormat, PropMode, Rectangle, StackMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// A second connection to the display, for what winit has no API for.
pub(super) struct Backend {
    conn: Rc<RustConnection>,
    root: u32,
    /// Owned by the compositing manager while one runs.
    compositor: u32,
    workarea: u32,
    desktop: u32,
}

pub(super) fn native_id(window: &Window) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

impl Backend {
    /// `None` unless `window` is an X11 window.
    pub fn new(window: &Window) -> Option<Self> {
        native_id(window)?;
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = |name: &str| {
            conn.intern_atom(false, name.as_bytes())
                .ok()?
                .reply()
                .ok()
                .map(|r| r.atom)
        };
        let compositor = atom(&format!("_NET_WM_CM_S{screen}"))?;
        let workarea = atom("_NET_WORKAREA")?;
        let desktop = atom("_NET_CURRENT_DESKTOP")?;
        Some(Self {
            conn: Rc::new(conn),
            root,
            compositor,
            workarea,
            desktop,
        })
    }

    /// The part of each monitor that panels and docks leave free.
    pub fn work_areas(&mut self, window: &Window) -> Vec<IntRect> {
        let free = self.desktop_area();
        window
            .available_monitors()
            .map(|monitor| monitor_area(&monitor))
            .map(|area| free.and_then(|free| area.intersect(free)).unwrap_or(area))
            .collect()
    }

    fn cardinals(&self, property: u32) -> Option<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, self.root, property, AtomEnum::CARDINAL, 0, 64)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.collect())
    }

    /// `_NET_WORKAREA` of the current desktop, if the window manager sets it.
    fn desktop_area(&self) -> Option<IntRect> {
        let current = self
            .cardinals(self.desktop)
            .and_then(|v| v.first().copied())
            .unwrap_or(0) as usize;
        let all = self.cardinals(self.workarea)?;
        let &[x, y, width, height] = all.as_chunks::<4>().0.get(current)?;
        let area = IntRect::new(
            x as i32,
            y as i32,
            width.min(1 << 16) as i32,
            height.min(1 << 16) as i32,
        );
        (!area.is_empty()).then_some(area)
    }

    /// Whether a compositing manager blends what windows leave transparent.
    pub fn translucent(&mut self) -> bool {
        self.composited()
    }

    fn composited(&self) -> bool {
        self.conn
            .get_selection_owner(self.compositor)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|r| r.owner != x11rb::NONE)
    }

    /// Where the pointer is, relative to `window`.
    pub fn pointer(&mut self, window: &Window) -> Option<(i32, i32)> {
        let reply = self.conn.query_pointer(native_id(window)?).ok()?;
        let reply = reply.reply().ok()?;
        Some((reply.win_x.into(), reply.win_y.into()))
    }

    /// There is no frame the user can press without the content hearing of
    /// it: a move or a focus change follows.
    pub fn take_frame_press(&mut self) -> bool {
        false
    }
}

fn monitor_area(monitor: &MonitorHandle) -> IntRect {
    let (at, size) = (monitor.position(), monitor.size());
    IntRect::new(at.x, at.y, size.width as i32, size.height as i32)
}

pub(super) fn attributes(
    attrs: WindowAttributes,
    _owner: &Window,
    kind: PopupKind,
) -> Option<WindowAttributes> {
    let kind = match kind {
        PopupKind::Tooltip => WindowType::Tooltip,
        PopupKind::Menu => WindowType::PopupMenu,
    };
    Some(
        attrs
            .with_override_redirect(true)
            .with_x11_window_type(vec![kind]),
    )
}

pub(super) struct Surface {
    conn: Rc<RustConnection>,
    window: u32,
    depth: u8,
    gc: u32,
    /// The window's background, and its size.
    pixmap: Option<(u32, u32, u32)>,
    mapped: bool,
    input: Option<IntRect>,
    /// Whether the last frame was shaped for a screen without a compositor.
    shaped: bool,
}

impl Surface {
    pub fn new(
        backend: &mut Backend,
        window: &Window,
        owner: &Window,
        _kind: PopupKind,
    ) -> Option<Self> {
        let conn = Rc::clone(&backend.conn);
        let id = native_id(window)?;
        let depth = conn.get_geometry(id).ok()?.reply().ok()?.depth;
        let gc = conn.generate_id().ok()?;
        conn.create_gc(gc, id, &Default::default()).ok()?;
        // Compositors and screen readers group a menu with its window.
        conn.change_property32(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_TRANSIENT_FOR,
            AtomEnum::WINDOW,
            &[native_id(owner)?],
        )
        .ok()?;
        Some(Self {
            conn,
            window: id,
            depth,
            gc,
            pixmap: None,
            mapped: false,
            input: None,
            shaped: false,
        })
    }

    pub fn present(&mut self, backend: &mut Backend, window: &Window, frame: Frame<'_>) -> bool {
        let translucent = self.depth == 32 && backend.composited();
        self.try_present(window, translucent, frame).is_some()
    }

    fn try_present(&mut self, window: &Window, translucent: bool, frame: Frame<'_>) -> Option<()> {
        let conn = Rc::clone(&self.conn);
        let Frame {
            pixels,
            width,
            height,
            at,
            input,
            content,
            damage,
        } = frame;
        let resized = !matches!(self.pixmap, Some((_, w, h)) if (w, h) == (width, height));
        if resized {
            if let Some((old, ..)) = self.pixmap.take() {
                conn.free_pixmap(old).ok()?;
            }
            let pixmap = conn.generate_id().ok()?;
            conn.create_pixmap(
                self.depth,
                pixmap,
                self.window,
                u16::try_from(width).ok()?,
                u16::try_from(height).ok()?,
            )
            .ok()?;
            self.pixmap = Some((pixmap, width, height));
        }
        let pixmap = self.pixmap?.0;
        let whole = IntRect::new(0, 0, width as i32, height as i32);
        let mut changed: Vec<IntRect> = match damage {
            _ if resized || translucent == self.shaped => vec![whole],
            Damage::None => Vec::new(),
            Damage::Full => vec![whole],
            Damage::Rects(rects) => rects.iter().filter_map(|r| r.intersect(whole)).collect(),
        };
        // What the server gets, if it is not the pixels as they are. A filled
        // corner depends on pixels beside it, so it all goes up again.
        let solid =
            (!translucent && !changed.is_empty()).then(|| solid(pixels, width, height, content));
        if solid.is_some() {
            changed = vec![whole];
        }
        let source = solid.as_ref().map_or(pixels, |(image, _)| image);
        // Each rectangle goes up in bands that fit into one request.
        let limit = conn.maximum_request_bytes().saturating_sub(64);
        for area in &changed {
            let row = area.width as usize * 4;
            let band = (limit / row.max(1)).max(1);
            let mut bytes = Vec::with_capacity(row * band.min(area.height as usize));
            let mut top = area.y;
            while top < area.bottom() {
                let rows = (area.bottom() - top).min(band as i32);
                bytes.clear();
                for y in top..top + rows {
                    let start = y as usize * width as usize + area.x as usize;
                    for &pixel in &source[start..start + area.width as usize] {
                        bytes.extend_from_slice(&pixel.to_le_bytes());
                    }
                }
                conn.put_image(
                    ImageFormat::Z_PIXMAP,
                    pixmap,
                    self.gc,
                    area.width as u16,
                    rows as u16,
                    area.x as i16,
                    top as i16,
                    0,
                    self.depth,
                    &bytes,
                )
                .ok()?;
                top += rows;
            }
        }
        // Setting it again is what makes the server read the new pixels.
        conn.change_window_attributes(
            self.window,
            &ChangeWindowAttributesAux::new().background_pixmap(pixmap),
        )
        .ok()?;
        conn.configure_window(
            self.window,
            &ConfigureWindowAux::new()
                .x(at.0)
                .y(at.1)
                .width(width)
                .height(height),
        )
        .ok()?;
        if !changed.is_empty() {
            if let Some((_, outline)) = &solid {
                self.shape(shape::SK::BOUNDING, outline)?;
            } else if self.shaped {
                self.conn
                    .shape_mask(
                        shape::SO::SET,
                        shape::SK::BOUNDING,
                        self.window,
                        0,
                        0,
                        x11rb::NONE,
                    )
                    .ok()?;
            }
            self.shaped = !translucent;
        }
        if self.input != Some(input) {
            let rects: Vec<Rectangle> = (!input.is_empty())
                .then(|| rectangle(input))
                .into_iter()
                .collect();
            self.shape(shape::SK::INPUT, &rects)?;
            self.input = Some(input);
        }
        if self.mapped {
            for area in &changed {
                conn.clear_area(
                    false,
                    self.window,
                    area.x as i16,
                    area.y as i16,
                    area.width as u16,
                    area.height as u16,
                )
                .ok()?;
            }
        }
        if self.mapped {
            conn.flush().ok()?;
        } else {
            // winit maps it on its own connection: the server has to have the
            // background first. winit must do it, or it unmaps a window it
            // did not show itself.
            conn.get_input_focus().ok()?.reply().ok()?;
            window.set_visible(true);
            self.mapped = true;
        }
        Some(())
    }

    fn shape(&self, kind: shape::SK, rects: &[Rectangle]) -> Option<()> {
        self.conn
            .shape_rectangles(
                shape::SO::SET,
                kind,
                ClipOrdering::UNSORTED,
                self.window,
                0,
                0,
                rects,
            )
            .ok()?;
        Some(())
    }

    pub fn raise(&mut self, _backend: &mut Backend) {
        let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        if self.conn.configure_window(self.window, &above).is_ok() {
            let _ = self.conn.flush();
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // Off the screen at once; winit destroys the window a little later.
        let _ = self.conn.unmap_window(self.window);
        if let Some((pixmap, ..)) = self.pixmap {
            let _ = self.conn.free_pixmap(pixmap);
        }
        let _ = self.conn.free_gc(self.gc);
        let _ = self.conn.flush();
    }
}

fn rectangle(r: IntRect) -> Rectangle {
    Rectangle {
        x: r.x as i16,
        y: r.y as i16,
        width: r.width as u16,
        height: r.height as u16,
    }
}

/// Without a compositor a pixel is either there or not. One that is mostly
/// there takes its own color, the rest is cut off by the shape.
fn opaque(pixel: u32) -> u32 {
    let [b, g, r, a] = pixel.to_le_bytes();
    if a < 128 {
        return 0;
    }
    let straight = |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
    u32::from_le_bytes([straight(b), straight(g), straight(r), 255])
}

/// The image and outline of a popup where there is no translucency. A shadow
/// cannot be shown, so only `content` is. Corners cannot be smoothed against a
/// desktop nothing blends with, so content that is a box but for its corners is
/// shown square, the corners in the color of its edge. Anything else keeps its
/// own outline.
fn solid(pixels: &[u32], width: u32, height: u32, content: IntRect) -> (Vec<u32>, Vec<Rectangle>) {
    let row = width as usize;
    let whole = IntRect::new(0, 0, width as i32, height as i32);
    let content = content.intersect(whole).unwrap_or(whole);
    let line = |y: i32| {
        let start = y as usize * row + content.x as usize;
        start..start + content.width as usize
    };
    // The shadow shows behind rounded corners too, and may be more than half
    // opaque. The middle row holds only the panel: what is much fainter than
    // most of it is not the panel.
    let mut alphas = [0_u32; 256];
    for &pixel in &pixels[line(content.y + content.height / 2)] {
        alphas[(pixel >> 24) as usize] += 1;
    }
    let usual = (0..256).rev().max_by_key(|&a| alphas[a]).unwrap_or(255);
    let least = (usual as u32).saturating_sub(10).max(128);
    let mut image = vec![0; pixels.len()];
    for y in content.y..content.bottom() {
        let span = line(y);
        for (out, &pixel) in image[span.clone()].iter_mut().zip(&pixels[span]) {
            if pixel >> 24 >= least {
                *out = opaque(pixel);
            }
        }
    }
    let (mut left, mut right, mut top, mut bottom) = (row, 0, usize::MAX, 0);
    let mut covered_pixels = 0;
    for (y, line) in image.chunks_exact(row).enumerate() {
        for (x, _) in line.iter().enumerate().filter(|(_, p)| **p != 0) {
            (left, right) = (left.min(x), right.max(x + 1));
            (top, bottom) = (top.min(y), bottom.max(y + 1));
            covered_pixels += 1;
        }
    }
    let area = right.saturating_sub(left) * bottom.saturating_sub(top);
    if area == 0 || covered_pixels * 100 < area * 97 {
        let outline = covered(&image, width, height);
        return (image, outline);
    }
    for line in image[top * row..bottom * row].chunks_exact_mut(row) {
        let line = &mut line[left..right];
        let first = line.iter().position(|&p| p != 0);
        let last = line.iter().rposition(|&p| p != 0);
        if let (Some(first), Some(last)) = (first, last) {
            let (start, end) = (line[first], line[last]);
            line[..first].fill(start);
            line[last + 1..].fill(end);
        }
    }
    let outline = rectangle(IntRect::new(
        left as i32,
        top as i32,
        (right - left) as i32,
        (bottom - top) as i32,
    ));
    (image, vec![outline])
}

/// The rectangles of the pixels that are at least half opaque: equal rows are
/// joined, so a rounded panel takes a few dozen.
fn covered(pixels: &[u32], width: u32, height: u32) -> Vec<Rectangle> {
    let mut done = Vec::new();
    let mut open: Vec<Rectangle> = Vec::new();
    let mut runs = Vec::new();
    for (y, row) in pixels
        .chunks_exact(width as usize)
        .take(height as usize)
        .enumerate()
    {
        runs.clear();
        let mut x = 0;
        while x < row.len() {
            let solid = |p: &u32| p >> 24 >= 128;
            let Some(from) = row[x..].iter().position(solid).map(|i| x + i) else {
                break;
            };
            let to = row[from..]
                .iter()
                .position(|p| !solid(p))
                .map_or(row.len(), |i| from + i);
            runs.push((from as i16, (to - from) as u16));
            x = to;
        }
        let same = runs.len() == open.len()
            && runs
                .iter()
                .zip(&open)
                .all(|(&(x, w), r)| (r.x, r.width) == (x, w));
        if same {
            for r in &mut open {
                r.height += 1;
            }
        } else {
            done.append(&mut open);
            open.extend(runs.iter().map(|&(x, width)| Rectangle {
                x,
                y: y as i16,
                width,
                height: 1,
            }));
        }
    }
    done.append(&mut open);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: u32 = 0xFFFF_FFFF;
    const EDGE: u32 = 0xFF80_8080;

    /// A box with a one pixel edge and rounded corners, in a margin.
    fn panel(width: u32, height: u32, radius: f32) -> Vec<u32> {
        (0..height * width)
            .map(|i| {
                let (x, y) = (i % width, i / width);
                let inside = |inset: u32, radius: f32| {
                    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                    let (l, t) = (2.0 + inset as f32, 2.0 + inset as f32);
                    let (r, b) = (width as f32 - l, height as f32 - t);
                    let dx = x - x.clamp(l + radius, r - radius);
                    let dy = y - y.clamp(t + radius, b - radius);
                    x > l && x < r && y > t && y < b && dx * dx + dy * dy <= radius * radius
                };
                match (inside(1, radius - 1.0), inside(0, radius)) {
                    (true, _) => PANEL,
                    (false, true) => EDGE,
                    // A shadow, dark enough to pass for content.
                    (false, false) => 0xC000_0000,
                }
            })
            .collect()
    }

    fn inside(width: u32, height: u32) -> IntRect {
        IntRect::new(2, 2, width as i32 - 4, height as i32 - 4)
    }

    #[test]
    fn a_rounded_panel_is_shown_square_and_without_its_shadow() {
        let (image, outline) = solid(&panel(60, 40, 8.0), 60, 40, inside(60, 40));
        assert_eq!(outline.len(), 1);
        let r = outline[0];
        assert_eq!((r.x, r.y, r.width, r.height), (2, 2, 56, 36));
        let at = |x: usize, y: usize| image[y * 60 + x];
        for (x, y) in [(2, 2), (57, 2), (2, 37), (57, 37)] {
            assert_eq!(at(x, y), EDGE, "corner {x} {y}");
        }
        assert_eq!(at(30, 20), PANEL);
        assert_eq!(at(0, 0), 0, "the shadow stays outside");
    }

    #[test]
    fn a_translucent_panel_is_not_taken_for_its_shadow() {
        let faint = |p: u32| match p >> 24 {
            0xFF => 0xE0E0_E0E0,
            _ => p,
        };
        let pixels: Vec<u32> = panel(60, 40, 8.0).into_iter().map(faint).collect();
        let (_, outline) = solid(&pixels, 60, 40, inside(60, 40));
        let r = outline[0];
        assert_eq!((outline.len(), r.width, r.height), (1, 56, 36));
    }

    #[test]
    fn another_shape_keeps_its_outline() {
        // A circle is far from filling its box.
        let (image, outline) = solid(&panel(60, 60, 28.0), 60, 60, inside(60, 60));
        assert!(outline.len() > 4, "{outline:?}");
        assert_eq!(image[2 * 60 + 2], 0);
    }
}
