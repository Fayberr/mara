use probe_common::json::JsonObj;
use probe_common::{ProbeArgs, metrics};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

const SIZES: [f32; 5] = [12.0, 13.0, 14.0, 16.0, 24.0];
const SAMPLE_TEXT: &str = "Mara renders crisp, balanced text across every platform. The quick brown fox jumps over the lazy dog 0123456789!";

#[derive(Debug, Clone, Copy)]
struct Theme {
    name: &'static str,
    fg: [u8; 3],
    bg: [u8; 3],
}

const THEMES: [Theme; 2] = [
    Theme {
        name: "black_on_white",
        fg: [0x00, 0x00, 0x00],
        bg: [0xff, 0xff, 0xff],
    },
    Theme {
        name: "white_on_dark",
        fg: [0xff, 0xff, 0xff],
        bg: [0x1e, 0x1e, 0x22],
    },
];

struct Canvas {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

impl Canvas {
    fn new(width: usize, height: usize, bg: [u8; 3]) -> Self {
        let mut rgb = Vec::with_capacity(width * height * 3);
        for _ in 0..(width * height) {
            rgb.extend_from_slice(&bg);
        }
        Self { width, height, rgb }
    }

    fn blend_gray(&mut self, x: i32, y: i32, cov: u8, fg: [u8; 3]) {
        if x < 0 || y < 0 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        if ux >= self.width || uy >= self.height || cov == 0 {
            return;
        }
        let a = cov as f32 / 255.0;
        let idx = (uy * self.width + ux) * 3;
        for c in 0..3 {
            let dst = self.rgb[idx + c] as f32;
            let src = fg[c] as f32;
            self.rgb[idx + c] = (src * a + dst * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        }
    }

    fn blend_lcd(&mut self, x: i32, y: i32, cov: [u8; 3], fg: [u8; 3]) {
        if x < 0 || y < 0 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        if ux >= self.width || uy >= self.height {
            return;
        }
        let idx = (uy * self.width + ux) * 3;
        for c in 0..3 {
            let a = cov[c] as f32 / 255.0;
            if a <= 0.0 {
                continue;
            }
            let dst = self.rgb[idx + c] as f32;
            let src = fg[c] as f32;
            self.rgb[idx + c] = (src * a + dst * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        }
    }

    fn save_png(&self, path: &Path) -> Result<(), String> {
        let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
        let writer = BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut png_writer = encoder
            .write_header()
            .map_err(|e| format!("png header {}: {e}", path.display()))?;
        png_writer
            .write_image_data(&self.rgb)
            .map_err(|e| format!("png write {}: {e}", path.display()))
    }
}

fn find_default_font(explicit: Option<&str>) -> Result<String, String> {
    if let Some(p) = explicit {
        return Ok(p.to_string());
    }
    #[cfg(target_os = "linux")]
    let candidates = [
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
    ];
    #[cfg(windows)]
    let candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\calibri.ttf",
    ];
    #[cfg(not(any(target_os = "linux", windows)))]
    let candidates: [&str; 0] = [];

    for path in candidates {
        if Path::new(path).exists() {
            return Ok(path.to_string());
        }
    }
    Err("no suitable system font found; pass --font <path>".to_string())
}

#[cfg(target_os = "linux")]
mod linux_backend {
    use super::{Canvas, SAMPLE_TEXT, SIZES, THEMES, Theme};
    use freetype::face::LoadFlag;
    use freetype::library::LcdFilter;
    use freetype::{Library, RenderMode};
    use skrifa::MetadataProvider;
    use std::path::Path;
    use swash::FontRef;
    use swash::scale::ScaleContext;
    use swash::scale::{Render, Source, StrikeWith};
    use swash::zeno::Format;

    pub fn render_all(
        font_path: &str,
        out_dir: &Path,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let mut written = Vec::new();
        let backends = vec![
            "freetype_light_lcd".to_string(),
            "skrifa_swash_hinted".to_string(),
        ];

        render_freetype(font_path, out_dir, &mut written)?;
        render_swash_skrifa(font_path, out_dir, &mut written)?;
        Ok((backends, written))
    }

    fn render_freetype(
        font_path: &str,
        out_dir: &Path,
        written: &mut Vec<String>,
    ) -> Result<(), String> {
        let lib = Library::init().map_err(|e| format!("FreeType init failed: {e:?}"))?;
        let _ = lib.set_lcd_filter(LcdFilter::LcdFilterDefault);
        let face = lib
            .new_face(font_path, 0)
            .map_err(|e| format!("FreeType new_face failed: {e:?}"))?;

        for theme in THEMES {
            for &size in &SIZES {
                let path = out_dir.join(format!("ft_light_lcd_{}_{}.png", theme.name, size as u32));
                let canvas = draw_ft_paragraph(&face, size, theme)?;
                canvas.save_png(&path)?;
                written.push(path.display().to_string());
            }
        }
        Ok(())
    }

    fn draw_ft_paragraph(face: &freetype::Face, size: f32, theme: Theme) -> Result<Canvas, String> {
        let width = 760_usize;
        let pad = 16_i32;
        let line_h = (size * 1.45).ceil() as i32;
        let height = (pad * 2 + line_h * 3) as usize;
        let mut canvas = Canvas::new(width, height, theme.bg);

        let pt26_6 = (size * 64.0).round() as isize;
        face.set_char_size(0, pt26_6, 72, 72)
            .map_err(|e| format!("set_char_size failed: {e:?}"))?;

        let mut pen_x = pad;
        let mut baseline_y = pad + size.ceil() as i32;
        let max_x = width as i32 - pad;

        for word in SAMPLE_TEXT.split_inclusive(' ') {
            let mut word_w = 0_i32;
            for ch in word.chars() {
                let glyph_idx = face.get_char_index(ch as usize).unwrap_or(0);
                if face
                    .load_glyph(glyph_idx, LoadFlag::DEFAULT | LoadFlag::TARGET_LIGHT)
                    .is_ok()
                {
                    word_w += (face.glyph().advance().x >> 6) as i32;
                }
            }
            if pen_x > pad && pen_x + word_w > max_x {
                pen_x = pad;
                baseline_y += line_h;
            }
            for ch in word.chars() {
                let glyph_idx = face.get_char_index(ch as usize).unwrap_or(0);
                if face
                    .load_glyph(glyph_idx, LoadFlag::DEFAULT | LoadFlag::TARGET_LIGHT)
                    .is_err()
                {
                    continue;
                }
                let slot = face.glyph();
                if slot.render_glyph(RenderMode::Lcd).is_ok() {
                    let bmp = slot.bitmap();
                    let buf = bmp.buffer();
                    let bw = (bmp.width() / 3).max(0) as usize;
                    let bh = bmp.rows().max(0) as usize;
                    let pitch = bmp.pitch().unsigned_abs() as usize;
                    let gx = pen_x + slot.bitmap_left();
                    let gy = baseline_y - slot.bitmap_top();
                    for row in 0..bh {
                        for col in 0..bw {
                            let off = row * pitch + col * 3;
                            if off + 2 < buf.len() {
                                canvas.blend_lcd(
                                    gx + col as i32,
                                    gy + row as i32,
                                    [buf[off], buf[off + 1], buf[off + 2]],
                                    theme.fg,
                                );
                            }
                        }
                    }
                }
                pen_x += (slot.advance().x >> 6) as i32;
            }
        }
        Ok(canvas)
    }

    fn render_swash_skrifa(
        font_path: &str,
        out_dir: &Path,
        written: &mut Vec<String>,
    ) -> Result<(), String> {
        let data = std::fs::read(font_path).map_err(|e| format!("read font {font_path}: {e}"))?;
        let font_ref = FontRef::from_index(&data, 0).ok_or("swash FontRef::from_index failed")?;
        let skrifa_font =
            skrifa::FontRef::from_index(&data, 0).map_err(|e| format!("skrifa FontRef: {e}"))?;
        let charmap = skrifa_font.charmap();
        let mut scale_ctx = ScaleContext::new();

        for theme in THEMES {
            for &size in &SIZES {
                let path = out_dir.join(format!(
                    "skrifa_swash_hinted_{}_{}.png",
                    theme.name, size as u32
                ));
                let canvas = draw_swash_paragraph(
                    &skrifa_font,
                    &charmap,
                    &font_ref,
                    &mut scale_ctx,
                    size,
                    theme,
                );
                canvas.save_png(&path)?;
                written.push(path.display().to_string());
            }
        }
        Ok(())
    }

    fn draw_swash_paragraph(
        skrifa_font: &skrifa::FontRef<'_>,
        charmap: &skrifa::charmap::Charmap<'_>,
        swash_font: &FontRef<'_>,
        scale_ctx: &mut ScaleContext,
        size: f32,
        theme: Theme,
    ) -> Canvas {
        let width = 760_usize;
        let pad = 16_i32;
        let line_h = (size * 1.45).ceil() as i32;
        let height = (pad * 2 + line_h * 3) as usize;
        let mut canvas = Canvas::new(width, height, theme.bg);

        let glyph_metrics = skrifa_font.glyph_metrics(
            skrifa::instance::Size::new(size),
            skrifa::instance::LocationRef::default(),
        );
        let mut scaler = scale_ctx.builder(*swash_font).size(size).hint(true).build();

        let mut pen_x = pad as f32;
        let mut baseline_y = pad + size.ceil() as i32;
        let max_x = (width as i32 - pad) as f32;

        for word in SAMPLE_TEXT.split_inclusive(' ') {
            let mut word_w = 0.0_f32;
            for ch in word.chars() {
                let gid = charmap.map(ch).unwrap_or_default();
                word_w += glyph_metrics.advance_width(gid).unwrap_or(size * 0.3);
            }
            if pen_x > pad as f32 && pen_x + word_w > max_x {
                pen_x = pad as f32;
                baseline_y += line_h;
            }
            for ch in word.chars() {
                let gid = charmap.map(ch).unwrap_or_default();
                let glyph_id = gid.to_u32() as u16;
                if let Some(img) =
                    Render::new(&[Source::Outline, Source::Bitmap(StrikeWith::BestFit)])
                        .format(Format::Alpha)
                        .render(&mut scaler, glyph_id)
                {
                    let gx = pen_x.round() as i32 + img.placement.left;
                    let gy = baseline_y - img.placement.top;
                    let bw = img.placement.width as usize;
                    let bh = img.placement.height as usize;
                    for row in 0..bh {
                        for col in 0..bw {
                            let cov = img.data[row * bw + col];
                            canvas.blend_gray(gx + col as i32, gy + row as i32, cov, theme.fg);
                        }
                    }
                }
                pen_x += glyph_metrics.advance_width(gid).unwrap_or(size * 0.3);
            }
        }
        canvas
    }
}

#[cfg(windows)]
mod windows_backend {
    use super::{Canvas, SAMPLE_TEXT, SIZES, THEMES, Theme};
    use std::path::Path;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_GLYPH_RUN, DWRITE_GRID_FIT_MODE_DEFAULT,
        DWRITE_MEASURING_MODE_NATURAL, DWRITE_RENDERING_MODE_CLEARTYPE_NATURAL_SYMMETRIC,
        DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE,
        DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE, DWRITE_TEXTURE_ALIASED_1x1,
        DWRITE_TEXTURE_CLEARTYPE_3x1, DWriteCreateFactory, IDWriteFactory2, IDWriteFontFace,
        IDWriteFontFile,
    };
    use windows::core::PCWSTR;

    fn wide_str(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn render_all(
        font_path: &str,
        out_dir: &Path,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        // SAFETY: creating a shared stateless DirectWrite factory (IDWriteFactory2 supports explicit grayscale AA).
        let factory: IDWriteFactory2 = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
            .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;
        let path_w = wide_str(font_path);
        // SAFETY: `path_w` is null-terminated UTF-16.
        let font_file: IDWriteFontFile =
            unsafe { factory.CreateFontFileReference(PCWSTR(path_w.as_ptr()), None) }
                .map_err(|e| format!("CreateFontFileReference failed: {e}"))?;
        let files = [Some(font_file)];
        // SAFETY: loading face index 0 from a valid TrueType/OpenType font file reference.
        let font_face: IDWriteFontFace = unsafe {
            factory.CreateFontFace(
                windows::Win32::Graphics::DirectWrite::DWRITE_FONT_FACE_TYPE_TRUETYPE,
                &files,
                0,
                windows::Win32::Graphics::DirectWrite::DWRITE_FONT_SIMULATIONS_NONE,
            )
        }
        .map_err(|e| format!("CreateFontFace failed: {e}"))?;

        let mut written = Vec::new();
        for theme in THEMES {
            for &size in &SIZES {
                let ct_path = out_dir.join(format!(
                    "dwrite_cleartype_{}_{}.png",
                    theme.name, size as u32
                ));
                let ct_canvas = draw_dwrite(&factory, &font_face, size, theme, true)?;
                ct_canvas.save_png(&ct_path)?;
                written.push(ct_path.display().to_string());

                let gs_path = out_dir.join(format!(
                    "dwrite_grayscale_{}_{}.png",
                    theme.name, size as u32
                ));
                let gs_canvas = draw_dwrite(&factory, &font_face, size, theme, false)?;
                gs_canvas.save_png(&gs_path)?;
                written.push(gs_path.display().to_string());
            }
        }
        let backends = vec![
            "dwrite_cleartype_natural_symmetric".to_string(),
            "dwrite_grayscale_natural_symmetric".to_string(),
        ];
        Ok((backends, written))
    }

    fn draw_dwrite(
        factory: &IDWriteFactory2,
        font_face: &IDWriteFontFace,
        size: f32,
        theme: Theme,
        cleartype: bool,
    ) -> Result<Canvas, String> {
        let width = 760_usize;
        let pad = 16_i32;
        let line_h = (size * 1.45).ceil() as i32;
        let height = (pad * 2 + line_h * 3) as usize;
        let mut canvas = Canvas::new(width, height, theme.bg);

        let mut font_metrics =
            windows::Win32::Graphics::DirectWrite::DWRITE_FONT_METRICS::default();
        // SAFETY: valid out-pointer.
        unsafe { font_face.GetMetrics(&raw mut font_metrics) };
        let scale = size / font_metrics.designUnitsPerEm.max(1) as f32;

        let mut pen_x = pad as f32;
        let mut baseline_y = pad as f32 + size.ceil();
        let max_x = (width as i32 - pad) as f32;

        for word in SAMPLE_TEXT.split_inclusive(' ') {
            let cps: Vec<u32> = word.chars().map(|c| c as u32).collect();
            let mut indices = vec![0_u16; cps.len()];
            // SAFETY: slices have identical length.
            unsafe {
                font_face.GetGlyphIndices(cps.as_ptr(), cps.len() as u32, indices.as_mut_ptr())
            }
            .map_err(|e| format!("GetGlyphIndices failed: {e}"))?;
            let mut metrics = vec![
                windows::Win32::Graphics::DirectWrite::DWRITE_GLYPH_METRICS::default();
                indices.len()
            ];
            // SAFETY: slices have identical length.
            unsafe {
                font_face.GetDesignGlyphMetrics(
                    indices.as_ptr(),
                    indices.len() as u32,
                    metrics.as_mut_ptr(),
                    false,
                )
            }
            .map_err(|e| format!("GetDesignGlyphMetrics failed: {e}"))?;

            let advances: Vec<f32> = metrics
                .iter()
                .map(|m| m.advanceWidth as f32 * scale)
                .collect();
            let word_w: f32 = advances.iter().sum();
            if pen_x > pad as f32 && pen_x + word_w > max_x {
                pen_x = pad as f32;
                baseline_y += line_h as f32;
            }

            let run = DWRITE_GLYPH_RUN {
                fontFace: std::mem::ManuallyDrop::new(Some(font_face.clone())),
                fontEmSize: size,
                glyphCount: indices.len() as u32,
                glyphIndices: indices.as_ptr(),
                glyphAdvances: advances.as_ptr(),
                glyphOffsets: std::ptr::null(),
                isSideways: false.into(),
                bidiLevel: 0,
            };

            let (rendering_mode, aa_mode) = if cleartype {
                (
                    DWRITE_RENDERING_MODE_CLEARTYPE_NATURAL_SYMMETRIC,
                    DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE,
                )
            } else {
                (
                    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                    DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                )
            };
            // SAFETY: `run` pointers live for the entire CreateGlyphRunAnalysis call.
            let analysis = unsafe {
                factory.CreateGlyphRunAnalysis(
                    &run,
                    None,
                    rendering_mode,
                    DWRITE_MEASURING_MODE_NATURAL,
                    DWRITE_GRID_FIT_MODE_DEFAULT,
                    aa_mode,
                    pen_x,
                    baseline_y,
                )
            };
            let _ = std::mem::ManuallyDrop::into_inner(run.fontFace);
            let analysis = analysis.map_err(|e| format!("CreateGlyphRunAnalysis failed: {e}"))?;

            let tex_type = if cleartype {
                DWRITE_TEXTURE_CLEARTYPE_3x1
            } else {
                DWRITE_TEXTURE_ALIASED_1x1
            };
            // SAFETY: querying bounding box for the analysis object we just created.
            let bounds: RECT = unsafe { analysis.GetAlphaTextureBounds(tex_type) }
                .map_err(|e| format!("GetAlphaTextureBounds failed: {e}"))?;
            let bw = (bounds.right - bounds.left).max(0) as usize;
            let bh = (bounds.bottom - bounds.top).max(0) as usize;
            if bw > 0 && bh > 0 {
                let channels = if cleartype { 3 } else { 1 };
                let mut alpha = vec![0_u8; bw * bh * channels];
                // SAFETY: `alpha` buffer matches bounds and channel count exactly.
                unsafe { analysis.CreateAlphaTexture(tex_type, &bounds, &mut alpha) }
                    .map_err(|e| format!("CreateAlphaTexture failed: {e}"))?;
                for row in 0..bh {
                    for col in 0..bw {
                        let px = bounds.left + col as i32;
                        let py = bounds.top + row as i32;
                        if cleartype {
                            let off = (row * bw + col) * 3;
                            canvas.blend_lcd(
                                px,
                                py,
                                [alpha[off], alpha[off + 1], alpha[off + 2]],
                                theme.fg,
                            );
                        } else {
                            let cov = alpha[row * bw + col];
                            canvas.blend_gray(px, py, cov, theme.fg);
                        }
                    }
                }
            }
            pen_x += word_w;
        }
        Ok(canvas)
    }
}

fn main() {
    let args = match ProbeArgs::parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("argument error: {e}");
            std::process::exit(2);
        }
    };
    let font_path = match find_default_font(args.font.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let out_dir = Path::new(&args.out_dir);
    if let Err(e) = fs::create_dir_all(out_dir) {
        eprintln!("failed to create {}: {e}", out_dir.display());
        std::process::exit(1);
    }

    #[cfg(target_os = "linux")]
    let res = linux_backend::render_all(&font_path, out_dir);
    #[cfg(windows)]
    let res = windows_backend::render_all(&font_path, out_dir);
    #[cfg(not(any(target_os = "linux", windows)))]
    let res: Result<(Vec<String>, Vec<String>), String> =
        Err("probe-text supports only Linux and Windows".to_string());

    match res {
        Ok((backends, files)) => {
            let mem = metrics::process_memory();
            let threads = metrics::thread_count();
            let mut j = JsonObj::new();
            j.str("probe", "probe-text");
            j.str("platform", std::env::consts::OS);
            j.str("font", &font_path);
            j.str("backends", &backends.join(","));
            j.str("sizes", "12,13,14,16,24");
            j.u64("files_written", files.len() as u64);
            j.str("out_dir", &args.out_dir);
            j.u64("private_bytes", mem.private_bytes);
            j.u64("working_set_bytes", mem.working_set_bytes);
            j.u64("peak_working_set_bytes", mem.peak_working_set_bytes);
            j.u64("thread_count", u64::from(threads));
            println!("{}", j.finish());
        }
        Err(e) => {
            eprintln!("probe-text error: {e}");
            std::process::exit(1);
        }
    }
}
