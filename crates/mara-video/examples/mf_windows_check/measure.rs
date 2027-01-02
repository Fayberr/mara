//! Native measurements of the worker and both renderers, without a swapchain.

use std::mem::size_of;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use mara_cpu::{CpuRenderer, Target};
use mara_gpu::{Adapter, Canvas, Gpu};
use mara_scene::{
    Damage, GlyphBitmap, GlyphKey, GlyphSource, Op, Scene, VideoFrame, VideoOp, VideoPixels,
};
use mara_types::{Color, Rect};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HLOCAL, LocalFree};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessHandleCount, GetProcessTimes, GetSystemTimes,
    GetThreadDescription, OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::WindowsProgramming::QueryProcessCycleTime;
use windows::core::w;

use crate::support::{Screen, color};

const WIDTH: u32 = 680;
const HEIGHT: u32 = 460;
const MIB: f64 = 1024.0 * 1024.0;

pub fn lazy() -> String {
    let before = Process::sample();
    let screen = Screen::new();
    let at = Process::sample();
    assert!(screen.player.windows_stats().is_none());
    assert_eq!(before.threads, at.threads);
    // SAFETY: this queries the process's existing modules and takes no reference.
    let unloaded = unsafe {
        GetModuleHandleW(w!("mfplat.dll")).is_err()
            && GetModuleHandleW(w!("mfreadwrite.dll")).is_err()
    };
    assert!(unloaded, "Media Foundation loaded before the first open");
    format!("before {before}, with an unopened player {at}; MF DLLs absent")
}

struct NoFonts;
impl GlyphSource for NoFonts {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

enum Renderer {
    Cpu {
        renderer: Box<CpuRenderer>,
        buffer: Vec<u32>,
    },
    Gpu {
        renderer: Box<Gpu>,
        canvas: Canvas,
    },
}

impl Renderer {
    fn new(gpu: bool) -> Self {
        if gpu {
            Self::Gpu {
                renderer: Box::new(
                    Gpu::headless(Adapter::Hardware).expect("hardware D3D11 renderer"),
                ),
                canvas: Canvas::default(),
            }
        } else {
            Self::Cpu {
                renderer: Box::new(CpuRenderer::new()),
                buffer: vec![0; (WIDTH * HEIGHT) as usize],
            }
        }
    }

    fn draw(&mut self, scene: &Scene) {
        match self {
            Self::Cpu { renderer, buffer } => renderer.render(
                scene,
                &Damage::Full,
                &mut NoFonts,
                &mut Target::new(buffer, WIDTH, HEIGHT),
            ),
            Self::Gpu { renderer, canvas } => {
                renderer
                    .render(canvas, scene, Damage::Full, &mut NoFonts)
                    .expect("D3D11 draw");
                assert_eq!(
                    renderer.video_error(),
                    None,
                    "could not sample the decoder's texture"
                );
            }
        }
    }

    fn pixels(&mut self) -> Vec<u32> {
        match self {
            Self::Cpu { buffer, .. } => buffer.clone(),
            Self::Gpu { renderer, canvas } => {
                renderer.read(canvas).expect("read D3D11 render target")
            }
        }
    }
}

fn scene(screen: &Screen, revision: u64, frame: Arc<VideoFrame>) -> Scene {
    let mut scene = Scene::new((WIDTH, HEIGHT), Color::BLACK);
    let rect = Rect::new(0.0, 0.0, WIDTH as f32, HEIGHT as f32);
    scene.push(Op::Video(VideoOp::new(
        screen.source.id(),
        revision,
        frame,
        rect,
    )));
    scene
}

pub fn pixels(media: &Path) -> String {
    let screen = Screen::new();
    screen.clip(media, "h264_aac.mp4");
    let mut frames = vec![(screen.source.revision(), screen.picture())];
    frames[0].0 = screen.source.revision();
    for ms in [1500, 2500] {
        screen.player.seek(Duration::from_millis(ms));
        screen.require(
            || {
                screen.source.latest().is_some_and(|(_, frame)| {
                    frame
                        .timestamp()
                        .is_some_and(|pts| pts.as_millis() == ms as u128 - 20)
                })
            },
            "no frame after seek for renderer comparison",
        );
        frames.push(screen.source.latest().expect("sought frame"));
    }
    let shared = frames
        .iter()
        .all(|(_, frame)| matches!(frame.pixels(), VideoPixels::Shared(_)));
    // External frame holders can still draw after player teardown starts.
    screen.player.close();
    let (mut cpu, mut gpu) = (Renderer::new(false), Renderer::new(true));
    let mut rendered = Vec::new();
    for ((revision, frame), channel) in frames.into_iter().zip([16, 8, 0]) {
        let scene = scene(&screen, revision, frame);
        gpu.draw(&scene);
        gpu.draw(&scene); // A later draw takes the same key again.
        cpu.draw(&scene); // This is also the popup renderer.
        let (a, b) = (cpu.pixels(), gpu.pixels());
        let center = a[(HEIGHT / 2 * WIDTH + WIDTH / 2) as usize];
        assert!(
            (center >> channel) & 255 > 100,
            "expected the selected color in {center:#x}"
        );
        let differences = a
            .iter()
            .zip(&b)
            .filter(|(left, right)| {
                (0..3).any(|n| {
                    let c = |value: u32| ((value >> (8 * n)) & 255) as i32;
                    (c(**left) - c(**right)).abs() > 1
                })
            })
            .count();
        assert_eq!(differences, 0);
        rendered.push([a, b]);
    }
    if let Some(path) = std::env::var_os("MARA_VIDEO_TEST_CAPTURE") {
        capture(Path::new(&path), &rendered).expect("write CPU and GPU contact sheet");
    }
    let pixels = WIDTH * HEIGHT * rendered.len() as u32;
    format!(
        "{pixels} CPU/GPU pixels agree to one level across three colors, shared textures={shared}"
    )
}

fn capture(path: &Path, frames: &[[Vec<u32>; 2]]) -> std::io::Result<()> {
    use std::io::{BufWriter, Write};
    let mut output = BufWriter::new(std::fs::File::create(path)?);
    writeln!(
        output,
        "P6\n{} {}\n255",
        WIDTH as usize * frames.len(),
        HEIGHT * 2
    )?;
    for renderer in 0..2 {
        for row in 0..HEIGHT as usize {
            for frame in frames {
                for &pixel in &frame[renderer][row * WIDTH as usize..(row + 1) * WIDTH as usize] {
                    output.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])?;
                }
            }
        }
    }
    output.flush()
}

pub fn cpu(media: &Path, gpu: bool) -> String {
    let screen = Screen::new();
    screen.clip(media, "bench_1080p30.mp4");
    let frame = screen.picture();
    assert_eq!(frame.size(), (1920, 1080));
    let shared = matches!(frame.pixels(), VideoPixels::Shared(_));
    let mut renderer = Renderer::new(gpu);
    let mut latest = screen.source.revision();
    renderer.draw(&scene(&screen, latest, frame));
    screen.player.play();
    let first = Instant::now();
    let start = process_time();
    let cycles_before = cycles();
    let load_before = system_time();
    let deadline = first + Duration::from_secs(5);
    let mut shown = 0;
    while Instant::now() < deadline {
        screen.turn();
        if let Some((revision, frame)) = screen.source.latest()
            && revision != latest
        {
            renderer.draw(&scene(&screen, revision, frame));
            latest = revision;
            shown += 1;
        }
        screen.wait(deadline);
    }
    let cpu = process_time() - start;
    let cycle_delta = cycles() - cycles_before;
    let load_after = system_time();
    let host_busy = 100.0 * (load_after.0 - load_before.0) as f64
        / (load_after.1 - load_before.1).max(1) as f64;
    let measured = first.elapsed();
    assert!(shown >= 126, "only {shown} frames: {}", screen.describe());
    let stats = screen.player.windows_stats().expect("Windows diagnostics");
    assert!(
        stats.audio_clocked_pictures > 120,
        "WASAPI did not clock video: {}",
        screen.describe()
    );
    let mean = stats.total_offset.as_secs_f64() * 1000.0 / stats.audio_clocked_pictures as f64;
    format!(
        "{shown} frames in {:.3} s, {:.2}% of one CPU core, {cycle_delta} CPU cycles, host {host_busy:.1}% busy, shared={shared}, endpoint clock offsets mean {mean:.2} ms, max late {:.2} ms, max early {:.2} ms",
        measured.as_secs_f64(),
        100.0 * cpu.as_secs_f64() / measured.as_secs_f64(),
        stats.max_late.as_secs_f64() * 1000.0,
        stats.max_early.as_secs_f64() * 1000.0
    )
}

pub fn leaks(media: &Path, mut checkpoint: impl FnMut(String)) -> String {
    let rounds = std::env::var("MARA_VIDEO_TEST_ROUNDS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(1000)
        .clamp(1000, 10000);
    let baseline = Process::sample();
    checkpoint(format!("before open: {baseline}"));
    let mut warm = None;
    let mut shared = 0;
    let mut max_close = Duration::ZERO;
    let start = Instant::now();
    for round in 1..=rounds {
        let screen = Screen::new();
        screen.clip(media, "video_only.mp4");
        let frame = screen.picture();
        shared += usize::from(matches!(frame.pixels(), VideoPixels::Shared(_)));
        if round == 1 {
            assert_eq!(color(&frame), "blue");
        }
        drop(frame);
        let close = Instant::now();
        screen.player.close();
        max_close = max_close.max(close.elapsed());
        assert!(
            close.elapsed() < Duration::from_millis(100),
            "close blocked the caller"
        );
        drop(screen);
        if [20, 200, 500, 1000].contains(&round) || round == rounds {
            thread::sleep(Duration::from_millis(750));
            let process = Process::sample();
            checkpoint(format!("after {round} opens and closes: {process}"));
            if round == 200 {
                warm = Some(process);
            }
        }
    }
    let end = Process::sample();
    assert_eq!(
        end.video_workers, 0,
        "a Mara worker survived the final close"
    );
    let warm = warm.expect("warm checkpoint");
    assert!(
        end.threads <= warm.threads + 2 && end.handles <= warm.handles + 8,
        "resources grew after round 200: {warm} to {end}"
    );
    assert!(
        end.private <= warm.private + 16 * MIB as usize,
        "private memory grew after round 200: {warm} to {end}"
    );
    format!(
        "{rounds} cycles in {:?}, {shared} used D3D11, slowest close call {max_close:?}. Change after round 200: {:+.2} MiB private, {:+} threads, {:+} handles",
        start.elapsed(),
        (end.private as f64 - warm.private as f64) / MIB,
        i64::from(end.threads) - i64::from(warm.threads),
        i64::from(end.handles) - i64::from(warm.handles)
    )
}

fn process_time() -> Duration {
    let (mut created, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the pseudo handle refers to this process and all outputs are live.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .expect("get process time");
    Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
}

fn cycles() -> u64 {
    let mut time = 0;
    // SAFETY: this process's pseudo handle and a live counter out pointer.
    unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut time) }
        .expect("get process CPU cycles");
    time
}

fn ticks(value: FILETIME) -> u64 {
    (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
}

fn system_time() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: each output points to a live FILETIME. Kernel time includes idle.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
        .expect("get host CPU load");
    let total = ticks(kernel) + ticks(user);
    (total.saturating_sub(ticks(idle)), total)
}

#[derive(Clone, Copy)]
struct Process {
    private: usize,
    working_set: usize,
    handles: u32,
    threads: u32,
    video_workers: u32,
}

impl Process {
    fn sample() -> Self {
        let mut handles = 0;
        let mut mem = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        // SAFETY: the pseudo handle stays valid, and cb describes the full extended C struct.
        unsafe {
            let current = GetCurrentProcess();
            GetProcessHandleCount(current, &mut handles).expect("process handle count");
            K32GetProcessMemoryInfo(
                current,
                (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                mem.cb,
            )
            .ok()
            .expect("process memory");
        }
        let (threads, video_workers) = threads();
        Self {
            private: mem.PrivateUsage,
            working_set: mem.WorkingSetSize,
            handles,
            threads,
            video_workers,
        }
    }
}

impl std::fmt::Display for Process {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "{:.2} MiB private, {:.2} MiB working set, {} threads ({} Mara video), {} handles",
            self.private as f64 / MIB,
            self.working_set as f64 / MIB,
            self.threads,
            self.video_workers,
            self.handles
        )
    }
}

struct Snapshot(HANDLE);
impl Drop for Snapshot {
    fn drop(&mut self) {
        // SAFETY: unique snapshot handle returned by CreateToolhelp32Snapshot.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn threads() -> (u32, u32) {
    let id = std::process::id();
    let (mut count, mut workers) = (0, 0);
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: valid thread snapshot and a live, initialized entry buffer.
    unsafe {
        let snapshot =
            Snapshot(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).expect("thread snapshot"));
        let mut next = Thread32First(snapshot.0, &mut entry);
        while next.is_ok() {
            if entry.th32OwnerProcessID == id {
                count += 1;
                if let Ok(handle) =
                    OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, entry.th32ThreadID)
                {
                    let handle = Snapshot(handle);
                    if let Ok(name) = GetThreadDescription(handle.0) {
                        if name.to_string().is_ok_and(|value| value == "mara-video-mf") {
                            workers += 1;
                        }
                        let _ = LocalFree(Some(HLOCAL(name.0.cast())));
                    }
                }
            }
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            next = Thread32Next(snapshot.0, &mut entry);
        }
    }
    (count, workers)
}
