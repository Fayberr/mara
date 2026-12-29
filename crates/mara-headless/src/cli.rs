//! Zero-dependency CLI argument parser and headless command runner.

use crate::json::JsonWriter;
use crate::script::{Script, run_script};
use crate::session::{Backend, HeadlessConfig, HeadlessSession};
use crate::target::HeadlessTarget;
use crate::tree_json::lint_to_json;
use crate::{HeadlessError, WindowBridge};
use mara_types::{Color, ColorScheme, Size};
use std::cell::Cell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Trigger flags whose presence intercepts `App::run()`.
const TRIGGER_FLAGS: &[&str] = &[
    "--snap",
    "--headless-render",
    "--tree",
    "--script",
    "--lint",
    "--lint-json",
    "--strip",
    "--video",
    "--list-scenes",
    "--list-windows",
    "--headless-daemon",
    "--snap-on-patch",
    "--headless-help",
];

/// Returns `true` if `args` contains any headless CLI trigger flag.
pub fn has_headless_args<I>(args: I) -> bool
where
    I: IntoIterator<Item = OsString>,
{
    for arg in args.into_iter().skip(1) {
        if let Some(s) = arg.to_str() {
            let flag = s.split('=').next().unwrap_or(s);
            if TRIGGER_FLAGS.contains(&flag) {
                return true;
            }
        }
    }
    false
}

/// Overrides applied when mounting headless windows or scenes.
#[derive(Clone, Debug, Default)]
pub struct MountOptions {
    pub size: Option<Size>,
    pub scale: Option<f32>,
    pub color_scheme: Option<ColorScheme>,
    pub reduced_motion: bool,
    pub test_fonts: bool,
}

/// Factory supplied by `mara::App` to mount a window or scene.
pub type MountFn = Box<dyn FnOnce(Rc<Cell<Instant>>, &MountOptions) -> Box<dyn HeadlessTarget>>;

/// Named scene registration passed to [`run_cli`].
pub struct SceneSpec {
    pub name: String,
    pub mount: MountFn,
}

impl std::fmt::Debug for SceneSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneSpec")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Window registration passed to [`run_cli`].
pub struct WindowSpec {
    pub title: String,
    pub mount: MountFn,
}

impl std::fmt::Debug for WindowSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowSpec")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// Parsed headless CLI arguments.
#[derive(Clone, Debug)]
pub struct CliArgs {
    pub help: bool,
    pub snap: Option<PathBuf>,
    pub tree: Option<PathBuf>,
    pub tree_format: String,
    pub lint: bool,
    pub lint_json: Option<PathBuf>,
    pub verify_damage: Option<bool>,
    pub verify_gpu: bool,
    pub gpu_tolerance: u8,
    pub list_scenes: bool,
    pub list_windows: bool,
    pub json: bool,
    pub scene: Option<String>,
    pub window: Option<String>,
    pub size: Option<Size>,
    pub scale: Option<f32>,
    pub color_scheme: Option<ColorScheme>,
    pub reduced_motion: bool,
    pub test_fonts: bool,
    pub backend: Backend,
    pub desktop_bg: Option<Color>,
    pub script: Option<PathBuf>,
    pub at: Option<f64>,
    pub frames: Option<usize>,
    pub fps: f64,
    pub settle: bool,
    pub until_idle: Option<f64>,
    pub max_duration: Option<f64>,
    pub strip: Option<PathBuf>,
    pub every: usize,
    pub crop: Option<String>,
    pub video: Option<PathBuf>,
    pub video_fps: Option<f64>,
    pub seekable: bool,
    pub clip_out: Option<PathBuf>,
    pub pointer: bool,
    pub keys: bool,
    pub trace: Option<PathBuf>,
    pub daemon: bool,
    pub control: Option<PathBuf>,
    pub snap_on_patch: Option<PathBuf>,
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            help: false,
            snap: None,
            tree: None,
            tree_format: "json".into(),
            lint: false,
            lint_json: None,
            verify_damage: None,
            verify_gpu: false,
            gpu_tolerance: 2,
            list_scenes: false,
            list_windows: false,
            json: false,
            scene: None,
            window: None,
            size: None,
            scale: None,
            color_scheme: None,
            reduced_motion: false,
            test_fonts: false,
            backend: Backend::Cpu,
            desktop_bg: None,
            script: None,
            at: None,
            frames: None,
            fps: 60.0,
            settle: false,
            until_idle: None,
            max_duration: None,
            strip: None,
            every: 1,
            crop: None,
            video: None,
            video_fps: None,
            seekable: false,
            clip_out: None,
            pointer: false,
            keys: false,
            trace: None,
            daemon: false,
            control: None,
            snap_on_patch: None,
        }
    }
}

impl CliArgs {
    pub fn mount_options(&self) -> MountOptions {
        MountOptions {
            size: self.size,
            scale: self.scale,
            color_scheme: self.color_scheme,
            reduced_motion: self.reduced_motion,
            test_fonts: self.test_fonts,
        }
    }

    pub fn effective_verify_damage(&self) -> bool {
        if let Some(v) = self.verify_damage {
            return v;
        }
        // On by default for --snap/--script/--lint; off for --video/--strip unless explicit.
        self.video.is_none() && self.strip.is_none()
    }

    pub fn parse<I>(args: I) -> Result<Self, HeadlessError>
    where
        I: IntoIterator<Item = String>,
    {
        let mut out = Self::default();
        let mut it = args.into_iter().skip(1);
        while let Some(raw) = it.next() {
            let (flag, inline) = match raw.split_once('=') {
                Some((k, v)) if k.starts_with("--") => (k, Some(v.to_string())),
                _ => (raw.as_str(), None),
            };
            let take_val =
                |inline: Option<String>, it: &mut dyn Iterator<Item = String>, name: &str| {
                    if let Some(v) = inline {
                        Ok(v)
                    } else {
                        it.next().ok_or_else(|| {
                            HeadlessError::InvalidArg(format!("flag {name} requires a value"))
                        })
                    }
                };
            match flag {
                "--headless-help" => out.help = true,
                "--snap" | "--headless-render" => {
                    out.snap = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--tree" => {
                    out.tree = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--tree-format" => {
                    let v = take_val(inline, &mut it, flag)?;
                    if !matches!(v.as_str(), "json" | "text") {
                        return Err(HeadlessError::InvalidArg(format!(
                            "invalid --tree-format {v:?} (expected json or text)"
                        )));
                    }
                    out.tree_format = v;
                }
                "--lint" => out.lint = true,
                "--lint-json" => {
                    out.lint_json = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--verify-damage" => out.verify_damage = Some(true),
                "--no-verify-damage" => out.verify_damage = Some(false),
                "--verify-gpu" => out.verify_gpu = true,
                "--gpu-tolerance" => {
                    let v = take_val(inline, &mut it, flag)?;
                    out.gpu_tolerance = v.parse::<u8>().map_err(|_| {
                        HeadlessError::InvalidArg(format!("invalid --gpu-tolerance {v:?}"))
                    })?;
                }
                "--list-scenes" => out.list_scenes = true,
                "--list-windows" => out.list_windows = true,
                "--json" => out.json = true,
                "--scene" => out.scene = Some(take_val(inline, &mut it, flag)?),
                "--window" => out.window = Some(take_val(inline, &mut it, flag)?),
                "--size" => {
                    let v = take_val(inline, &mut it, flag)?;
                    out.size = Some(parse_size(&v)?);
                }
                "--scale" => {
                    let v = take_val(inline, &mut it, flag)?;
                    let s = v
                        .parse::<f32>()
                        .map_err(|_| HeadlessError::InvalidArg(format!("invalid --scale {v:?}")))?;
                    if !s.is_finite() || s <= 0.0 {
                        return Err(HeadlessError::InvalidArg(format!(
                            "--scale must be positive, got {s}"
                        )));
                    }
                    out.scale = Some(s);
                }
                "--color-scheme" => {
                    let v = take_val(inline, &mut it, flag)?;
                    out.color_scheme = Some(parse_color_scheme(&v)?);
                }
                "--reduced-motion" => out.reduced_motion = true,
                "--test-fonts" => out.test_fonts = true,
                "--backend" => {
                    let v = take_val(inline, &mut it, flag)?;
                    out.backend = Backend::parse(&v).map_err(HeadlessError::InvalidArg)?;
                }
                "--desktop-bg" => {
                    let v = take_val(inline, &mut it, flag)?;
                    out.desktop_bg = Some(parse_hex_color(&v)?);
                }
                "--script" => {
                    out.script = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--at" => {
                    let v = take_val(inline, &mut it, flag)?;
                    let t = v
                        .parse::<f64>()
                        .map_err(|_| HeadlessError::InvalidArg(format!("invalid --at {v:?}")))?;
                    if !t.is_finite() || t < 0.0 {
                        return Err(HeadlessError::InvalidArg(
                            "--at must be non-negative".into(),
                        ));
                    }
                    out.at = Some(t);
                }
                "--frames" => {
                    let v = take_val(inline, &mut it, flag)?;
                    out.frames = Some(v.parse::<usize>().map_err(|_| {
                        HeadlessError::InvalidArg(format!("invalid --frames {v:?}"))
                    })?);
                }
                "--fps" => {
                    let v = take_val(inline, &mut it, flag)?;
                    let fps = v
                        .parse::<f64>()
                        .map_err(|_| HeadlessError::InvalidArg(format!("invalid --fps {v:?}")))?;
                    if !fps.is_finite() || fps < 1.0 {
                        return Err(HeadlessError::InvalidArg("--fps must be >= 1".into()));
                    }
                    out.fps = fps;
                }
                "--settle" => out.settle = true,
                "--until-idle" => {
                    let v = take_val(inline, &mut it, flag)?;
                    let s = v.parse::<f64>().map_err(|_| {
                        HeadlessError::InvalidArg(format!("invalid --until-idle {v:?}"))
                    })?;
                    if !s.is_finite() || s < 0.0 {
                        return Err(HeadlessError::InvalidArg(
                            "--until-idle must be non-negative".into(),
                        ));
                    }
                    out.until_idle = Some(s);
                }
                "--max-duration" => {
                    let v = take_val(inline, &mut it, flag)?;
                    let s = v.parse::<f64>().map_err(|_| {
                        HeadlessError::InvalidArg(format!("invalid --max-duration {v:?}"))
                    })?;
                    if !s.is_finite() || s <= 0.0 {
                        return Err(HeadlessError::InvalidArg(
                            "--max-duration must be positive".into(),
                        ));
                    }
                    out.max_duration = Some(s);
                }
                "--strip" => {
                    out.strip = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--every" => {
                    let v = take_val(inline, &mut it, flag)?;
                    let n = v
                        .parse::<usize>()
                        .map_err(|_| HeadlessError::InvalidArg(format!("invalid --every {v:?}")))?;
                    if n == 0 {
                        return Err(HeadlessError::InvalidArg("--every must be >= 1".into()));
                    }
                    out.every = n;
                }
                "--crop" => out.crop = Some(take_val(inline, &mut it, flag)?),
                "--video" => {
                    out.video = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--video-fps" => {
                    let v = take_val(inline, &mut it, flag)?;
                    let fps = v.parse::<f64>().map_err(|_| {
                        HeadlessError::InvalidArg(format!("invalid --video-fps {v:?}"))
                    })?;
                    if !fps.is_finite() || fps < 1.0 {
                        return Err(HeadlessError::InvalidArg("--video-fps must be >= 1".into()));
                    }
                    out.video_fps = Some(fps);
                }
                "--seekable" => out.seekable = true,
                "--clip-out" => {
                    out.clip_out = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--pointer" => out.pointer = true,
                "--keys" => out.keys = true,
                "--trace" => {
                    out.trace = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--headless-daemon" => out.daemon = true,
                "--control" => {
                    out.control = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                "--snap-on-patch" => {
                    out.snap_on_patch = Some(PathBuf::from(take_val(inline, &mut it, flag)?));
                }
                // Ignore unknown non-headless flags so user apps can inspect their own.
                _ => {}
            }
        }
        Ok(out)
    }
}

fn parse_size(s: &str) -> Result<Size, HeadlessError> {
    let (w, h) = s
        .split_once('x')
        .or_else(|| s.split_once('X'))
        .ok_or_else(|| {
            HeadlessError::InvalidArg(format!(
                "invalid --size {s:?} (expected WxH, e.g. 1280x720)"
            ))
        })?;
    let width = w
        .parse::<f32>()
        .map_err(|_| HeadlessError::InvalidArg(format!("invalid width in --size {s:?}")))?;
    let height = h
        .parse::<f32>()
        .map_err(|_| HeadlessError::InvalidArg(format!("invalid height in --size {s:?}")))?;
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(HeadlessError::InvalidArg(format!(
            "--size dimensions must be positive, got {s:?}"
        )));
    }
    Ok(Size::new(width, height))
}

fn parse_color_scheme(s: &str) -> Result<ColorScheme, HeadlessError> {
    match s.to_ascii_lowercase().as_str() {
        "light" => Ok(ColorScheme::Light),
        "dark" => Ok(ColorScheme::Dark),
        other => Err(HeadlessError::InvalidArg(format!(
            "invalid --color-scheme {other:?} (expected light or dark)"
        ))),
    }
}

fn parse_hex_color(s: &str) -> Result<Color, HeadlessError> {
    Color::parse(s).ok_or_else(|| {
        HeadlessError::InvalidArg(format!("invalid hex color {s:?} (expected #rrggbb)"))
    })
}

/// Help text printed for `--headless-help`.
pub fn help_text() -> &'static str {
    "\
Mara headless rendering & inspection flags:
  --snap <path.png>              Render frame to PNG (alias: --headless-render)
  --tree <path|->                Dump element/layout/a11y tree (- = stdout)
  --tree-format <json|text>      Tree output format (default: json)
  --lint                         Run visual lint rules; exit 1 on findings
  --lint-json <path|->           Write structured JSON lint report
  --verify-damage                Verify damage render == full render
  --no-verify-damage             Disable damage verification
  --verify-gpu                   Compare CPU vs GPU frame output
  --gpu-tolerance <u8>           Max per-channel delta for --verify-gpu (default: 2)
  --list-scenes                  List registered scenes (add --json for JSON)
  --list-windows                 List mounted windows (add --json for JSON)
  --scene <name>                 Mount a named scene from App::scene(...)
  --window <idx|title>           Select window for outputs/actions
  --size <WxH>                   Override logical viewport size
  --scale <f32>                  Override device scale factor (default: 1.0)
  --color-scheme <light|dark>    Override initial color scheme
  --reduced-motion               Set reduced_motion=true
  --test-fonts                   Use bundled OFL test fonts only
  --backend <cpu|gpu|gpu-sw>     Render backend (default: cpu)
  --desktop-bg <#rrggbb>         Composite popups onto a desktop background
  --script <path.json>           Replay timestamped JSON input script
  --at <seconds>                 Advance virtual clock to timestamp
  --frames <N>                   Step N frames at --fps
  --fps <N>                      Virtual clock frame rate (default: 60)
  --settle                       Advance virtual clock until idle
  --until-idle <secs>            Stop capture once idle lasts secs
  --max-duration <secs>          Hard virtual-time cap (default: 30s with --until-idle)
  --strip <path.png>             Write horizontal filmstrip PNG
  --every <N>                    Sample every Nth frame for --strip (default: 1)
  --crop <test_id>               Crop outputs to matched element bounds
  --video <path.mp4|.webm>       Pipe captured frames to ffmpeg
  --video-fps <N>                Container playback rate (defaults to --fps)
  --seekable                     All-keyframe video (-g 1)
  --clip-out <path.json>         Write clip metadata sidecar JSON
  --pointer                      Draw pointer indicator overlay
  --keys                         Draw keystroke badge overlay
  --trace <path.jsonl>           Write per-frame JSONL trace
  --headless-daemon              Interactive JSONL stdin/stdout daemon
  --control <path.json>          Atomic JSON control file for daemon/live loop
  --snap-on-patch <path.png>     Re-render on dev reload/tweak changes
  --headless-help                Show this help text and exit 0"
}

/// Runs headless CLI from process args, returning the desired process exit code.
pub fn run_cli(
    windows: Vec<WindowSpec>,
    scenes: Vec<SceneSpec>,
    bridge: Option<WindowBridge>,
) -> i32 {
    let raw_args: Vec<String> = std::env::args().collect();
    match run_cli_with_args(raw_args, windows, scenes, bridge) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("mara headless error: {err}");
            match err {
                HeadlessError::Lint(_) => 1,
                _ => 2,
            }
        }
    }
}

/// Testable entry point taking explicit args.
pub fn run_cli_with_args(
    raw_args: Vec<String>,
    windows: Vec<WindowSpec>,
    scenes: Vec<SceneSpec>,
    bridge: Option<WindowBridge>,
) -> Result<i32, HeadlessError> {
    let cli = CliArgs::parse(raw_args)?;
    if cli.help {
        println!("{}", help_text());
        return Ok(0);
    }

    if cli.list_scenes {
        if cli.json {
            let mut w = JsonWriter::pretty();
            w.begin_array();
            for s in &scenes {
                w.str(&s.name);
            }
            w.end_array();
            println!("{}", w.finish());
        } else {
            for s in &scenes {
                println!("{}", s.name);
            }
        }
        return Ok(0);
    }

    let config = HeadlessConfig {
        backend: cli.backend,
        verify_damage: cli.effective_verify_damage(),
        verify_gpu: cli.verify_gpu,
        gpu_tolerance: cli.gpu_tolerance,
        fps: cli.fps,
        desktop_bg: cli.desktop_bg,
        crop_test_id: cli.crop.clone(),
        pointer_overlay: cli.pointer,
        keys_overlay: cli.keys,
        even_crop: cli.video.is_some(),
    };

    let mut session = HeadlessSession::with_default_clock(config);
    if let Some(b) = bridge {
        session.set_window_bridge(b);
    }
    let mount_opts = cli.mount_options();
    let clock = session.clock();

    if let Some(scene_name) = &cli.scene {
        let spec = scenes
            .into_iter()
            .find(|s| s.name == *scene_name)
            .ok_or_else(|| HeadlessError::InvalidArg(format!("unknown scene {scene_name:?}")))?;
        let target = (spec.mount)(clock, &mount_opts);
        session.add_window(None, target)?;
    } else {
        for spec in windows {
            let target = (spec.mount)(clock.clone(), &mount_opts);
            session.add_window(None, target)?;
        }
    }

    if session.window_count() == 0 {
        return Err(HeadlessError::InvalidArg(
            "application has no windows or matching scene".into(),
        ));
    }

    if cli.list_windows {
        let list = session.list_windows();
        if cli.json {
            let mut w = JsonWriter::pretty();
            w.begin_array();
            for (idx, id, title, size, scale) in list {
                w.begin_object();
                w.key("index");
                w.u64(idx as u64);
                w.key("id");
                w.u64(id);
                w.key("title");
                w.str(&title);
                w.key("width");
                w.f32(size.width);
                w.key("height");
                w.f32(size.height);
                w.key("scale");
                w.f32(scale);
                w.end_object();
            }
            w.end_array();
            println!("{}", w.finish());
        } else {
            for (idx, _id, title, size, scale) in list {
                println!("{idx}: {title} ({}x{} @ {scale}x)", size.width, size.height);
            }
        }
        return Ok(0);
    }

    let target_win = match &cli.window {
        Some(sel) => session.resolve_window(sel)?,
        None => 0,
    };

    if cli.daemon {
        return crate::daemon::run_daemon(&mut session, target_win, cli.control.as_deref())
            .map(|()| 0);
    }
    if let Some(patch_path) = &cli.snap_on_patch {
        return crate::daemon::run_snap_on_patch(
            &mut session,
            target_win,
            patch_path,
            cli.control.as_deref(),
        )
        .map(|()| 0);
    }

    // Wire filmstrip, video encoder, and JSONL trace collectors when requested.
    let strip_state: Option<std::rc::Rc<std::cell::RefCell<crate::strip::StripCollector>>> =
        cli.strip.as_ref().map(|_| {
            std::rc::Rc::new(std::cell::RefCell::new(crate::strip::StripCollector::new(
                cli.every,
            )))
        });
    let video_fps = cli.video_fps.unwrap_or(cli.fps);
    let video_state: Option<std::rc::Rc<std::cell::RefCell<crate::video::VideoEncoder>>> =
        if let Some(video_path) = &cli.video {
            let base = session.output_pixels(target_win)?;
            let enc = crate::video::VideoEncoder::start(crate::video::VideoConfig {
                path: video_path.clone(),
                width: base.width,
                height: base.height,
                video_fps,
                seekable: cli.seekable,
            })?;
            Some(std::rc::Rc::new(std::cell::RefCell::new(enc)))
        } else {
            None
        };
    let trace_state: Option<std::rc::Rc<std::cell::RefCell<crate::video::TraceWriter>>> =
        if let Some(trace_path) = &cli.trace {
            let tw = crate::video::TraceWriter::create(trace_path)?;
            Some(std::rc::Rc::new(std::cell::RefCell::new(tw)))
        } else {
            None
        };

    if strip_state.is_some() || video_state.is_some() || trace_state.is_some() {
        let strip_cb = strip_state.clone();
        let video_cb = video_state.clone();
        let trace_cb = trace_state.clone();
        let draw_ptr = cli.pointer;
        let draw_keys = cli.keys;
        let scale = session.scale(target_win);
        session.set_frame_sink(Some(Box::new(move |rec| {
            if rec.window != target_win {
                return Ok(());
            }
            if let Some(tw) = &trace_cb {
                tw.borrow_mut().write_frame(rec)?;
            }
            if strip_cb.is_some() || video_cb.is_some() {
                let cropped = if let Some(rect) = rec.crop_rect {
                    rec.pixels.crop(rect)
                } else {
                    rec.pixels.clone()
                };
                let overlaid = if draw_ptr || draw_keys {
                    crate::strip::apply_overlays(
                        &cropped,
                        rec.crop_rect,
                        rec.pointer,
                        rec.key_badge,
                        scale,
                        draw_ptr,
                        draw_keys,
                    )
                } else {
                    cropped
                };
                if let Some(s) = &strip_cb {
                    s.borrow_mut().push(&overlaid);
                }
                if let Some(v) = &video_cb {
                    v.borrow_mut().push(&overlaid)?;
                }
            }
            Ok(())
        })));
        session.emit_current_frame_to_sink(target_win)?;
    }

    if let Some(script_path) = &cli.script {
        let script = Script::load(script_path)?;
        run_script(&mut session, &script, target_win)?;
    }

    if let Some(at) = cli.at {
        session.advance_to(Duration::from_secs_f64(at));
    }
    if let Some(frames) = cli.frames {
        session.step_frames(frames)?;
    }
    let mut idle_frame = None;
    if let Some(idle_secs) = cli.until_idle {
        let max_secs = cli.max_duration.unwrap_or(30.0);
        let (_end_ms, first_idle) = session.run_until_idle(
            target_win,
            Duration::from_secs_f64(idle_secs),
            Duration::from_secs_f64(max_secs),
        )?;
        idle_frame = first_idle;
    } else if cli.settle {
        session.settle(target_win)?;
    }

    session.set_frame_sink(None);
    if let (Some(strip_path), Some(collector)) = (&cli.strip, strip_state) {
        collector.borrow().save(strip_path)?;
    }
    let video_frames = if let Some(v_rc) = video_state {
        let enc = std::rc::Rc::try_unwrap(v_rc)
            .map_err(|_| HeadlessError::Video("internal video encoder still borrowed".into()))?
            .into_inner();
        Some(enc.finish()?)
    } else {
        None
    };
    if let Some(t_rc) = trace_state {
        t_rc.borrow_mut().flush()?;
    }
    if let Some(clip_path) = &cli.clip_out {
        let px = session.output_pixels(target_win)?;
        let (p50, p95) = session.render_percentiles();
        crate::video::write_clip_sidecar(
            clip_path,
            &crate::video::ClipMetadata {
                width: px.width,
                height: px.height,
                scale: session.scale(target_win),
                fps: cli.fps,
                video_fps,
                frames: video_frames.unwrap_or_else(|| session.frame_count(target_win)),
                duration_ms: session.elapsed_ms(),
                crop: session.crop_rect(target_win),
                marks: session.marks().to_vec(),
                idle_frame,
                render_p50_ms: p50,
                render_p95_ms: p95,
            },
        )?;
    }

    let mut exit_code = 0;

    if let Some(snap_path) = &cli.snap {
        session.save_png(target_win, snap_path)?;
        if let Some(diff) = session.last_gpu_diff() {
            println!(
                "gpu-verify: {} {}x{} mismatched={} max_delta={} tolerance={}",
                diff.adapter,
                diff.width,
                diff.height,
                diff.mismatched,
                diff.max_delta,
                diff.tolerance
            );
            if diff.max_delta > diff.tolerance {
                return Err(HeadlessError::Gpu(format!(
                    "GPU verify failed: max_delta {} > tolerance {} ({} mismatched pixels)",
                    diff.max_delta, diff.tolerance, diff.mismatched
                )));
            }
        }
    } else if cli.verify_gpu {
        let diff = session.verify_gpu(target_win, cli.gpu_tolerance)?;
        println!(
            "gpu-verify: {} {}x{} mismatched={} max_delta={} tolerance={}",
            diff.adapter, diff.width, diff.height, diff.mismatched, diff.max_delta, diff.tolerance
        );
        if diff.max_delta > diff.tolerance {
            return Err(HeadlessError::Gpu(format!(
                "GPU verify failed: max_delta {} > tolerance {} ({} mismatched pixels)",
                diff.max_delta, diff.tolerance, diff.mismatched
            )));
        }
    }

    if let Some(tree_path) = &cli.tree {
        let text = if cli.tree_format.eq_ignore_ascii_case("text") {
            session.tree_text(target_win)?
        } else {
            session.tree_json(target_win, true)?
        };
        write_out(tree_path, &text)?;
    }

    if cli.lint || cli.lint_json.is_some() {
        let report = session.lint(target_win)?;
        if let Some(json_path) = &cli.lint_json {
            let json = lint_to_json(&report, true);
            write_out(json_path, &json)?;
        }
        if cli.lint {
            print!("{report}");
            if !report.is_clean() {
                exit_code = 1;
            }
        }
    }

    Ok(exit_code)
}

fn write_out(path: &PathBuf, text: &str) -> Result<(), HeadlessError> {
    if path.as_os_str() == "-" {
        println!("{text}");
    } else {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                HeadlessError::Io(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        std::fs::write(path, text)
            .map_err(|e| HeadlessError::Io(format!("failed to write {}: {e}", path.display())))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_trigger_flags() {
        assert!(has_headless_args([
            OsString::from("app"),
            OsString::from("--snap"),
            OsString::from("out.png"),
        ]));
        assert!(has_headless_args([
            OsString::from("app"),
            OsString::from("--snap=out.png"),
        ]));
        assert!(!has_headless_args([
            OsString::from("app"),
            OsString::from("--other-flag"),
        ]));
    }

    #[test]
    fn parses_core_flags() {
        let cli = CliArgs::parse([
            "app".into(),
            "--snap".into(),
            "a.png".into(),
            "--size".into(),
            "1280x720".into(),
            "--scale=2".into(),
            "--color-scheme".into(),
            "dark".into(),
            "--backend".into(),
            "gpu-sw".into(),
            "--test-fonts".into(),
            "--lint".into(),
            "--verify-gpu".into(),
            "--gpu-tolerance".into(),
            "4".into(),
        ])
        .expect("parse");
        assert_eq!(cli.snap, Some(PathBuf::from("a.png")));
        assert_eq!(cli.size, Some(Size::new(1280.0, 720.0)));
        assert_eq!(cli.scale, Some(2.0));
        assert_eq!(cli.color_scheme, Some(ColorScheme::Dark));
        assert_eq!(cli.backend, Backend::GpuSw);
        assert!(cli.test_fonts);
        assert!(cli.lint);
        assert!(cli.verify_gpu);
        assert_eq!(cli.gpu_tolerance, 4);
    }
}
