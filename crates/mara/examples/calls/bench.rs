//! Measurements without a window: the screen runs in real time at 60 refreshes
//! a second while a thread plays the pictures.
//!
//! ```text
//! cargo run --release -p mara --example calls -- --bench [cpu|hardware|software]
//!     [--tiles 1|4|9|25] [--source 640x360] [--window 2560x1440] [--seconds 5]
//! ```
//!
//! "cpu" is the time the drawing thread spends on one frame (interface,
//! damage, recording), "gpu" what then passes until the GPU is idle.

use crate::{feed, view};
use mara::prelude::*;
use mara::scene::DamageTracker;
use mara::scene::host::{Wakeup, WindowContent};
use mara_cpu::{CpuRenderer, Target};
use mara_gpu::{Adapter, Canvas, Gpu};
use std::error::Error;
use std::time::{Duration, Instant};

enum Tier {
    Cpu {
        renderer: Box<CpuRenderer>,
        buffer: Vec<u32>,
    },
    Gpu {
        gpu: Box<Gpu>,
        canvas: Canvas,
    },
}

struct Settings {
    tier: String,
    layout: usize,
    source: (u32, u32),
    window: (u32, u32),
    seconds: f32,
}

fn size(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

fn settings(args: &[String]) -> Settings {
    let after = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
    };
    let tiles = after("--tiles").and_then(|v| v.parse::<usize>().ok());
    Settings {
        tier: args
            .first()
            .filter(|a| !a.starts_with("--"))
            .map_or_else(|| "cpu".to_string(), Clone::clone),
        layout: view::GRIDS
            .iter()
            .position(|&(count, _)| Some(count) == tiles)
            .unwrap_or(3),
        source: after("--source")
            .and_then(|v| size(v))
            .unwrap_or((640, 360)),
        window: after("--window")
            .and_then(|v| size(v))
            .unwrap_or((2560, 1440)),
        seconds: after("--seconds")
            .and_then(|v| v.parse().ok())
            .unwrap_or(5.0),
    }
}

/// What the operating system says about this process.
struct Process {
    /// Resident bytes.
    resident: u64,
    /// Bytes no other process shares.
    private: u64,
    /// Processor time of all threads so far, in seconds.
    cpu: f64,
}

#[cfg(windows)]
fn process() -> Option<Process> {
    let query = format!(
        "$p=Get-Process -Id {}; \"$($p.WorkingSet64) $($p.PrivateMemorySize64) \
         $([long]$p.TotalProcessorTime.TotalMilliseconds)\"",
        std::process::id()
    );
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &query])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let mut numbers = text.split_whitespace().map(|n| n.parse::<u64>().ok());
    let mut next = || numbers.next().flatten();
    Some(Process {
        resident: next()?,
        private: next()?,
        cpu: next()? as f64 / 1000.0,
    })
}

#[cfg(not(windows))]
fn process() -> Option<Process> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kilobytes = |key: &str| {
        let line = status.lines().find(|l| l.starts_with(key))?;
        line.split_whitespace().nth(1)?.parse::<u64>().ok()
    };
    // User and system time are the 14th and 15th fields, in ticks of 10 ms.
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let ticks: u64 = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .skip(11)
        .take(2)
        .filter_map(|t| t.parse::<u64>().ok())
        .sum();
    Some(Process {
        resident: kilobytes("VmRSS:")? * 1024,
        private: kilobytes("RssAnon:")? * 1024,
        cpu: ticks as f64 / 100.0,
    })
}

/// The middle and the 95th percentile, in milliseconds.
fn spread(mut times: Vec<Duration>) -> (f64, f64) {
    times.sort();
    let at = |share: usize| {
        times
            .get((times.len() * share / 100).min(times.len().saturating_sub(1)))
            .map_or(0.0, |t| t.as_secs_f64() * 1000.0)
    };
    (at(50), at(95))
}

fn megabytes(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

pub fn run(args: &[String]) -> Result<(), Box<dyn Error>> {
    let settings = settings(args);
    let (width, height) = settings.window;
    let (source_width, source_height) = settings.source;
    // Large pictures get a shorter loop to keep the test data small.
    let length = if source_width > 1280 { 12 } else { crate::LOOP };
    let loops = feed::loops(source_width, source_height, length);
    let pictures: u64 = loops
        .iter()
        .map(|l| l.len() as u64 * u64::from(source_width) * u64::from(source_height) * 3 / 2)
        .sum();
    let feed = view::feed(loops);
    let shown = feed.clone();
    let layout = settings.layout;
    let mut ui = Ui::new(
        move |cx| {
            let call = view::Call::new(cx, &shown, layout);
            let theme = cx.signal(Theme::dark());
            themed(theme, move |cx| view::view(cx, call.clone()))
        },
        UiConfig {
            size: Size::new(width as f32, height as f32),
            fonts: vec![include_bytes!("../../../../assets/test-fonts/InterVariable.ttf").to_vec()],
            system_fonts: false,
            ..UiConfig::default()
        },
    );
    let mut tier = match settings.tier.as_str() {
        "cpu" => Tier::Cpu {
            renderer: Box::new(CpuRenderer::new()),
            buffer: vec![0; width as usize * height as usize],
        },
        name => {
            let adapter = if name == "software" {
                Adapter::Software
            } else {
                Adapter::Hardware
            };
            let gpu = Box::new(Gpu::headless(adapter)?);
            println!("adapter: {}", gpu.description());
            Tier::Gpu {
                gpu,
                canvas: Canvas::default(),
            }
        }
    };
    let mut tracker = DamageTracker::new();
    let (mut record, mut wait) = (Vec::new(), Vec::new());
    let mut draw = |ui: &mut Ui, tier: &mut Tier| -> Result<(Duration, Duration), Box<dyn Error>> {
        let begun = Instant::now();
        let frame = ui.frame(begun);
        let damage = tracker.update(frame.scene);
        match tier {
            Tier::Cpu { renderer, buffer } => {
                let mut target = Target::new(buffer, width, height);
                renderer.render(frame.scene, &damage, frame.glyphs, &mut target);
                Ok((begun.elapsed(), Duration::ZERO))
            }
            Tier::Gpu { gpu, canvas } => {
                gpu.render(canvas, frame.scene, &damage, frame.glyphs)?;
                let recorded = begun.elapsed();
                let submitted = Instant::now();
                gpu.finish()?;
                if let Some(error) = gpu.video_error() {
                    return Err(error.into());
                }
                Ok((recorded, submitted.elapsed()))
            }
        }
    };
    // Warm up: pipelines, atlases, caches and the first full frame.
    for tick in 0..8 {
        feed.push(tick, Duration::from_millis(tick as u64));
        draw(&mut ui, &mut tier)?;
    }
    let cpu_before = process().map(|p| p.cpu);
    // Counted from here: asking about the process takes a while.
    let before: Vec<_> = feed.sources.iter().map(VideoSource::stats).collect();
    feed.sources.iter().for_each(VideoSource::rewind);
    feed.clone().spawn();
    let period = Duration::from_secs(1) / feed::FPS;
    // The screen and the streams run at the same rate on clocks of their own.
    // Half a period apart is the usual distance; in step, the jitter of two
    // sleeping threads alone would decide which pictures are dropped.
    std::thread::sleep(period / 2);
    let started = Instant::now();
    let mut due = started;
    while started.elapsed().as_secs_f32() < settings.seconds {
        due = (due + period).max(Instant::now());
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        if ui.next_wakeup() == Wakeup::Idle {
            continue;
        }
        let (cpu, gpu) = draw(&mut ui, &mut tier)?;
        record.push(cpu);
        wait.push(gpu);
    }
    let elapsed = started.elapsed().as_secs_f64();
    // Read at once: the pictures keep coming while the process is looked at.
    let after: Vec<_> = feed.sources.iter().map(VideoSource::stats).collect();
    let end = process();
    let mut totals = [0_u64; 4];
    for (after, before) in after.into_iter().zip(before) {
        totals[0] += after.pushed - before.pushed;
        totals[1] += after.shown - before.shown;
        totals[2] += after.dropped - before.dropped;
        totals[3] += after.late - before.late;
    }
    let [pushed, shown, dropped, late] = totals;
    let frames = record.len();
    let (cpu_mid, cpu_high) = spread(record);
    let (gpu_mid, gpu_high) = spread(wait);
    let tiles = view::GRIDS[layout].0;
    println!(
        "tier {}, {tiles} tiles, source {source_width}x{source_height}, window {width}x{height}",
        settings.tier
    );
    println!(
        "frames {frames} in {elapsed:.1} s ({:.1} a second)",
        frames as f64 / elapsed
    );
    println!("cpu ms median {cpu_mid:.3}, 95th {cpu_high:.3}");
    if matches!(tier, Tier::Gpu { .. }) {
        println!("gpu ms median {gpu_mid:.3}, 95th {gpu_high:.3}");
    }
    println!("pictures pushed {pushed}, shown {shown}, dropped {dropped}, late {late}");
    if let Some(end) = end {
        // All threads, the one that plays the test pictures included.
        let core = cpu_before.map_or(f64::NAN, |b| (end.cpu - b) / elapsed * 100.0);
        println!("process {core:.1}% of one core");
        println!(
            "memory: resident {:.1} MB, private {:.1} MB, of which test pictures {:.1} MB",
            megabytes(end.resident),
            megabytes(end.private),
            megabytes(pictures)
        );
    }
    match &tier {
        Tier::Cpu { renderer, buffer } => {
            let memory = renderer.memory();
            println!(
                "renderer: video rows {:.3} MB, frame buffer {:.1} MB",
                memory.video_bytes as f64 / (1024.0 * 1024.0),
                megabytes(buffer.len() as u64 * 4)
            );
        }
        Tier::Gpu { gpu, .. } => {
            let memory = gpu.memory();
            println!(
                "renderer: video textures {:.1} MB, all gpu resources {:.1} MB",
                megabytes(memory.video_bytes),
                megabytes(memory.total())
            );
        }
    }
    Ok(())
}
