//! Outgoing OS drag-and-drop (files, text, image, optional preview bitmap).
//!
//! Backends:
//! - Linux X11: XDND v5 source via `x11rb` (plus override-redirect preview window).
//! - Linux Wayland: `winit 0.30.13` only exposes `xdg_toplevel()`, not `wl_seat`,
//!   `wl_data_device_manager`, or the button-press serial required by
//!   `wl_data_device.start_drag`, so external Wayland drags cancel cleanly.
//! - Windows: OLE `DoDragDrop` with `IDataObject`, `IDropSource`, and
//!   `IDragSourceHelper`.

#[cfg(any(windows, test))]
mod decode;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(crate) mod win32_target;
#[cfg(target_os = "linux")]
mod x11;

use crate::options::WindowId;
use mara_types::{ClipboardImage, DragData, DragRequest, DragResult, IntRect, Point};
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use winit::window::Window;

/// Native bounds of one open Mara window, used to route Mara-to-Mara drops.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) struct LocalWindow {
    pub id: WindowId,
    pub origin: (i32, i32),
    pub size: (u32, u32),
    pub scale: f64,
    /// Its popup windows. A drop on one is a drop on this window.
    pub popups: Vec<LocalPopup>,
}

/// One popup window of a [`LocalWindow`].
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub(crate) struct LocalPopup {
    /// The window system's id, for passing through the popup's margins.
    pub native: u32,
    /// Where it takes the pointer, on the screen in physical pixels.
    pub input: IntRect,
}

/// Outcome returned when `start_drag` finishes.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) enum DragOutcome {
    Done(DragResult),
    LocalDrop {
        target: WindowId,
        position: Point,
        data: DragData,
    },
}

/// Starts an outgoing drag from `window`. Blocks until the user drops or cancels.
pub(crate) fn start_drag(
    window: &Window,
    request: &DragRequest,
    own_windows: &[LocalWindow],
) -> DragOutcome {
    #[cfg(target_os = "linux")]
    {
        x11::start_drag(window, request, own_windows)
    }
    #[cfg(windows)]
    {
        let _ = own_windows;
        win32::start_drag(window, request)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (window, request, own_windows);
        DragOutcome::Done(DragResult::Cancelled)
    }
}

/// Formats file paths as RFC 2483 `text/uri-list` (`file://...` lines with `\r\n`).
#[cfg(target_os = "linux")]
pub(crate) fn encode_uri_list(paths: &[PathBuf]) -> Vec<u8> {
    let mut out = String::new();
    for path in paths {
        let abs = if path.is_absolute() {
            path.clone()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.clone())
        };
        let raw = abs.to_string_lossy().replace('\\', "/");
        out.push_str("file://");
        if !raw.starts_with('/') {
            out.push('/');
        }
        for b in raw.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// Encodes straight-alpha RGBA8 pixels as a PNG byte buffer.
pub(crate) fn encode_png(image: &ClipboardImage) -> Option<Vec<u8>> {
    if !image.has_valid_len() || image.width == 0 || image.height == 0 {
        return None;
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&image.rgba).ok()?;
    }
    Some(bytes)
}

/// Encodes straight-alpha RGBA8 pixels as a bottom-up 32-bit BGRA `CF_DIB`.
#[allow(dead_code)]
pub(crate) fn rgba_to_dib(image: &ClipboardImage) -> Option<Vec<u8>> {
    if !image.has_valid_len() || image.width == 0 || image.height == 0 {
        return None;
    }
    let (w, h) = (image.width as usize, image.height as usize);
    let pixel_bytes = w.checked_mul(h)?.checked_mul(4)?;
    let header_len = 40usize;
    let mut out = Vec::with_capacity(header_len + pixel_bytes);
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(image.width as i32).to_le_bytes());
    out.extend_from_slice(&(image.height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bpp
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for y in (0..h).rev() {
        let row = &image.rgba[y * w * 4..(y + 1) * w * 4];
        for px in row.as_chunks::<4>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    #[cfg(target_os = "linux")]
    fn encodes_uri_list_with_percent_escaping() {
        let paths = vec![
            PathBuf::from("/tmp/hello world.txt"),
            PathBuf::from("/tmp/a%b.png"),
        ];
        let text = String::from_utf8(encode_uri_list(&paths)).unwrap();
        assert_eq!(
            text,
            "file:///tmp/hello%20world.txt\r\nfile:///tmp/a%25b.png\r\n"
        );
    }

    #[test]
    fn encodes_valid_png_and_dib() {
        let img = ClipboardImage {
            width: 2,
            height: 2,
            rgba: Arc::from(vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128,
            ]),
        };
        let png = encode_png(&img).expect("png bytes");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let dib = rgba_to_dib(&img).expect("dib bytes");
        assert_eq!(dib.len(), 40 + 16);
        assert_eq!(&dib[0..4], &40u32.to_le_bytes());
        // Bottom row starts with blue pixel (BGRA: 255, 0, 0, 255).
        assert_eq!(&dib[40..44], &[255, 0, 0, 255]);
    }
}
