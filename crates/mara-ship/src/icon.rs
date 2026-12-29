//! Icon rasterization from SVG or PNG into Windows `.ico` and Linux hicolor PNGs.

use resvg::tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use resvg::usvg;
use std::fs;
use std::path::Path;

/// Standard sizes packed into generated Windows `.ico` files.
pub const ICO_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256];

/// Standard sizes emitted into Linux `hicolor/<n>x<n>/apps/`.
pub const LINUX_ICON_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256, 512];

/// Decoded source icon ready to render at arbitrary square sizes.
#[derive(Clone)]
pub enum IconSource {
    Svg {
        data: Vec<u8>,
        tree: Box<usvg::Tree>,
    },
    Png(Pixmap),
}

impl std::fmt::Debug for IconSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Svg { data, .. } => f.debug_struct("Svg").field("bytes", &data.len()).finish(),
            Self::Png(pm) => f
                .debug_struct("Png")
                .field("width", &pm.width())
                .field("height", &pm.height())
                .finish(),
        }
    }
}

impl IconSource {
    /// Loads an `.svg` or `.png` icon from disk (sniffing content rather than trusting extension alone).
    pub fn load(path: &Path) -> Result<Self, String> {
        let data =
            fs::read(path).map_err(|e| format!("failed to read icon {}: {e}", path.display()))?;
        Self::from_bytes(&data)
    }

    /// Parses SVG or PNG bytes into an [`IconSource`].
    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
            let pm = decode_png_to_pixmap(data)?;
            return Ok(Self::Png(pm));
        }
        let opts = usvg::Options::default();
        let tree = usvg::Tree::from_data(data, &opts)
            .map_err(|e| format!("failed to parse SVG icon: {e}"))?;
        Ok(Self::Svg {
            data: data.to_vec(),
            tree: Box::new(tree),
        })
    }

    /// Returns raw SVG bytes when the icon originated from SVG.
    pub fn svg_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Svg { data, .. } => Some(data),
            Self::Png(_) => None,
        }
    }

    /// Renders a crisp `size x size` straight-alpha RGBA8 buffer.
    pub fn render_rgba(&self, size: u32) -> Result<Vec<u8>, String> {
        let pm = self.render_pixmap(size)?;
        // tiny-skia stores premultiplied RGBA8; unpremultiply for PNG / WindowIcon.
        let src = pm.data();
        let mut out = vec![0u8; src.len()];
        for (dst_px, src_px) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(src.as_chunks::<4>().0.iter())
        {
            let a = src_px[3];
            if a == 0 {
                continue;
            }
            if a == 255 {
                dst_px.copy_from_slice(src_px);
            } else {
                let af = a as f32 / 255.0;
                dst_px[0] = ((src_px[0] as f32 / af).round().clamp(0.0, 255.0)) as u8;
                dst_px[1] = ((src_px[1] as f32 / af).round().clamp(0.0, 255.0)) as u8;
                dst_px[2] = ((src_px[2] as f32 / af).round().clamp(0.0, 255.0)) as u8;
                dst_px[3] = a;
            }
        }
        Ok(out)
    }

    /// Renders a `size x size` PNG byte vector.
    pub fn render_png(&self, size: u32) -> Result<Vec<u8>, String> {
        let rgba = self.render_rgba(size)?;
        encode_png(&rgba, size, size)
    }

    fn render_pixmap(&self, size: u32) -> Result<Pixmap, String> {
        if size == 0 {
            return Err("icon size must be positive".into());
        }
        let mut out = Pixmap::new(size, size).ok_or("failed to allocate icon pixmap")?;
        match self {
            Self::Svg { tree, .. } => {
                let svg_size = tree.size();
                let sx = size as f32 / svg_size.width().max(1.0);
                let sy = size as f32 / svg_size.height().max(1.0);
                let scale = sx.min(sy);
                let tx = (size as f32 - svg_size.width() * scale) * 0.5;
                let ty = (size as f32 - svg_size.height() * scale) * 0.5;
                let xf = Transform::from_scale(scale, scale).post_translate(tx, ty);
                resvg::render(tree, xf, &mut out.as_mut());
            }
            Self::Png(src) => {
                let sx = size as f32 / src.width().max(1) as f32;
                let sy = size as f32 / src.height().max(1) as f32;
                let scale = sx.min(sy);
                let tx = (size as f32 - src.width() as f32 * scale) * 0.5;
                let ty = (size as f32 - src.height() as f32 * scale) * 0.5;
                let paint = PixmapPaint {
                    quality: FilterQuality::Bicubic,
                    ..PixmapPaint::default()
                };
                out.draw_pixmap(
                    0,
                    0,
                    src.as_ref(),
                    &paint,
                    Transform::from_scale(scale, scale).post_translate(tx, ty),
                    None,
                );
            }
        }
        Ok(out)
    }
}

/// A single PNG frame inside a Windows `.ico` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IcoFrame {
    pub size: u32,
    pub png: Vec<u8>,
}

/// Encodes `sizes` from `source` into a Windows `.ico` file (PNG-compressed frames).
pub fn build_ico(source: &IconSource, sizes: &[u32]) -> Result<(Vec<u8>, Vec<IcoFrame>), String> {
    if sizes.is_empty() {
        return Err("ico requires at least one size".into());
    }
    let mut frames = Vec::with_capacity(sizes.len());
    for &size in sizes {
        let png = source.render_png(size)?;
        frames.push(IcoFrame { size, png });
    }
    let ico = encode_ico(&frames)?;
    Ok((ico, frames))
}

/// Encodes pre-rendered PNG frames into a Windows `.ico` byte stream.
pub fn encode_ico(frames: &[IcoFrame]) -> Result<Vec<u8>, String> {
    if frames.len() > u16::MAX as usize {
        return Err("too many icon frames".into());
    }
    let mut out = Vec::new();
    // ICONDIR header
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = 1 (icon)
    out.extend_from_slice(&(frames.len() as u16).to_le_bytes());

    let mut offset = 6 + frames.len() * 16;
    for frame in frames {
        let dim = if frame.size >= 256 {
            0u8
        } else {
            frame.size as u8
        };
        out.push(dim); // bWidth
        out.push(dim); // bHeight
        out.push(0); // bColorCount
        out.push(0); // bReserved
        out.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        out.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        out.extend_from_slice(&(frame.png.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += frame.png.len();
    }
    for frame in frames {
        out.extend_from_slice(&frame.png);
    }
    Ok(out)
}

/// Parses a Windows `.ico` byte stream back into its directory frames.
pub fn parse_ico(bytes: &[u8]) -> Result<Vec<IcoFrame>, String> {
    if bytes.len() < 6 {
        return Err("ico too short".into());
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let kind = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if reserved != 0 || kind != 1 {
        return Err(format!(
            "invalid ico header: reserved={reserved}, kind={kind}"
        ));
    }
    if bytes.len() < 6 + count * 16 {
        return Err("ico directory truncated".into());
    }
    let mut frames = Vec::with_capacity(count);
    for i in 0..count {
        let base = 6 + i * 16;
        let w = if bytes[base] == 0 {
            256
        } else {
            bytes[base] as u32
        };
        let len = u32::from_le_bytes([
            bytes[base + 8],
            bytes[base + 9],
            bytes[base + 10],
            bytes[base + 11],
        ]) as usize;
        let off = u32::from_le_bytes([
            bytes[base + 12],
            bytes[base + 13],
            bytes[base + 14],
            bytes[base + 15],
        ]) as usize;
        if off + len > bytes.len() {
            return Err("ico frame out of bounds".into());
        }
        frames.push(IcoFrame {
            size: w,
            png: bytes[off..off + len].to_vec(),
        });
    }
    Ok(frames)
}

/// Builds a `GRPICONDIR` (`RT_GROUP_ICON`) payload referencing `RT_ICON` resource IDs `1..=N`.
pub fn encode_group_icon(frames: &[IcoFrame]) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + frames.len() * 14);
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    out.extend_from_slice(&(frames.len() as u16).to_le_bytes());
    for (i, frame) in frames.iter().enumerate() {
        let dim = if frame.size >= 256 {
            0u8
        } else {
            frame.size as u8
        };
        out.push(dim);
        out.push(dim);
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(frame.png.len() as u32).to_le_bytes());
        out.extend_from_slice(&((i + 1) as u16).to_le_bytes()); // nID
    }
    out
}

/// Writes Linux hicolor PNG icons (and `scalable` SVG when source is SVG) under `icons_root`.
pub fn write_linux_icons(
    source: &IconSource,
    icons_root: &Path,
    app_id: &str,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut generated = Vec::new();
    for &size in LINUX_ICON_SIZES {
        let rel = format!("hicolor/{size}x{size}/apps/{app_id}.png");
        let bytes = source.render_png(size)?;
        let full = icons_root.join(&rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&full, &bytes).map_err(|e| e.to_string())?;
        generated.push((rel, bytes));
    }
    if let Some(svg) = source.svg_bytes() {
        let rel = format!("hicolor/scalable/apps/{app_id}.svg");
        let full = icons_root.join(&rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&full, svg).map_err(|e| e.to_string())?;
        generated.push((rel, svg.to_vec()));
    }
    Ok(generated)
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("png header error: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("png write error: {e}"))?;
    }
    Ok(out)
}

fn decode_png_to_pixmap(data: &[u8]) -> Result<Pixmap, String> {
    let decoder = png::Decoder::new(std::io::Cursor::new(data));
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("png decode error: {e}"))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or("png buffer size overflow")?;
    let mut buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("png frame error: {e}"))?;
    let bytes = &buf[..info.buffer_size()];
    let mut pm = Pixmap::new(info.width, info.height).ok_or("invalid png dimensions")?;
    let dst = pm.data_mut();
    for (i, out_px) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (r, g, b, a) = match info.color_type {
            png::ColorType::Rgba => (
                bytes[i * 4],
                bytes[i * 4 + 1],
                bytes[i * 4 + 2],
                bytes[i * 4 + 3],
            ),
            png::ColorType::Rgb => (bytes[i * 3], bytes[i * 3 + 1], bytes[i * 3 + 2], 255),
            png::ColorType::GrayscaleAlpha => {
                (bytes[i * 2], bytes[i * 2], bytes[i * 2], bytes[i * 2 + 1])
            }
            png::ColorType::Grayscale => (bytes[i], bytes[i], bytes[i], 255),
            png::ColorType::Indexed => {
                return Err("indexed PNG icons are not supported; convert to RGBA".into());
            }
        };
        let af = a as f32 / 255.0;
        out_px[0] = (r as f32 * af).round() as u8;
        out_px[1] = (g as f32 * af).round() as u8;
        out_px[2] = (b as f32 * af).round() as u8;
        out_px[3] = a;
    }
    Ok(pm)
}
