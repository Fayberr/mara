//! Minimal runner example driving the real `CpuRenderer` + `DamageTracker` path.
//! Draws a moving rounded card for 2 seconds, idles for 10 seconds under `Wakeup::Idle`,
//! wakes via the cross-thread waker, and reports `/proc` stats measured strictly after
//! the final present completes.

use mara_platform::{Decorations, WindowOptions, run};
use mara_scene::host::{EventResult, Frame, HostRequest, TitlebarRegions, Wakeup, WindowContent};
use mara_scene::{GlyphKey, GlyphSource, Op, RectOp, Scene, ShadowOp, Shape};
use mara_types::{Color, Point, Rect, Size, WindowEvent};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _key: &GlyphKey) -> Option<mara_scene::GlyphBitmap> {
        None
    }
}

#[derive(Clone, Copy, Debug)]
struct ProcStats {
    utime_ticks: u64,
    stime_ticks: u64,
    private_kb: Option<u64>,
    rss_kb: Option<u64>,
}

fn read_proc_stats() -> Option<ProcStats> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let close_paren = stat.rfind(')')?;
    let fields: Vec<&str> = stat[close_paren + 2..].split_whitespace().collect();
    // Fields after ')': state(0), ..., utime(11), stime(12).
    let utime_ticks = fields.get(11)?.parse::<u64>().ok()?;
    let stime_ticks = fields.get(12)?.parse::<u64>().ok()?;

    let mut rss_kb = None;
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                rss_kb = rest.split_whitespace().next()?.parse::<u64>().ok();
            }
        }
    }

    let mut private_kb = None;
    if let Ok(rollup) = std::fs::read_to_string("/proc/self/smaps_rollup") {
        let mut clean = 0u64;
        let mut dirty = 0u64;
        for line in rollup.lines() {
            if let Some(rest) = line.strip_prefix("Private_Clean:") {
                clean = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("Private_Dirty:") {
                dirty = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            }
        }
        private_kb = Some(clean + dirty);
    }

    Some(ProcStats {
        utime_ticks,
        stime_ticks,
        private_kb,
        rss_kb,
    })
}

struct BareContent {
    start: Instant,
    anim_start: Option<Instant>,
    first_present_ms: Option<f64>,
    frames: u64,
    scale: f32,
    logical_size: Size,
    scene: Scene,
    glyphs: NoGlyphs,
    wakeup: Wakeup,
    requests: Vec<HostRequest>,
    waker: Option<Arc<dyn Fn() + Send + Sync>>,
    idle_started: bool,
    idle_done: Arc<AtomicBool>,
    idle_report: Arc<Mutex<Option<(ProcStats, ProcStats)>>>,
}

impl BareContent {
    fn new(start: Instant) -> Self {
        let size = Size::new(640.0, 400.0);
        Self {
            start,
            anim_start: None,
            first_present_ms: None,
            frames: 0,
            scale: 1.0,
            logical_size: size,
            scene: Scene::new((640, 400), Color::hex(0x14161a)),
            glyphs: NoGlyphs,
            wakeup: Wakeup::NextFrame,
            requests: vec![HostRequest::SetTitlebar(TitlebarRegions {
                drag: vec![Rect::new(0.0, 0.0, 640.0, 32.0)],
                interactive: Vec::new(),
                maximize_button: Some(Rect::new(592.0, 0.0, 48.0, 32.0)),
            })],
            waker: None,
            idle_started: false,
            idle_done: Arc::new(AtomicBool::new(false)),
            idle_report: Arc::new(Mutex::new(None)),
        }
    }
}

impl WindowContent for BareContent {
    fn handle(&mut self, event: WindowEvent) -> EventResult {
        match event {
            WindowEvent::Resized(size) => {
                self.logical_size = size;
                EventResult {
                    handled: true,
                    redraw: true,
                    prevent_close: false,
                }
            }
            WindowEvent::ScaleFactorChanged(scale) => {
                self.scale = scale;
                EventResult {
                    handled: true,
                    redraw: true,
                    prevent_close: false,
                }
            }
            _ => EventResult::default(),
        }
    }

    fn frame(&mut self, now: Instant) -> Frame<'_> {
        if self.first_present_ms.is_none() {
            self.first_present_ms = Some(now.duration_since(self.start).as_secs_f64() * 1000.0);
            self.anim_start = Some(now);
        }

        let elapsed = now
            .duration_since(self.anim_start.unwrap_or(now))
            .as_secs_f32();
        let animating = elapsed < 2.0;

        let w = (self.logical_size.width * self.scale).round().max(1.0) as u32;
        let h = (self.logical_size.height * self.scale).round().max(1.0) as u32;
        let mut scene = Scene::new((w, h), Color::hex(0x14161a));

        // Titlebar band.
        scene.push(Op::Rect(RectOp::new(
            Rect::new(0.0, 0.0, w as f32, 32.0 * self.scale),
            Color::hex(0x1f232b),
        )));

        // Animated rounded card with soft shadow that stops after 2 seconds.
        let t = (elapsed / 2.0).clamp(0.0, 1.0);
        let box_sz = 96.0 * self.scale;
        let travel = (w as f32 - box_sz - 40.0 * self.scale).max(0.0);
        let x = (20.0 * self.scale + travel * t).round();
        let y = ((h as f32 - box_sz) * 0.5).round();
        let shape = Shape::rounded(Rect::new(x, y, box_sz, box_sz), 18.0 * self.scale);
        scene.push(Op::Shadow(ShadowOp::new(
            shape,
            Color::rgba8(0, 0, 0, 120),
            Point::new(0.0, 8.0 * self.scale),
            18.0 * self.scale,
        )));
        scene.push(Op::Rect(RectOp::new(shape, Color::hex(0x4ea1ff))));

        self.scene = scene;
        self.frames += 1;

        if animating {
            self.wakeup = Wakeup::NextFrame;
        } else if !self.idle_started {
            self.idle_started = true;
            self.wakeup = Wakeup::Idle;
            if let Some(waker) = self.waker.clone() {
                let done = Arc::clone(&self.idle_done);
                let report = Arc::clone(&self.idle_report);
                std::thread::spawn(move || {
                    // Wait for the final frame's present() to finish and the UI loop to sleep.
                    std::thread::sleep(Duration::from_millis(250));
                    let s0 = read_proc_stats();
                    std::thread::sleep(Duration::from_secs(10));
                    let s1 = read_proc_stats();
                    if let (Some(a), Some(b)) = (s0, s1)
                        && let Ok(mut slot) = report.lock()
                    {
                        *slot = Some((a, b));
                    }
                    done.store(true, Ordering::Release);
                    waker();
                });
            }
        } else if self.idle_done.load(Ordering::Acquire) {
            let first_ms = self.first_present_ms.unwrap_or(0.0);
            println!("first_present_ms={first_ms:.2}");
            println!("anim_frames={}", self.frames);
            if let Ok(slot) = self.idle_report.lock()
                && let Some((s0, s1)) = *slot
            {
                let du = s1.utime_ticks.saturating_sub(s0.utime_ticks);
                let ds = s1.stime_ticks.saturating_sub(s0.stime_ticks);
                println!("idle_cpu_ticks={} (utime={du}, stime={ds})", du + ds);
                if let Some(priv_kb) = s1.private_kb {
                    println!("private_memory_kb={priv_kb}");
                }
                if let Some(rss_kb) = s1.rss_kb {
                    println!("rss_kb={rss_kb}");
                }
            } else {
                println!("proc_stats=unavailable");
            }
            self.wakeup = Wakeup::Idle;
            self.requests.push(HostRequest::Close);
        }

        Frame {
            scene: &self.scene,
            glyphs: &mut self.glyphs,
        }
    }

    fn next_wakeup(&self) -> Wakeup {
        self.wakeup
    }

    fn take_requests(&mut self) -> Vec<HostRequest> {
        std::mem::take(&mut self.requests)
    }

    fn set_waker(&mut self, waker: Arc<dyn Fn() + Send + Sync>) {
        self.waker = Some(waker);
    }
}

fn main() {
    let start = Instant::now();
    let options = WindowOptions {
        title: "Mara bare example".into(),
        size: Size::new(640.0, 400.0),
        decorations: Decorations::Custom,
        ..WindowOptions::default()
    };
    if let Err(err) = run(options, move |_id, _handle| {
        Box::new(BareContent::new(start))
    }) {
        eprintln!("mara-platform error: {err}");
        std::process::exit(1);
    }
}
