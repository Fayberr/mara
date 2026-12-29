//! Load-independent costs for the budget tests: instructions, allocations and live heap.
//!
//! Included by path from the budget test of each app it measures, because a global allocator has
//! to live in the test binary itself. `tools/bench` reads the `BUDGET` lines.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}
/// Bytes allocated and not freed, over all threads.
static LIVE: AtomicU64 = AtomicU64::new(0);

// SAFETY: every request is passed on to the system allocator unchanged; only counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|n| n.set(n.get() + 1));
        LIVE.fetch_add(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the caller's layout is passed through.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: `ptr` came from this allocator with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.with(|n| n.set(n.get() + 1));
        LIVE.fetch_add(size as u64, Ordering::Relaxed);
        LIVE.fetch_sub(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: `ptr` came from this allocator with this layout.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Heap bytes in use now.
pub fn live_bytes() -> u64 {
    LIVE.load(Ordering::Relaxed)
}

/// Retired user-space instructions of this thread, where the kernel lets a process count them.
pub struct Instructions(Option<std::fs::File>);

impl Instructions {
    pub fn open() -> Instructions {
        Instructions(open_counter())
    }

    pub fn read(&mut self) -> Option<u64> {
        use std::io::Read;
        let mut value = [0; 8];
        self.0.as_mut()?.read_exact(&mut value).ok()?;
        Some(u64::from_ne_bytes(value))
    }
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "aarch64", target_arch = "x86_64")
))]
fn open_counter() -> Option<std::fs::File> {
    use std::ffi::c_long;
    use std::os::fd::FromRawFd;

    /// `struct perf_event_attr` up to its first published size.
    #[repr(C)]
    #[derive(Default)]
    struct Attr {
        kind: u32,
        size: u32,
        config: u64,
        sample_period: u64,
        sample_type: u64,
        read_format: u64,
        flags: u64,
        wakeup_events: u32,
        bp_type: u32,
        config1: u64,
    }

    unsafe extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
    }
    const PERF_EVENT_OPEN: c_long = if cfg!(target_arch = "aarch64") {
        241
    } else {
        298
    };
    const HARDWARE: u32 = 0;
    const INSTRUCTIONS: u64 = 1;
    const EXCLUDE_KERNEL_AND_HV: u64 = (1 << 5) | (1 << 6);

    let attr = Attr {
        kind: HARDWARE,
        size: std::mem::size_of::<Attr>() as u32,
        config: INSTRUCTIONS,
        flags: EXCLUDE_KERNEL_AND_HV,
        ..Attr::default()
    };
    // SAFETY: `attr` outlives the call and its `size` field says how much the kernel may read;
    // the other arguments are plain integers (this thread, any CPU, no group, no flags).
    let fd = unsafe { syscall(PERF_EVENT_OPEN, &attr as *const Attr, 0, -1, -1, 0) };
    let fd = i32::try_from(fd).ok().filter(|&fd| fd >= 0)?;
    // SAFETY: the kernel just returned this descriptor and nothing else owns it.
    Some(unsafe { std::fs::File::from_raw_fd(fd) })
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "aarch64", target_arch = "x86_64")
)))]
fn open_counter() -> Option<std::fs::File> {
    None
}

/// Runs `mount` once and prints what reaching its first frame cost.
pub fn start<T>(app: &str, mount: impl FnOnce() -> T) -> T {
    let mut counter = Instructions::open();
    let live = live_bytes();
    let allocations = ALLOCATIONS.with(Cell::get);
    let before = counter.read();
    let mounted = mount();
    let instructions = counter
        .read()
        .zip(before)
        .map(|(after, before)| after - before);
    if let Some(total) = instructions {
        report(app, "start_kinstr", total as f64 / 1000.0);
    }
    let allocations = ALLOCATIONS.with(Cell::get) - allocations;
    report(app, "start_allocs", allocations as f64);
    let heap = live_bytes().saturating_sub(live);
    report(app, "heap_kib", heap as f64 / 1024.0);
    mounted
}

/// Runs `frame` once to warm caches, then `frames` times, and prints the average cost of one.
///
/// To profile one scenario, set `MARA_BUDGET_ONLY=scroll` (and `MARA_BUDGET_REPEAT=20` to give
/// the profiler more samples).
pub fn per_frame(app: &str, scenario: &str, frames: usize, mut frame: impl FnMut(usize)) {
    if std::env::var("MARA_BUDGET_ONLY").is_ok_and(|only| only != scenario) {
        return;
    }
    let repeat = std::env::var("MARA_BUDGET_REPEAT")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    let frames = frames * repeat;
    frame(0);
    let mut counter = Instructions::open();
    let started = std::time::Instant::now();
    let allocations = ALLOCATIONS.with(Cell::get);
    let before = counter.read();
    for i in 1..=frames {
        frame(i);
    }
    let instructions = counter
        .read()
        .zip(before)
        .map(|(after, before)| after - before);
    let allocations = ALLOCATIONS.with(Cell::get) - allocations;
    let ms = started.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    let n = frames as f64;
    if let Some(total) = instructions {
        report(
            app,
            &format!("{scenario}_kinstr"),
            total as f64 / n / 1000.0,
        );
    }
    report(app, &format!("{scenario}_allocs"), allocations as f64 / n);
    // Wall time depends on the machine and its load: shown, never checked.
    report(app, &format!("{scenario}_ms"), ms);
}

/// Prints one measured value for `tools/bench`.
pub fn report(app: &str, metric: &str, value: f64) {
    println!("BUDGET {app} {metric} {value:.3}");
}
