//! Rendered pixel buffers, PNG encoding/decoding, and snapshot comparison.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

/// First differing pixel `(x, y, actual_rgba, expected_rgba)`.
pub type PixelDiff = (u32, u32, [u8; 4], [u8; 4]);

/// A rendered frame in physical pixels (`0xAARRGGBB` premultiplied BGRA8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub(crate) data: Vec<u32>,
}

impl Pixels {
    /// Creates an empty pixel buffer.
    pub fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            data: Vec::new(),
        }
    }

    /// Creates a pixel buffer from raw packed `0xAARRGGBB` premultiplied BGRA8 data.
    pub fn from_raw(width: u32, height: u32, data: Vec<u32>) -> Self {
        assert_eq!(
            data.len(),
            width as usize * height as usize,
            "pixel buffer length {} does not match {width}x{height}",
            data.len()
        );
        Self {
            width,
            height,
            data,
        }
    }

    /// Crops this frame to `rect`, padding out-of-bounds pixels with transparent black.
    pub fn crop(&self, rect: mara_types::IntRect) -> Self {
        let w = rect.width.max(0) as u32;
        let h = rect.height.max(0) as u32;
        let mut data = vec![0u32; w as usize * h as usize];
        for y in 0..h {
            let sy = rect.y + y as i32;
            if sy < 0 || sy >= self.height as i32 {
                continue;
            }
            for x in 0..w {
                let sx = rect.x + x as i32;
                if sx < 0 || sx >= self.width as i32 {
                    continue;
                }
                data[(y * w + x) as usize] =
                    self.data[(sy as u32 * self.width + sx as u32) as usize];
            }
        }
        Self {
            width: w,
            height: h,
            data,
        }
    }

    /// Stacks `frames` horizontally separated by `gap` pixels filled with `bg`.
    pub fn stack_horizontal(frames: &[&Pixels], gap: u32, bg: mara_types::Color) -> Self {
        if frames.is_empty() {
            return Self::empty();
        }
        let max_h = frames.iter().map(|f| f.height).max().unwrap_or(0);
        let total_w = frames
            .iter()
            .map(|f| f.width)
            .fold(0u32, |acc, w| acc.saturating_add(w))
            .saturating_add(gap.saturating_mul(frames.len().saturating_sub(1) as u32));
        let fill = bg.to_premul_bgra8();
        let mut data = vec![fill; total_w as usize * max_h as usize];
        let mut x_off = 0u32;
        for frame in frames {
            for y in 0..frame.height {
                let dst_start = (y * total_w + x_off) as usize;
                let src_start = (y * frame.width) as usize;
                data[dst_start..dst_start + frame.width as usize]
                    .copy_from_slice(&frame.data[src_start..src_start + frame.width as usize]);
            }
            x_off = x_off.saturating_add(frame.width).saturating_add(gap);
        }
        Self {
            width: total_w,
            height: max_h,
            data,
        }
    }

    /// Unpacks pixels into tightly packed RGBA8 bytes (`width * height * 4`).
    pub fn to_rgba_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.data.len() * 4);
        for &pixel in &self.data {
            bytes.extend_from_slice(&unpack_rgba(pixel));
        }
        bytes
    }

    /// Compares two pixel buffers with per-channel `tolerance`.
    /// Returns `(mismatched_pixels, max_channel_delta, first_diff)`.
    pub fn compare_buffers(
        a: &Pixels,
        b: &Pixels,
        tolerance: u8,
    ) -> (usize, u8, Option<PixelDiff>) {
        let cmp = compare_pixels(a, b, tolerance);
        (cmp.mismatched, cmp.max_delta, cmp.first_diff)
    }

    /// Mutable access to raw packed pixels in `0xAARRGGBB` premultiplied order.
    pub fn raw_mut(&mut self) -> &mut [u32] {
        &mut self.data
    }

    /// Raw packed pixels in `0xAARRGGBB` premultiplied order.
    pub fn raw(&self) -> &[u32] {
        &self.data
    }

    /// `[r, g, b, a]` bytes at physical `(x, y)`, the color multiplied by the alpha.
    pub fn rgba_at(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(
            x < self.width && y < self.height,
            "pixel ({x}, {y}) is outside {}x{}",
            self.width,
            self.height
        );
        unpack_rgba(self.data[(y * self.width + x) as usize])
    }

    /// `[r, g, b]` bytes at physical `(x, y)`.
    pub fn rgb_at(&self, x: u32, y: u32) -> [u8; 3] {
        let [r, g, b, _] = self.rgba_at(x, y);
        [r, g, b]
    }

    /// Writes this frame as an RGBA PNG file.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        save_rgba_png(path, self.width, self.height, &self.data)
    }
}

pub fn unpack_rgba(pixel: u32) -> [u8; 4] {
    let [b, g, r, a] = pixel.to_le_bytes();
    [r, g, b, a]
}

fn pack_bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    u32::from_le_bytes([b, g, r, a])
}

pub(crate) fn save_rgba_png(
    path: &Path,
    width: u32,
    height: u32,
    data: &[u32],
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    let file =
        File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut bytes = Vec::with_capacity(data.len() * 4);
    for &pixel in data {
        bytes.extend_from_slice(&unpack_rgba(pixel));
    }
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("failed to write PNG header {}: {e}", path.display()))?;
    writer
        .write_image_data(&bytes)
        .map_err(|e| format!("failed to write PNG data {}: {e}", path.display()))
}

pub(crate) fn load_png(path: &Path) -> Result<Pixels, String> {
    let file = File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("failed to read PNG header {}: {e}", path.display()))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| format!("PNG output size overflow for {}", path.display()))?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("failed to decode PNG {}: {e}", path.display()))?;
    let count = info.width as usize * info.height as usize;
    let src = &buf[..info.buffer_size()];
    let mut data = Vec::with_capacity(count);
    match info.color_type {
        png::ColorType::Rgba => {
            for &[r, g, b, a] in src.as_chunks::<4>().0 {
                data.push(pack_bgra(r, g, b, a));
            }
        }
        png::ColorType::Rgb => {
            for &[r, g, b] in src.as_chunks::<3>().0 {
                data.push(pack_bgra(r, g, b, 255));
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for &[g, a] in src.as_chunks::<2>().0 {
                data.push(pack_bgra(g, g, g, a));
            }
        }
        png::ColorType::Grayscale => {
            for &g in src {
                data.push(pack_bgra(g, g, g, 255));
            }
        }
        other => {
            return Err(format!(
                "unsupported PNG color type {other:?} in {}",
                path.display()
            ));
        }
    }
    Ok(Pixels {
        width: info.width,
        height: info.height,
        data,
    })
}

pub(crate) struct CompareResult {
    pub mismatched: usize,
    pub max_delta: u8,
    pub first_diff: Option<(u32, u32, [u8; 4], [u8; 4])>,
    pub diff_image: Pixels,
}

pub(crate) fn compare_pixels(actual: &Pixels, expected: &Pixels, tolerance: u8) -> CompareResult {
    let width = actual.width.max(expected.width);
    let height = actual.height.max(expected.height);
    let mut diff_data = Vec::with_capacity(width as usize * height as usize);
    let mut mismatched = 0usize;
    let mut max_delta = 0u8;
    let mut first_diff = None;

    for y in 0..height {
        for x in 0..width {
            let a = (x < actual.width && y < actual.height).then(|| actual.rgba_at(x, y));
            let e = (x < expected.width && y < expected.height).then(|| expected.rgba_at(x, y));
            match (a, e) {
                (Some(ap), Some(ep)) => {
                    let delta = (0..4).map(|i| ap[i].abs_diff(ep[i])).max().unwrap_or(0);
                    if delta > max_delta {
                        max_delta = delta;
                    }
                    if delta > tolerance {
                        mismatched += 1;
                        if first_diff.is_none() {
                            first_diff = Some((x, y, ap, ep));
                        }
                        let strength = delta.saturating_mul(4).max(160);
                        diff_data.push(pack_bgra(strength, 0, strength, 255));
                    } else {
                        // Dim matching pixels so differences stand out.
                        let luma =
                            ((u16::from(ap[0]) + u16::from(ap[1]) + u16::from(ap[2])) / 9) as u8;
                        let bg = luma.saturating_add(24);
                        diff_data.push(pack_bgra(bg, bg, bg, 255));
                    }
                }
                (Some(ap), None) => {
                    mismatched += 1;
                    max_delta = 255;
                    if first_diff.is_none() {
                        first_diff = Some((x, y, ap, [0, 0, 0, 0]));
                    }
                    diff_data.push(pack_bgra(255, 64, 0, 255));
                }
                (None, Some(ep)) => {
                    mismatched += 1;
                    max_delta = 255;
                    if first_diff.is_none() {
                        first_diff = Some((x, y, [0, 0, 0, 0], ep));
                    }
                    diff_data.push(pack_bgra(0, 128, 255, 255));
                }
                (None, None) => diff_data.push(pack_bgra(0, 0, 0, 255)),
            }
        }
    }

    CompareResult {
        mismatched,
        max_delta,
        first_diff,
        diff_image: Pixels {
            width,
            height,
            data: diff_data,
        },
    }
}

pub(crate) fn default_snapshot_dir() -> PathBuf {
    match std::env::var_os("CARGO_MANIFEST_DIR") {
        Some(dir) => PathBuf::from(dir).join("tests").join("snapshots"),
        None => PathBuf::from("tests").join("snapshots"),
    }
}

pub(crate) fn snapshot_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.png"))
}

pub(crate) fn check_snapshot(dir: &Path, name: &str, actual: &Pixels, tolerance: u8) {
    let update = std::env::var("MARA_UPDATE_SNAPSHOTS").as_deref() == Ok("1");
    check_snapshot_mode(dir, name, actual, tolerance, update);
}

fn check_snapshot_mode(dir: &Path, name: &str, actual: &Pixels, tolerance: u8, update: bool) {
    let expected_path = snapshot_path(dir, name);
    let actual_path = dir.join(format!("{name}.actual.png"));
    let diff_path = dir.join(format!("{name}.diff.png"));

    if update {
        actual
            .save(&expected_path)
            .unwrap_or_else(|e| panic!("snapshot {name:?} update failed: {e}"));
        let _ = std::fs::remove_file(&actual_path);
        let _ = std::fs::remove_file(&diff_path);
        return;
    }

    if !expected_path.exists() {
        let _ = actual.save(&actual_path);
        panic!(
            "missing snapshot {name:?} at {}.\nWrote actual image to {}.\n\
             Run with MARA_UPDATE_SNAPSHOTS=1 to create it.",
            expected_path.display(),
            actual_path.display()
        );
    }

    let expected = load_png(&expected_path)
        .unwrap_or_else(|e| panic!("snapshot {name:?} failed to load: {e}"));
    let cmp = compare_pixels(actual, &expected, tolerance);
    let size_mismatch = (actual.width, actual.height) != (expected.width, expected.height);
    if size_mismatch || cmp.mismatched > 0 {
        let _ = actual.save(&actual_path);
        let _ = cmp.diff_image.save(&diff_path);
        let detail = cmp
            .first_diff
            .map(|(x, y, a, e)| format!(" First diff at ({x}, {y}): actual={a:?}, expected={e:?}."))
            .unwrap_or_default();
        panic!(
            "snapshot {name:?} mismatch: actual {}x{} vs expected {}x{}, \
             {} mismatched pixels (max delta {}, tolerance {}).{detail}\n\
             expected: {}\nactual:   {}\ndiff:     {}\n\
             Run with MARA_UPDATE_SNAPSHOTS=1 to update.",
            actual.width,
            actual.height,
            expected.width,
            expected.height,
            cmp.mismatched,
            cmp.max_delta,
            tolerance,
            expected_path.display(),
            actual_path.display(),
            diff_path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mismatch_and_update_modes_write_expected_files() {
        let dir =
            std::env::temp_dir().join(format!("mara-testing-snap-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let red = Pixels {
            width: 8,
            height: 6,
            data: vec![pack_bgra(255, 0, 0, 255); 48],
        };
        let blue = Pixels {
            width: 8,
            height: 6,
            data: vec![pack_bgra(0, 0, 255, 255); 48],
        };
        let almost_red = Pixels {
            width: 8,
            height: 6,
            data: vec![pack_bgra(253, 1, 0, 255); 48],
        };

        // Create reference via update=true.
        check_snapshot_mode(&dir, "box", &red, 2, true);
        assert!(dir.join("box.png").exists());

        // Exact and within-tolerance frames pass.
        check_snapshot_mode(&dir, "box", &red, 2, false);
        check_snapshot_mode(&dir, "box", &almost_red, 2, false);

        // Outside tolerance fails and writes actual + diff.
        let err = std::panic::catch_unwind(|| {
            check_snapshot_mode(&dir, "box", &blue, 2, false);
        })
        .expect_err("expected mismatch panic");
        let msg = err
            .downcast_ref::<String>()
            .map(String::as_str)
            .unwrap_or("");
        assert!(msg.contains("snapshot \"box\" mismatch"), "got:\n{msg}");
        assert!(dir.join("box.actual.png").exists());
        assert!(dir.join("box.diff.png").exists());

        // Update clears stale actual and diff files.
        check_snapshot_mode(&dir, "box", &blue, 2, true);
        assert!(!dir.join("box.actual.png").exists());
        assert!(!dir.join("box.diff.png").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
