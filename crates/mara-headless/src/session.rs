//! Multi-window headless session driver with fake clock, CPU + optional GPU
//! rendering, damage verification, GPU parity check, popups, and linting.

use crate::target::HeadlessTarget;
use mara_cpu::{CpuRenderer, Damage, Target as CpuTarget, shift};
use mara_scene::host::{HostRequest, Wakeup};
use mara_scene::{DamageTracker, Update};
use mara_testing::keys::{char_key_code, parse_shortcut};
use mara_testing::popups::PopupScreens;
use mara_testing::query::{find_all, resolve_one};
use mara_testing::tree::format_tree;
use mara_testing::{LintConfig, LintReport, Pixels, Query};
use mara_types::{
    Color, ColorScheme, ImeEvent, IntRect, Key, KeyEvent, KeyState, Modifiers, Point,
    PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, SharedStr, Size,
    WheelDelta, WindowEvent,
};
use mara_ui::UiStats;
use std::cell::Cell;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

const SETTLE_HORIZON: Duration = Duration::from_secs(5);
const SETTLE_MAX_FRAMES: usize = 600;
const SETTLE_MAX_TIME: Duration = Duration::from_secs(10);

/// Rendering backend selected for headless output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    #[default]
    Cpu,
    Gpu,
    GpuSw,
}

impl Backend {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "cpu" => Ok(Self::Cpu),
            "gpu" | "gpu-hw" | "hw" => Ok(Self::Gpu),
            "gpu-sw" | "sw" | "software" => Ok(Self::GpuSw),
            other => Err(format!(
                "invalid backend {other:?} (expected cpu, gpu, or gpu-sw)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::GpuSw => "gpu-sw",
        }
    }
}

/// Configuration for a [`HeadlessSession`].
#[derive(Clone, Debug)]
pub struct HeadlessConfig {
    pub backend: Backend,
    pub verify_damage: bool,
    pub verify_gpu: bool,
    pub gpu_tolerance: u8,
    pub fps: f64,
    pub desktop_bg: Option<Color>,
    pub crop_test_id: Option<String>,
    pub pointer_overlay: bool,
    pub keys_overlay: bool,
    pub even_crop: bool,
}

impl Default for HeadlessConfig {
    fn default() -> Self {
        Self {
            backend: Backend::Cpu,
            verify_damage: true,
            verify_gpu: false,
            gpu_tolerance: 2,
            fps: 60.0,
            desktop_bg: None,
            crop_test_id: None,
            pointer_overlay: false,
            keys_overlay: false,
            even_crop: false,
        }
    }
}

/// Result of comparing CPU and GPU renders of the same frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuDiff {
    pub width: u32,
    pub height: u32,
    pub mismatched: usize,
    pub max_delta: u8,
    pub tolerance: u8,
    pub first_diff: Option<(u32, u32, [u8; 4], [u8; 4])>,
    pub adapter: String,
}

/// Per-frame metadata delivered to capture/trace sinks.
#[derive(Clone, Debug)]
pub struct FrameRecord<'a> {
    pub window: usize,
    pub frame: u64,
    pub time_ms: f64,
    pub damage: &'a Damage,
    pub wakeup: Wakeup,
    pub stats: UiStats,
    pub pointer: Point,
    pub key_badge: Option<&'a str>,
    pub render_ms: f64,
    pub pixels: &'a Pixels,
    pub crop_rect: Option<IntRect>,
}

/// Optional callback invoked after every rendered frame (used by strip, video, and trace).
pub type FrameSink = Box<dyn FnMut(&FrameRecord<'_>) -> Result<(), crate::HeadlessError>>;

/// Pending dynamic window operations `(opened, closed_ids)`.
pub type PendingWindowOps = (Vec<(u64, Box<dyn HeadlessTarget>)>, Vec<u64>);

/// Callback draining dynamic window open/close requests.
pub type WindowDrainFn = Box<dyn FnMut(&Rc<Cell<Instant>>) -> PendingWindowOps>;

/// Dynamic window open/close bridge hooked by `mara::App::headless`.
pub struct WindowBridge {
    pub drain: WindowDrainFn,
}

impl std::fmt::Debug for WindowBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowBridge").finish_non_exhaustive()
    }
}

struct WindowSlot {
    id: u64,
    target: Box<dyn HeadlessTarget>,
    pointer: Point,
    modifiers: Modifiers,
    pixels: Pixels,
    damage_tracker: DamageTracker,
    damage_renderer: CpuRenderer,
    full_renderer: CpuRenderer,
    popups: PopupScreens,
    requests: Vec<HostRequest>,
    clipboard: Option<String>,
    last_damage: Damage,
    frame_count: u64,
    crop_rect: Option<IntRect>,
    last_key_badge: Option<(String, Instant)>,
    #[cfg(feature = "gpu")]
    gpu_canvas: Option<mara_gpu::Canvas>,
}

impl WindowSlot {
    fn new(id: u64, target: Box<dyn HeadlessTarget>) -> Self {
        Self {
            id,
            target,
            pointer: Point::ZERO,
            modifiers: Modifiers::NONE,
            pixels: Pixels::empty(),
            damage_tracker: DamageTracker::new(),
            damage_renderer: CpuRenderer::new(),
            full_renderer: CpuRenderer::new(),
            popups: PopupScreens::default(),
            requests: Vec::new(),
            clipboard: None,
            last_damage: Damage::Full,
            frame_count: 0,
            crop_rect: None,
            last_key_badge: None,
            #[cfg(feature = "gpu")]
            gpu_canvas: None,
        }
    }

    fn drain_requests(&mut self) {
        let reqs = self.target.take_requests();
        for req in reqs {
            match &req {
                HostRequest::WriteClipboard(text) => {
                    self.clipboard = Some(text.to_string());
                }
                HostRequest::SetTitle(title) => {
                    self.target.set_title_cache(title.as_str());
                }
                _ => {}
            }
            self.requests.push(req);
        }
    }
}

/// Multi-window headless session driving Mara views on a deterministic fake clock.
pub struct HeadlessSession {
    clock: Rc<Cell<Instant>>,
    start_instant: Instant,
    config: HeadlessConfig,
    windows: Vec<WindowSlot>,
    next_window_id: u64,
    marks: Vec<(String, f64, u64)>,
    render_times_ms: Vec<f64>,
    last_gpu_diff: Option<GpuDiff>,
    frame_sink: Option<FrameSink>,
    window_bridge: Option<WindowBridge>,
    #[cfg(feature = "gpu")]
    gpu: Option<mara_gpu::Gpu>,
    #[cfg(feature = "gpu")]
    last_gpu_window: Option<u64>,
}

impl std::fmt::Debug for HeadlessSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeadlessSession")
            .field("window_count", &self.windows.len())
            .field("backend", &self.config.backend)
            .field("verify_damage", &self.config.verify_damage)
            .field("marks", &self.marks.len())
            .finish_non_exhaustive()
    }
}

impl HeadlessSession {
    /// Creates a new headless session sharing `clock` across all mounted windows.
    pub fn new(clock: Rc<Cell<Instant>>, config: HeadlessConfig) -> Self {
        let start_instant = clock.get();
        Self {
            clock,
            start_instant,
            config,
            windows: Vec::new(),
            next_window_id: 1,
            marks: Vec::new(),
            render_times_ms: Vec::new(),
            last_gpu_diff: None,
            frame_sink: None,
            window_bridge: None,
            #[cfg(feature = "gpu")]
            gpu: None,
            #[cfg(feature = "gpu")]
            last_gpu_window: None,
        }
    }

    /// Creates a session with a fresh fake clock starting at `Instant::now()`.
    pub fn with_default_clock(config: HeadlessConfig) -> Self {
        Self::new(Rc::new(Cell::new(Instant::now())), config)
    }

    /// Returns the shared fake clock handle (inject into `UiConfig::clock`).
    pub fn clock(&self) -> Rc<Cell<Instant>> {
        self.clock.clone()
    }

    /// Current session configuration.
    pub fn config(&self) -> &HeadlessConfig {
        &self.config
    }

    /// Attaches a dynamic window bridge so `open_window()`/`close_window()` work headlessly.
    pub fn set_window_bridge(&mut self, bridge: WindowBridge) {
        self.window_bridge = Some(bridge);
    }

    /// Attaches a per-frame capture/trace callback.
    pub fn set_frame_sink(&mut self, sink: Option<FrameSink>) {
        self.frame_sink = sink;
    }

    /// Mounts a window target into the session and renders its first frame.
    pub fn add_window(
        &mut self,
        id: Option<u64>,
        target: Box<dyn HeadlessTarget>,
    ) -> Result<usize, crate::HeadlessError> {
        let wid = id.unwrap_or_else(|| {
            let assigned = self.next_window_id;
            self.next_window_id += 1;
            assigned
        });
        if wid >= self.next_window_id {
            self.next_window_id = wid + 1;
        }
        let idx = self.windows.len();
        self.windows.push(WindowSlot::new(wid, target));
        self.windows[idx].drain_requests();
        self.render_window(idx)?;
        self.drain_window_bridge()?;
        Ok(idx)
    }

    /// Number of currently mounted windows.
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// Lists `(index, id, title, logical_size, scale)` for all mounted windows.
    pub fn list_windows(&self) -> Vec<(usize, u64, String, Size, f32)> {
        self.windows
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let (size, scale) = w.target.ui().viewport();
                (i, w.id, w.target.title().to_string(), size, scale)
            })
            .collect()
    }

    /// Resolves a window selector (0-based integer index or exact title).
    pub fn resolve_window(&self, selector: &str) -> Result<usize, crate::HeadlessError> {
        if let Ok(idx) = selector.parse::<usize>()
            && idx < self.windows.len()
        {
            return Ok(idx);
        }
        if let Some((idx, _)) = self
            .windows
            .iter()
            .enumerate()
            .find(|(_, w)| w.target.title() == selector)
        {
            return Ok(idx);
        }
        Err(crate::HeadlessError::InvalidArg(format!(
            "no window matches {selector:?} ({} open)",
            self.windows.len()
        )))
    }

    /// Current virtual clock instant.
    pub fn now(&self) -> Instant {
        self.clock.get()
    }

    /// Elapsed virtual time since session creation.
    pub fn elapsed(&self) -> Duration {
        self.clock
            .get()
            .saturating_duration_since(self.start_instant)
    }

    /// Elapsed virtual time in milliseconds.
    pub fn elapsed_ms(&self) -> f64 {
        self.elapsed().as_secs_f64() * 1000.0
    }

    /// Nominal frame duration from `--fps`.
    pub fn frame_step(&self) -> Duration {
        let fps = self.config.fps.max(1.0);
        Duration::from_secs_f64(1.0 / fps)
    }

    /// Frame count rendered for `win`.
    pub fn frame_count(&self, win: usize) -> u64 {
        self.windows.get(win).map_or(0, |w| w.frame_count)
    }

    /// Wakeup state of `win`.
    pub fn wakeup(&self, win: usize) -> Wakeup {
        self.windows
            .get(win)
            .map_or(Wakeup::Idle, |w| w.target.next_wakeup())
    }

    /// Last rendered pixels of `win` (before desktop composite or crop).
    pub fn pixels(&self, win: usize) -> Result<&Pixels, crate::HeadlessError> {
        Ok(&self.win(win)?.pixels)
    }

    /// Pointer position in `win` logical coordinates.
    pub fn pointer_pos(&self, win: usize) -> Point {
        self.windows.get(win).map_or(Point::ZERO, |w| w.pointer)
    }

    /// Recorded marks `(label, time_ms, frame)`.
    pub fn marks(&self) -> &[(String, f64, u64)] {
        &self.marks
    }

    /// Records a named mark at the current virtual timestamp and frame 0 count.
    pub fn record_mark(&mut self, label: String) {
        let frame = self.windows.first().map_or(0, |w| w.frame_count);
        self.marks.push((label, self.elapsed_ms(), frame));
    }

    /// Last GPU comparison result (if `--verify-gpu` ran).
    pub fn last_gpu_diff(&self) -> Option<&GpuDiff> {
        self.last_gpu_diff.as_ref()
    }

    /// Returns `(p50_ms, p95_ms)` CPU render timings collected across frames.
    pub fn render_percentiles(&self) -> (f64, f64) {
        if self.render_times_ms.is_empty() {
            return (0.0, 0.0);
        }
        let mut sorted = self.render_times_ms.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let p50 = sorted[(sorted.len() - 1) * 50 / 100];
        let p95 = sorted[(sorted.len() - 1) * 95 / 100];
        (p50, p95)
    }

    /// Immutable access to the underlying `Ui` for `win`.
    pub fn ui(&self, win: usize) -> Result<&mara_ui::Ui, crate::HeadlessError> {
        Ok(self.win(win)?.target.ui())
    }

    /// Mutable access to the underlying `Ui` for `win`.
    pub fn ui_mut(&mut self, win: usize) -> Result<&mut mara_ui::Ui, crate::HeadlessError> {
        Ok(self.win_mut(win)?.target.ui_mut())
    }

    /// Host requests emitted by `win` since creation or `clear_requests`.
    pub fn requests(&self, win: usize) -> Result<&[HostRequest], crate::HeadlessError> {
        Ok(&self.win(win)?.requests)
    }

    /// Latest clipboard write in `win`.
    pub fn clipboard(&self, win: usize) -> Result<Option<&str>, crate::HeadlessError> {
        Ok(self.win(win)?.clipboard.as_deref())
    }

    /// Returns locked crop rect for `win`, if `--crop` is configured.
    pub fn crop_rect(&self, win: usize) -> Option<IntRect> {
        self.windows.get(win).and_then(|w| w.crop_rect)
    }

    /// Polls `dev_poll()` across all open windows. Returns `true` if any changed.
    pub fn poll_dev(&mut self) -> bool {
        let mut changed = false;
        for w in &mut self.windows {
            if w.target.dev_poll() {
                changed = true;
            }
        }
        changed
    }

    /// Composes the final image for `win`: desktop background + popups (if requested),
    /// software pointer/key overlays, and locked `--crop` rect.
    pub fn output_pixels(&self, win: usize) -> Result<Pixels, crate::HeadlessError> {
        let slot = self.win(win)?;
        let mut out = if let Some(bg) = self.config.desktop_bg {
            slot.popups.composite(&slot.pixels, bg).0
        } else {
            slot.pixels.clone()
        };
        if let Some(rect) = slot.crop_rect {
            out = out.crop(rect);
        }
        if self.config.pointer_overlay || self.config.keys_overlay {
            let (_, scale) = slot.target.ui().viewport();
            let now = self.clock.get();
            let badge = slot.last_key_badge.as_ref().and_then(|(label, at)| {
                (now.saturating_duration_since(*at) <= Duration::from_secs(1))
                    .then_some(label.as_str())
            });
            out = crate::strip::apply_overlays(
                &out,
                slot.crop_rect,
                slot.pointer,
                badge,
                scale,
                self.config.pointer_overlay,
                self.config.keys_overlay,
            );
        }
        Ok(out)
    }

    /// Saves `win`'s output pixels (or GPU-rendered pixels when backend is GPU) as RGBA PNG.
    pub fn save_png(&mut self, win: usize, path: &Path) -> Result<(), crate::HeadlessError> {
        let out = self.render_final_pixels(win)?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                crate::HeadlessError::Io(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        out.save(path).map_err(crate::HeadlessError::Io)
    }

    /// Produces a final pixel buffer using the selected backend, running `--verify-gpu` if enabled.
    pub fn render_final_pixels(&mut self, win: usize) -> Result<Pixels, crate::HeadlessError> {
        match self.config.backend {
            Backend::Cpu => {
                if self.config.verify_gpu {
                    let _ = self.verify_gpu(win, self.config.gpu_tolerance)?;
                }
                self.output_pixels(win)
            }
            Backend::Gpu | Backend::GpuSw => {
                if self.config.verify_gpu {
                    let _ = self.verify_gpu(win, self.config.gpu_tolerance)?;
                }
                let gpu_pixels = self.render_window_gpu(win, self.config.backend)?;
                let mut out = if let Some(bg) = self.config.desktop_bg {
                    self.win(win)?.popups.composite(&gpu_pixels, bg).0
                } else {
                    gpu_pixels
                };
                let slot = self.win(win)?;
                if let Some(rect) = slot.crop_rect {
                    out = out.crop(rect);
                }
                if self.config.pointer_overlay || self.config.keys_overlay {
                    let (_, scale) = slot.target.ui().viewport();
                    let now = self.clock.get();
                    let badge = slot.last_key_badge.as_ref().and_then(|(label, at)| {
                        (now.saturating_duration_since(*at) <= Duration::from_secs(1))
                            .then_some(label.as_str())
                    });
                    out = crate::strip::apply_overlays(
                        &out,
                        slot.crop_rect,
                        slot.pointer,
                        badge,
                        scale,
                        self.config.pointer_overlay,
                        self.config.keys_overlay,
                    );
                }
                Ok(out)
            }
        }
    }

    /// Renders `win` on both CPU and GPU and compares them within `tolerance`.
    pub fn verify_gpu(
        &mut self,
        win: usize,
        tolerance: u8,
    ) -> Result<GpuDiff, crate::HeadlessError> {
        #[cfg(not(feature = "gpu"))]
        {
            let _ = (win, tolerance);
            Err(crate::HeadlessError::Gpu(
                "GPU rendering requires building with the `gpu` feature".into(),
            ))
        }
        #[cfg(feature = "gpu")]
        {
            let backend = match self.config.backend {
                Backend::Cpu => Backend::GpuSw,
                other => other,
            };
            let cpu_pixels = self.win(win)?.pixels.clone();
            let adapter = self.ensure_gpu(backend)?;
            let gpu_pixels = self.render_window_gpu(win, backend)?;
            let (mismatched, max_delta, first_diff) =
                Pixels::compare_buffers(&cpu_pixels, &gpu_pixels, tolerance);
            let diff = GpuDiff {
                width: cpu_pixels.width,
                height: cpu_pixels.height,
                mismatched,
                max_delta,
                tolerance,
                first_diff,
                adapter,
            };
            self.last_gpu_diff = Some(diff.clone());
            Ok(diff)
        }
    }

    #[cfg(feature = "gpu")]
    fn ensure_gpu(&mut self, backend: Backend) -> Result<String, crate::HeadlessError> {
        if let Some(gpu) = &self.gpu {
            return Ok(gpu.description());
        }
        let adapter = match backend {
            Backend::Gpu => mara_gpu::Adapter::Hardware,
            Backend::GpuSw | Backend::Cpu => mara_gpu::Adapter::Software,
        };
        let gpu = mara_gpu::Gpu::headless(adapter)
            .map_err(|e| crate::HeadlessError::Gpu(e.to_string()))?;
        let desc = gpu.description();
        self.gpu = Some(gpu);
        self.last_gpu_window = None;
        Ok(desc)
    }

    #[cfg(not(feature = "gpu"))]
    fn render_window_gpu(
        &mut self,
        _win: usize,
        _backend: Backend,
    ) -> Result<Pixels, crate::HeadlessError> {
        Err(crate::HeadlessError::Gpu(
            "GPU rendering requires building with the `gpu` feature".into(),
        ))
    }

    #[cfg(feature = "gpu")]
    fn render_window_gpu(
        &mut self,
        win: usize,
        backend: Backend,
    ) -> Result<Pixels, crate::HeadlessError> {
        let _ = self.ensure_gpu(backend)?;
        let now = self.clock.get();
        let slot = &mut self.windows[win];
        let wid = slot.id;
        let gpu = self.gpu.as_mut().expect("gpu initialized");
        // Every Ui numbers FontIds from 0; trim the shared GPU glyph cache when
        // switching windows so glyphs never collide across windows/scenes.
        if self.last_gpu_window != Some(wid) {
            gpu.trim();
            self.last_gpu_window = Some(wid);
        }
        // 3D scenes show only where the graphics card paints.
        #[cfg(feature = "3d")]
        if slot.gpu_canvas.is_none() {
            use mara_scene::host::WindowContent;
            let card = mara_types::WindowEvent::GraphicsCard(true);
            let _ = slot.target.ui_mut().handle(card);
        }
        let canvas = slot
            .gpu_canvas
            .get_or_insert_with(mara_gpu::Canvas::default);
        let frame = slot.target.frame(now);
        let (width, height) = frame.scene.size;
        if width == 0 || height == 0 {
            return Ok(Pixels::empty());
        }
        gpu.render(canvas, frame.scene, Damage::Full, frame.glyphs)
            .map_err(|e| crate::HeadlessError::Gpu(e.to_string()))?;
        let data = gpu
            .read(canvas)
            .map_err(|e| crate::HeadlessError::Gpu(e.to_string()))?;
        Ok(Pixels::from_raw(width, height, data))
    }

    /// Formats `win`'s element tree as readable text.
    pub fn tree_text(&self, win: usize) -> Result<String, crate::HeadlessError> {
        Ok(format_tree(self.win(win)?.target.ui(), &[]))
    }

    /// Formats `win`'s element tree as structured JSON.
    pub fn tree_json(&self, win: usize, pretty: bool) -> Result<String, crate::HeadlessError> {
        let slot = self.win(win)?;
        Ok(crate::tree_json::tree_to_json(
            win,
            slot.target.title(),
            slot.target.ui(),
            slot.frame_count,
            self.elapsed_ms(),
            slot.target.next_wakeup(),
            pretty,
        ))
    }

    /// Runs `mara-testing`'s visual lint rules against `win`'s last rendered frame.
    pub fn lint(&self, win: usize) -> Result<LintReport, crate::HeadlessError> {
        let slot = self.win(win)?;
        Ok(mara_testing::lint::run_lint_ui_with_popups(
            slot.target.ui(),
            slot.target.ui().scene(),
            slot.target.next_wakeup(),
            &slot.pixels,
            &slot.popups,
            &LintConfig::default(),
        ))
    }

    /// Finds the center logical coordinates of the first visible match for `query`, if any.
    pub fn try_target_center(&self, win: usize, query: &Query) -> Option<Point> {
        let ui = self.windows.get(win)?.target.ui();
        let id = find_all(ui, query).into_iter().next()?;
        ui.bounds(id).map(|r| r.center())
    }

    /// Resolves a unique visible match for `query` and returns its center.
    pub fn target_center(&self, win: usize, query: &Query) -> Result<Point, crate::HeadlessError> {
        let ui = self.win(win)?.target.ui();
        let matches = find_all(ui, query);
        if matches.is_empty() {
            return Err(crate::HeadlessError::Query(format!(
                "query {query} matched no visible elements"
            )));
        }
        let id = resolve_one(ui, query);
        ui.bounds(id)
            .map(|r| r.center())
            .ok_or_else(|| crate::HeadlessError::Query(format!("element {query} has no bounds")))
    }

    /// Advances the clock by one frame step and renders all windows.
    pub fn step_frame(&mut self) {
        let next = self.clock.get() + self.frame_step();
        self.clock.set(next);
        let _ = self.render_all();
    }

    /// Advances the clock by `duration`, stepping animation frames at configured FPS.
    pub fn advance(&mut self, duration: Duration) {
        let target = self.clock.get() + duration;
        let step = self.frame_step();
        if duration.is_zero() {
            for i in 0..self.windows.len() {
                if self.windows[i].target.next_wakeup() != Wakeup::Idle {
                    let _ = self.render_window(i);
                }
            }
            return;
        }
        while self.clock.get() < target {
            let next_wake = self
                .windows
                .iter()
                .map(|w| w.target.next_wakeup())
                .fold(Wakeup::Idle, merge_wakeup);
            match next_wake {
                Wakeup::Idle => {
                    self.clock.set(target);
                    break;
                }
                Wakeup::NextFrame => {
                    self.clock.set((self.clock.get() + step).min(target));
                    let _ = self.render_all();
                }
                Wakeup::At(at) => {
                    if at <= target {
                        let soonest = self.clock.get() + Duration::from_millis(1);
                        self.clock.set(at.max(soonest).min(target));
                        let _ = self.render_all();
                    } else {
                        self.clock.set(target);
                        break;
                    }
                }
            }
        }
    }

    /// Advances the clock until virtual elapsed time reaches `target_elapsed`.
    pub fn advance_to(&mut self, target_elapsed: Duration) {
        let cur = self.elapsed();
        if target_elapsed > cur {
            self.advance(target_elapsed - cur);
        }
    }

    /// Steps exactly `count` frames at configured FPS, rendering every frame.
    pub fn step_frames(&mut self, count: usize) -> Result<(), crate::HeadlessError> {
        let step = self.frame_step();
        for _ in 0..count {
            self.clock.set(self.clock.get() + step);
            self.render_all()?;
        }
        Ok(())
    }

    /// Advances the clock until `win` (and any animating peer) becomes idle or beyond horizon.
    pub fn settle(&mut self, win: usize) -> Result<(), crate::HeadlessError> {
        let _ = self.win(win)?;
        let start = self.clock.get();
        let limit = start + SETTLE_MAX_TIME;
        let step = self.frame_step();
        for _ in 0..SETTLE_MAX_FRAMES {
            let wake = self.windows[win].target.next_wakeup();
            match wake {
                Wakeup::Idle => return Ok(()),
                Wakeup::NextFrame => {
                    let next = self.clock.get() + step;
                    if next > limit {
                        break;
                    }
                    self.clock.set(next);
                    self.render_all()?;
                }
                Wakeup::At(at) => {
                    let now = self.clock.get();
                    if at > now + SETTLE_HORIZON {
                        return Ok(());
                    }
                    let next = at.max(now + Duration::from_millis(1));
                    if next > limit {
                        break;
                    }
                    self.clock.set(next);
                    self.render_all()?;
                }
            }
        }
        Err(crate::HeadlessError::Timeout(format!(
            "window {win} did not settle within {SETTLE_MAX_FRAMES} frames / {}s (wakeup={:?})",
            SETTLE_MAX_TIME.as_secs(),
            self.windows[win].target.next_wakeup()
        )))
    }

    /// Drives frames until `idle_duration` passes uninterruptedly idle (capped by `max_duration`).
    pub fn run_until_idle(
        &mut self,
        win: usize,
        idle_duration: Duration,
        max_duration: Duration,
    ) -> Result<(f64, Option<u64>), crate::HeadlessError> {
        let _ = self.win(win)?;
        let step = self.frame_step();
        let start = self.clock.get();
        let hard_limit = start + max_duration;
        let mut idle_since: Option<Instant> = None;
        let mut idle_frame: Option<u64> = None;

        while self.clock.get() < hard_limit {
            let wake = self.windows[win].target.next_wakeup();
            if wake == Wakeup::Idle {
                let since = *idle_since.get_or_insert_with(|| {
                    idle_frame = Some(self.windows[win].frame_count);
                    self.clock.get()
                });
                if self.clock.get().saturating_duration_since(since) >= idle_duration {
                    return Ok((self.elapsed_ms(), idle_frame));
                }
            } else {
                idle_since = None;
                idle_frame = None;
            }
            self.clock.set((self.clock.get() + step).min(hard_limit));
            self.render_all()?;
        }
        Ok((self.elapsed_ms(), idle_frame))
    }

    /// Moves the pointer to logical `(x, y)` in `win`.
    pub fn move_to(&mut self, win: usize, x: f32, y: f32) -> Result<(), crate::HeadlessError> {
        let p = Point::new(x, y);
        self.win_mut(win)?.pointer = p;
        self.send_pointer(win, PointerEventKind::Move, p)?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Clicks logical `(x, y)` in `win` with the primary mouse button.
    pub fn click_at(&mut self, win: usize, x: f32, y: f32) -> Result<(), crate::HeadlessError> {
        let p = Point::new(x, y);
        let slot = self.win_mut(win)?;
        slot.target.ui_mut().reset_click_count();
        slot.pointer = p;
        self.send_pointer(win, PointerEventKind::Move, p)?;
        self.send_pointer(win, PointerEventKind::Down(PointerButton::Primary), p)?;
        self.send_pointer(win, PointerEventKind::Up(PointerButton::Primary), p)?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Double-clicks logical `(x, y)` in `win`.
    pub fn double_click_at(
        &mut self,
        win: usize,
        x: f32,
        y: f32,
    ) -> Result<(), crate::HeadlessError> {
        let p = Point::new(x, y);
        let slot = self.win_mut(win)?;
        slot.target.ui_mut().reset_click_count();
        slot.pointer = p;
        self.send_pointer(win, PointerEventKind::Move, p)?;
        for _ in 0..2 {
            self.send_pointer(win, PointerEventKind::Down(PointerButton::Primary), p)?;
            self.send_pointer(win, PointerEventKind::Up(PointerButton::Primary), p)?;
        }
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Right-clicks logical `(x, y)` in `win`.
    pub fn right_click_at(
        &mut self,
        win: usize,
        x: f32,
        y: f32,
    ) -> Result<(), crate::HeadlessError> {
        let p = Point::new(x, y);
        let slot = self.win_mut(win)?;
        slot.target.ui_mut().reset_click_count();
        slot.pointer = p;
        self.send_pointer(win, PointerEventKind::Move, p)?;
        self.send_pointer(win, PointerEventKind::Down(PointerButton::Secondary), p)?;
        self.send_pointer(win, PointerEventKind::Up(PointerButton::Secondary), p)?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Presses the primary button at `(x, y)`.
    pub fn pointer_down(&mut self, win: usize, x: f32, y: f32) -> Result<(), crate::HeadlessError> {
        let p = Point::new(x, y);
        self.win_mut(win)?.pointer = p;
        self.send_pointer(win, PointerEventKind::Move, p)?;
        self.send_pointer(win, PointerEventKind::Down(PointerButton::Primary), p)?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Releases the primary button at `(x, y)`.
    pub fn pointer_up(&mut self, win: usize, x: f32, y: f32) -> Result<(), crate::HeadlessError> {
        let p = Point::new(x, y);
        self.win_mut(win)?.pointer = p;
        self.send_pointer(win, PointerEventKind::Up(PointerButton::Primary), p)?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Drags from `start` to `end` in `steps` intermediate moves.
    pub fn drag(
        &mut self,
        win: usize,
        start: Point,
        end: Point,
        steps: u32,
    ) -> Result<(), crate::HeadlessError> {
        let steps = steps.max(1);
        let slot = self.win_mut(win)?;
        slot.target.ui_mut().reset_click_count();
        slot.pointer = start;
        self.send_pointer(win, PointerEventKind::Move, start)?;
        self.send_pointer(win, PointerEventKind::Down(PointerButton::Primary), start)?;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let p = Point::new(
                start.x + (end.x - start.x) * t,
                start.y + (end.y - start.y) * t,
            );
            self.win_mut(win)?.pointer = p;
            self.send_pointer(win, PointerEventKind::Move, p)?;
        }
        self.send_pointer(win, PointerEventKind::Up(PointerButton::Primary), end)?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Sends a wheel scroll at `(x, y)` in logical pixels (positive `dy` scrolls up).
    pub fn scroll_at(
        &mut self,
        win: usize,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> Result<(), crate::HeadlessError> {
        let p = Point::new(x, y);
        self.win_mut(win)?.pointer = p;
        self.send_pointer(win, PointerEventKind::Move, p)?;
        self.send_pointer(win, PointerEventKind::Wheel(WheelDelta::Pixels(dx, dy)), p)?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Presses and releases a keyboard shortcut (e.g. `"Ctrl+A"`, `"Shift+Tab"`).
    pub fn key(&mut self, win: usize, shortcut: &str) -> Result<(), crate::HeadlessError> {
        let spec = parse_shortcut(shortcut).map_err(crate::HeadlessError::InvalidArg)?;
        let now = self.clock.get();
        let prev_mods = self.win(win)?.modifiers;
        self.win_mut(win)?.last_key_badge = Some((shortcut.to_string(), now));
        self.send_event(win, WindowEvent::ModifiersChanged(spec.modifiers))?;
        let mut press = KeyEvent::new(
            spec.key.clone(),
            spec.code,
            KeyState::Pressed,
            spec.modifiers,
        );
        press.text = spec.text;
        self.send_event(win, WindowEvent::Key(press))?;
        let release = KeyEvent::new(spec.key, spec.code, KeyState::Released, spec.modifiers);
        self.send_event(win, WindowEvent::Key(release))?;
        self.send_event(win, WindowEvent::ModifiersChanged(prev_mods))?;
        self.win_mut(win)?.modifiers = prev_mods;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Types printable text character by character into the focused element of `win`.
    pub fn type_text(&mut self, win: usize, text: &str) -> Result<(), crate::HeadlessError> {
        let now = self.clock.get();
        if !text.is_empty() {
            self.win_mut(win)?.last_key_badge = Some((text.to_string(), now));
        }
        let base_mods = self.win(win)?.modifiers;
        for ch in text.chars() {
            let s = SharedStr::from(ch.to_string());
            let key = match ch {
                ' ' => Key::Space,
                '\n' | '\r' => Key::Enter,
                '\t' => Key::Tab,
                _ => Key::Character(s.clone()),
            };
            let code = char_key_code(ch);
            let mut mods = base_mods;
            if ch.is_ascii_uppercase() {
                mods.shift = true;
            }
            let mut press = KeyEvent::new(key.clone(), code, KeyState::Pressed, mods);
            press.text = Some(s);
            self.send_event(win, WindowEvent::Key(press))?;
            self.send_event(
                win,
                WindowEvent::Key(KeyEvent::new(key, code, KeyState::Released, mods)),
            )?;
        }
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Sends clipboard paste text to `win`.
    pub fn paste(&mut self, win: usize, text: &str) -> Result<(), crate::HeadlessError> {
        self.send_event(
            win,
            WindowEvent::ClipboardText(Some(SharedStr::from(text.to_owned()))),
        )?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Sends an IME preedit composition update to `win`.
    pub fn ime_preedit(
        &mut self,
        win: usize,
        text: &str,
        cursor: Option<Range<usize>>,
    ) -> Result<(), crate::HeadlessError> {
        self.send_event(
            win,
            WindowEvent::Ime(ImeEvent::Preedit(SharedStr::from(text.to_owned()), cursor)),
        )?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Commits IME composition text to `win`.
    pub fn ime_commit(&mut self, win: usize, text: &str) -> Result<(), crate::HeadlessError> {
        self.send_event(
            win,
            WindowEvent::Ime(ImeEvent::Commit(SharedStr::from(text.to_owned()))),
        )?;
        self.render_window(win)?;
        self.drain_window_bridge()
    }

    /// Resizes `win` in logical pixels and re-renders.
    pub fn resize(&mut self, win: usize, size: Size) -> Result<(), crate::HeadlessError> {
        self.send_event(win, WindowEvent::Resized(size))?;
        self.win_mut(win)?.crop_rect = None;
        self.render_window(win)
    }

    /// Updates the device scale factor of `win` and re-renders.
    pub fn set_scale(&mut self, win: usize, scale: f32) -> Result<(), crate::HeadlessError> {
        self.send_event(win, WindowEvent::ScaleFactorChanged(scale))?;
        self.win_mut(win)?.crop_rect = None;
        self.render_window(win)
    }

    /// Updates the color scheme of `win` and re-renders.
    pub fn set_color_scheme(
        &mut self,
        win: usize,
        scheme: ColorScheme,
    ) -> Result<(), crate::HeadlessError> {
        self.send_event(win, WindowEvent::ColorSchemeChanged(scheme))?;
        self.render_window(win)
    }

    /// Renders all currently mounted windows.
    pub fn render_all(&mut self) -> Result<(), crate::HeadlessError> {
        for i in 0..self.windows.len() {
            self.render_window(i)?;
        }
        self.drain_window_bridge()
    }

    /// Metadata for a frame record (used by trace/strip/video sinks).
    pub fn scale(&self, win: usize) -> f32 {
        self.windows
            .get(win)
            .map_or(1.0, |w| w.target.ui().viewport().1)
    }

    /// Exposes `last_damage` for `win`.
    pub fn last_damage(&self, win: usize) -> Option<&Damage> {
        self.windows.get(win).map(|w| &w.last_damage)
    }

    /// Exposes `FrameRecord` fields for the initial frame after mounting.
    pub fn emit_current_frame_to_sink(&mut self, win: usize) -> Result<(), crate::HeadlessError> {
        if self.frame_sink.is_none() || win >= self.windows.len() {
            return Ok(());
        }
        let now = self.clock.get();
        let slot = &self.windows[win];
        let key_badge = slot.last_key_badge.as_ref().and_then(|(label, at)| {
            (now.saturating_duration_since(*at) <= Duration::from_secs(1)).then_some(label.as_str())
        });
        let record = FrameRecord {
            window: win,
            frame: slot.frame_count,
            time_ms: now
                .saturating_duration_since(self.start_instant)
                .as_secs_f64()
                * 1000.0,
            damage: &slot.last_damage,
            wakeup: slot.target.next_wakeup(),
            stats: slot.target.ui().stats(),
            pointer: slot.pointer,
            key_badge,
            render_ms: self.render_times_ms.last().copied().unwrap_or(0.0),
            pixels: &slot.pixels,
            crop_rect: slot.crop_rect,
        };
        if let Some(sink) = &mut self.frame_sink {
            sink(&record)?;
        }
        Ok(())
    }

    /// Renders a single window by index using the CPU damage renderer (and damage verify if enabled).
    pub fn render_window(&mut self, win: usize) -> Result<(), crate::HeadlessError> {
        if win >= self.windows.len() {
            return Err(crate::HeadlessError::InvalidArg(format!(
                "window index {win} out of range ({} open)",
                self.windows.len()
            )));
        }
        let now = self.clock.get();
        let verify_damage = self.config.verify_damage;
        let crop_test_id = self.config.crop_test_id.clone();
        let even_crop = self.config.even_crop;
        let t_start = Instant::now();

        let slot = &mut self.windows[win];
        let frame = slot.target.frame(now);
        let (width, height) = frame.scene.size;
        let len = width as usize * height as usize;
        let mut update = slot.damage_tracker.update_scrolling(frame.scene);

        if (slot.pixels.width, slot.pixels.height) != (width, height) {
            slot.pixels = Pixels::from_raw(width, height, vec![0u32; len]);
            update = Update::repaint(Damage::Full);
        }

        if width > 0 && height > 0 {
            let mut target = CpuTarget::new(slot.pixels.raw_mut(), width, height);
            if update
                .moved
                .is_some_and(|moved| !shift(&mut target, &moved))
            {
                update = Update::repaint(Damage::Full);
            }
            slot.damage_renderer
                .render(frame.scene, &update.damage, frame.glyphs, &mut target);
            if verify_damage {
                let mut full = vec![0u32; len];
                slot.full_renderer.render(
                    frame.scene,
                    &Damage::Full,
                    frame.glyphs,
                    &mut CpuTarget::new(&mut full, width, height),
                );
                let full_px = Pixels::from_raw(width, height, full);
                let (mismatched, max_delta, first) =
                    Pixels::compare_buffers(&slot.pixels, &full_px, 0);
                if mismatched > 0 {
                    return Err(crate::HeadlessError::DamageMismatch(format!(
                        "damage render mismatch on window {win} frame {} ({width}x{height}): \
                         {mismatched} pixels differ (max delta {max_delta}), first={first:?}, \
                         damage={update:?}",
                        slot.frame_count
                    )));
                }
            }
        }
        let render_ms = t_start.elapsed().as_secs_f64() * 1000.0;
        self.render_times_ms.push(render_ms);

        slot.last_damage = update.changed();
        slot.frame_count += 1;
        slot.popups.render(slot.target.ui_mut(), verify_damage);
        slot.drain_requests();

        // Lock crop rectangle on first captured frame matching `crop_test_id`.
        if slot.crop_rect.is_none()
            && let Some(tid) = crop_test_id.as_deref()
            && let Some(id) = find_all(slot.target.ui(), &Query::test_id(tid))
                .into_iter()
                .next()
            && let Some(bounds) = slot.target.ui().bounds(id)
        {
            let (_, scale) = slot.target.ui().viewport();
            let x = (bounds.x * scale).floor() as i32;
            let y = (bounds.y * scale).floor() as i32;
            let mut w = (bounds.width * scale).ceil().max(1.0) as i32;
            let mut h = (bounds.height * scale).ceil().max(1.0) as i32;
            if even_crop {
                if w % 2 != 0 {
                    w += 1;
                }
                if h % 2 != 0 {
                    h += 1;
                }
            }
            slot.crop_rect = Some(IntRect::new(x, y, w, h));
        }

        // Expire key badge after 1.0 s virtual time.
        let key_badge = slot.last_key_badge.as_ref().and_then(|(label, at)| {
            if now.saturating_duration_since(*at) <= Duration::from_secs(1) {
                Some(label.as_str())
            } else {
                None
            }
        });

        if let Some(sink) = &mut self.frame_sink {
            let record = FrameRecord {
                window: win,
                frame: slot.frame_count,
                time_ms: self
                    .clock
                    .get()
                    .saturating_duration_since(self.start_instant)
                    .as_secs_f64()
                    * 1000.0,
                damage: &slot.last_damage,
                wakeup: slot.target.next_wakeup(),
                stats: slot.target.ui().stats(),
                pointer: slot.pointer,
                key_badge,
                render_ms,
                pixels: &slot.pixels,
                crop_rect: slot.crop_rect,
            };
            sink(&record)?;
        }

        Ok(())
    }

    fn drain_window_bridge(&mut self) -> Result<(), crate::HeadlessError> {
        let Some(mut bridge) = self.window_bridge.take() else {
            return Ok(());
        };
        let (opened, closed) = (bridge.drain)(&self.clock);
        self.window_bridge = Some(bridge);
        for cid in closed {
            self.windows.retain(|w| w.id != cid);
        }
        for (oid, target) in opened {
            let idx = self.windows.len();
            self.windows.push(WindowSlot::new(oid, target));
            self.windows[idx].drain_requests();
            self.render_window(idx)?;
        }
        Ok(())
    }

    fn send_event(&mut self, win: usize, event: WindowEvent) -> Result<(), crate::HeadlessError> {
        let slot = self.win_mut(win)?;
        if let WindowEvent::ModifiersChanged(m) = event {
            slot.modifiers = m;
        }
        slot.target.handle(event);
        slot.drain_requests();
        Ok(())
    }

    fn send_pointer(
        &mut self,
        win: usize,
        kind: PointerEventKind,
        position: Point,
    ) -> Result<(), crate::HeadlessError> {
        let (zoom, mods) = {
            let slot = self.win(win)?;
            (slot.target.ui().zoom(), slot.modifiers)
        };
        let scaled = Point::new(position.x * zoom, position.y * zoom);
        self.send_event(
            win,
            WindowEvent::Pointer(PointerEvent::new(
                PointerId::MOUSE,
                kind,
                PointerType::Mouse,
                scaled,
                mods,
            )),
        )
    }

    fn win(&self, idx: usize) -> Result<&WindowSlot, crate::HeadlessError> {
        self.windows.get(idx).ok_or_else(|| {
            crate::HeadlessError::InvalidArg(format!(
                "window index {idx} out of range ({} open)",
                self.windows.len()
            ))
        })
    }

    fn win_mut(&mut self, idx: usize) -> Result<&mut WindowSlot, crate::HeadlessError> {
        let len = self.windows.len();
        self.windows.get_mut(idx).ok_or_else(|| {
            crate::HeadlessError::InvalidArg(format!(
                "window index {idx} out of range ({len} open)"
            ))
        })
    }
}

fn merge_wakeup(a: Wakeup, b: Wakeup) -> Wakeup {
    match (a, b) {
        (Wakeup::NextFrame, _) | (_, Wakeup::NextFrame) => Wakeup::NextFrame,
        (Wakeup::At(x), Wakeup::At(y)) => Wakeup::At(x.min(y)),
        (Wakeup::At(x), Wakeup::Idle) | (Wakeup::Idle, Wakeup::At(x)) => Wakeup::At(x),
        (Wakeup::Idle, Wakeup::Idle) => Wakeup::Idle,
    }
}
