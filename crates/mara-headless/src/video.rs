//! Cross-platform `ffmpeg` stdin video pipe, clip metadata sidecar JSON, and JSONL motion trace.

use crate::HeadlessError;
use crate::json::JsonWriter;
use crate::session::FrameRecord;
use mara_scene::Damage;
use mara_scene::host::Wakeup;
use mara_testing::Pixels;
use mara_types::IntRect;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

/// Parameters passed to the `ffmpeg` subprocess encoder.
#[derive(Clone, Debug)]
pub struct VideoConfig {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub video_fps: f64,
    pub seekable: bool,
}

/// Pipes raw RGBA frames to an `ffmpeg` subprocess.
pub struct VideoEncoder {
    child: Child,
    stdin: Option<BufWriter<ChildStdin>>,
    width: u32,
    height: u32,
    frames: u64,
    path: PathBuf,
}

impl std::fmt::Debug for VideoEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoEncoder")
            .field("path", &self.path)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("frames", &self.frames)
            .finish_non_exhaustive()
    }
}

/// Returns `true` if `ffmpeg` can be launched from `PATH`.
pub fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

impl VideoEncoder {
    /// Spawns `ffmpeg` configured for `.mp4` or `.webm` output.
    pub fn start(cfg: VideoConfig) -> Result<Self, HeadlessError> {
        if let Some(parent) = cfg.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                HeadlessError::Io(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        let even_w = if cfg.width.is_multiple_of(2) {
            cfg.width
        } else {
            cfg.width + 1
        };
        let even_h = if cfg.height.is_multiple_of(2) {
            cfg.height
        } else {
            cfg.height + 1
        };
        if even_w == 0 || even_h == 0 {
            return Err(HeadlessError::Video(
                "video dimensions must be non-zero".into(),
            ));
        }

        let is_webm = cfg
            .path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("webm"));

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y")
            .arg("-loglevel")
            .arg("error")
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-s")
            .arg(format!("{even_w}x{even_h}"))
            .arg("-r")
            .arg(format!("{:.3}", cfg.video_fps.max(1.0)))
            .arg("-i")
            .arg("-");

        if is_webm {
            cmd.arg("-c:v")
                .arg("libvpx-vp9")
                .arg("-pix_fmt")
                .arg("yuv420p")
                .arg("-b:v")
                .arg("0")
                .arg("-crf")
                .arg("30");
        } else {
            cmd.arg("-c:v")
                .arg("libx264")
                .arg("-pix_fmt")
                .arg("yuv420p")
                .arg("-preset")
                .arg("veryfast")
                .arg("-crf")
                .arg("18")
                .arg("-movflags")
                .arg("+faststart");
        }
        if cfg.seekable {
            cmd.arg("-g").arg("1");
        }
        cmd.arg(&cfg.path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            HeadlessError::Video(format!(
                "failed to launch ffmpeg (is ffmpeg installed on PATH?): {e}"
            ))
        })?;
        let stdin = child
            .stdin
            .take()
            .map(BufWriter::new)
            .ok_or_else(|| HeadlessError::Video("failed to open ffmpeg stdin pipe".into()))?;

        Ok(Self {
            child,
            stdin: Some(stdin),
            width: even_w,
            height: even_h,
            frames: 0,
            path: cfg.path,
        })
    }

    /// Writes one RGBA frame (padding right/bottom edges if dimensions differ).
    pub fn push(&mut self, pixels: &Pixels) -> Result<(), HeadlessError> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(HeadlessError::Video(
                "video encoder already finished".into(),
            ));
        };
        let bytes = if pixels.width == self.width && pixels.height == self.height {
            pixels.to_rgba_bytes()
        } else {
            let padded = pixels.crop(IntRect::new(0, 0, self.width as i32, self.height as i32));
            padded.to_rgba_bytes()
        };
        stdin
            .write_all(&bytes)
            .map_err(|e| HeadlessError::Video(format!("failed to write frame to ffmpeg: {e}")))?;
        self.frames += 1;
        Ok(())
    }

    /// Number of frames written so far.
    pub fn frame_count(&self) -> u64 {
        self.frames
    }

    /// Closes stdin and waits for `ffmpeg` to finalize the container.
    pub fn finish(mut self) -> Result<u64, HeadlessError> {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.flush();
        }
        let output = self
            .child
            .wait_with_output()
            .map_err(|e| HeadlessError::Video(format!("failed waiting on ffmpeg: {e}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(HeadlessError::Video(format!(
                "ffmpeg exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }
        Ok(self.frames)
    }
}

/// Sidecar clip metadata written by `--clip-out <path.json>`.
#[derive(Clone, Debug)]
pub struct ClipMetadata {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub fps: f64,
    pub video_fps: f64,
    pub frames: u64,
    pub duration_ms: f64,
    pub crop: Option<IntRect>,
    pub marks: Vec<(String, f64, u64)>,
    pub idle_frame: Option<u64>,
    pub render_p50_ms: f64,
    pub render_p95_ms: f64,
}

/// Writes [`ClipMetadata`] to a JSON file.
pub fn write_clip_sidecar(path: &Path, meta: &ClipMetadata) -> Result<(), HeadlessError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| {
            HeadlessError::Io(format!("failed to create {}: {e}", parent.display()))
        })?;
    }
    let mut w = JsonWriter::pretty();
    w.begin_object();
    w.key("width");
    w.u64(u64::from(meta.width));
    w.key("height");
    w.u64(u64::from(meta.height));
    w.key("scale");
    w.f32(meta.scale);
    w.key("fps");
    w.f64(meta.fps);
    w.key("video_fps");
    w.f64(meta.video_fps);
    w.key("frames");
    w.u64(meta.frames);
    w.key("duration_ms");
    w.f64((meta.duration_ms * 1000.0).round() / 1000.0);

    w.key("crop");
    if let Some(r) = meta.crop {
        w.begin_object();
        w.key("x");
        w.i64(i64::from(r.x));
        w.key("y");
        w.i64(i64::from(r.y));
        w.key("width");
        w.i64(i64::from(r.width));
        w.key("height");
        w.i64(i64::from(r.height));
        w.end_object();
    } else {
        w.null();
    }

    w.key("marks");
    w.begin_array();
    for (label, t_ms, frame) in &meta.marks {
        w.begin_object();
        w.key("label");
        w.str(label);
        w.key("t_ms");
        w.f64((t_ms * 1000.0).round() / 1000.0);
        w.key("frame");
        w.u64(*frame);
        w.end_object();
    }
    w.end_array();

    w.key("idle_frame");
    match meta.idle_frame {
        Some(f) => w.u64(f),
        None => w.null(),
    }
    w.key("render_p50_ms");
    w.f64((meta.render_p50_ms * 1000.0).round() / 1000.0);
    w.key("render_p95_ms");
    w.f64((meta.render_p95_ms * 1000.0).round() / 1000.0);
    w.end_object();

    std::fs::write(path, w.finish())
        .map_err(|e| HeadlessError::Io(format!("failed to write {}: {e}", path.display())))
}

/// Streams per-frame motion/damage/perf telemetry as JSONL.
pub struct TraceWriter {
    writer: BufWriter<std::fs::File>,
    path: PathBuf,
    count: u64,
}

impl std::fmt::Debug for TraceWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TraceWriter")
            .field("path", &self.path)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}

impl TraceWriter {
    pub fn create(path: &Path) -> Result<Self, HeadlessError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                HeadlessError::Io(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        let file = std::fs::File::create(path)
            .map_err(|e| HeadlessError::Io(format!("failed to create {}: {e}", path.display())))?;
        Ok(Self {
            writer: BufWriter::new(file),
            path: path.to_path_buf(),
            count: 0,
        })
    }

    pub fn write_frame(&mut self, rec: &FrameRecord<'_>) -> Result<(), HeadlessError> {
        let mut w = JsonWriter::compact();
        w.begin_object();
        w.key("frame");
        w.u64(rec.frame);
        w.key("window");
        w.u64(rec.window as u64);
        w.key("t_ms");
        w.f64((rec.time_ms * 1000.0).round() / 1000.0);
        w.key("damage_kind");
        match rec.damage {
            Damage::None => w.str("none"),
            Damage::Full => w.str("full"),
            Damage::Rects(_) => w.str("rects"),
        }
        w.key("damage_rects");
        match rec.damage {
            Damage::None => w.u64(0),
            Damage::Full => w.u64(1),
            Damage::Rects(r) => w.u64(r.len() as u64),
        }
        w.key("wakeup");
        match rec.wakeup {
            Wakeup::Idle => w.str("idle"),
            Wakeup::NextFrame => w.str("next_frame"),
            Wakeup::At(_) => w.str("at"),
        }
        w.key("nodes");
        w.u64(rec.stats.nodes as u64);
        w.key("layout_passes");
        w.u64(rec.stats.layout_passes);
        w.key("paint_passes");
        w.u64(rec.stats.paint_passes);
        w.key("render_ms");
        w.f64((rec.render_ms * 1000.0).round() / 1000.0);
        w.end_object();
        writeln!(self.writer, "{}", w.finish())
            .map_err(|e| HeadlessError::Io(format!("failed to write trace: {e}")))?;
        self.count += 1;
        Ok(())
    }

    pub fn flush(&mut self) -> Result<(), HeadlessError> {
        self.writer
            .flush()
            .map_err(|e| HeadlessError::Io(format!("failed to flush trace: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse_json;
    use mara_ui::UiStats;

    #[test]
    fn clip_sidecar_and_trace_write_valid_json() {
        let dir = std::env::temp_dir().join(format!("mara-headless-vid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        let meta_path = dir.join("clip.json");
        write_clip_sidecar(
            &meta_path,
            &ClipMetadata {
                width: 320,
                height: 240,
                scale: 1.0,
                fps: 60.0,
                video_fps: 60.0,
                frames: 12,
                duration_ms: 200.0,
                crop: Some(IntRect::new(0, 0, 320, 240)),
                marks: vec![("click".into(), 50.0, 3)],
                idle_frame: Some(10),
                render_p50_ms: 1.25,
                render_p95_ms: 2.5,
            },
        )
        .expect("write sidecar");
        let text = std::fs::read_to_string(&meta_path).expect("read sidecar");
        let parsed = parse_json(&text).expect("parse sidecar");
        assert_eq!(parsed.get_u64("frames"), Some(12));
        assert_eq!(parsed.get_u64("idle_frame"), Some(10));

        let trace_path = dir.join("trace.jsonl");
        let mut tw = TraceWriter::create(&trace_path).expect("create trace");
        let px = Pixels::empty();
        tw.write_frame(&FrameRecord {
            window: 0,
            frame: 1,
            time_ms: 16.667,
            damage: &Damage::Full,
            wakeup: Wakeup::Idle,
            stats: UiStats::default(),
            pointer: mara_types::Point::ZERO,
            key_badge: None,
            render_ms: 0.75,
            pixels: &px,
            crop_rect: None,
        })
        .expect("write frame");
        tw.flush().expect("flush");
        let line = std::fs::read_to_string(&trace_path).expect("read trace");
        let row = parse_json(line.trim()).expect("parse trace row");
        assert_eq!(row.get_str("damage_kind"), Some("full"));
        assert_eq!(row.get_str("wakeup"), Some("idle"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ffmpeg_encodes_short_mp4_when_installed() {
        if !ffmpeg_available() {
            return;
        }
        let path =
            std::env::temp_dir().join(format!("mara-headless-vid-{}.mp4", std::process::id()));
        let mut enc = VideoEncoder::start(VideoConfig {
            path: path.clone(),
            width: 64,
            height: 48,
            video_fps: 30.0,
            seekable: true,
        })
        .expect("start ffmpeg");
        let blue = Pixels::from_raw(
            64,
            48,
            vec![u32::from_le_bytes([255, 64, 32, 255]); 64 * 48],
        );
        for _ in 0..5 {
            enc.push(&blue).expect("push frame");
        }
        let written = enc.finish().expect("finish ffmpeg");
        assert_eq!(written, 5);
        assert!(std::fs::metadata(&path).expect("stat").len() > 0);
        let _ = std::fs::remove_file(&path);
    }
}
