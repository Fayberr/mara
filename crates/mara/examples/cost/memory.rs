//! Private memory of this process by kind, and its processor time.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// The system allocator, with the bytes in use counted.
#[cfg_attr(test, allow(dead_code))]
pub struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every request is passed on to the system allocator unchanged; only a counter is added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's layout is passed through.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's layout is passed through.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `ptr` came from this allocator with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        LIVE.fetch_add(size, Ordering::Relaxed);
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `ptr` came from this allocator with this layout.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

/// Bytes that Rust code has allocated and not freed.
pub fn live() -> usize {
    LIVE.load(Ordering::Relaxed)
}

/// Prints kinds of private memory, the largest first.
fn print(kinds: std::collections::HashMap<String, usize>) {
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    let total: usize = kinds.iter().map(|(_, bytes)| bytes).sum();
    println!("COST memory total {} KiB", total / 1024);
    for (kind, bytes) in kinds.iter().take(40) {
        println!("COST memory {:>7} KiB {kind}", bytes / 1024);
    }
}

pub use os::{committed, processor_time, report, since_start};

#[cfg(not(windows))]
mod os {
    use super::Duration;
    use std::collections::HashMap;

    fn ticks(field: usize) -> f64 {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
        let rest = stat.rsplit(')').next().unwrap_or_default();
        // The fields after the name start with the third.
        rest.split_whitespace()
            .nth(field - 3)
            .and_then(|n| n.parse().ok())
            .unwrap_or(0.0)
    }

    /// Since the process was made, to the hundredth of a second.
    pub fn since_start() -> Duration {
        let uptime = std::fs::read_to_string("/proc/uptime").unwrap_or_default();
        let now: f64 = uptime
            .split(' ')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0.0);
        Duration::from_secs_f64((now - ticks(22) / 100.0).max(0.0))
    }

    pub fn processor_time() -> Duration {
        Duration::from_secs_f64((ticks(14) + ticks(15)) / 100.0)
    }

    fn smaps() -> HashMap<String, usize> {
        let mut kinds = HashMap::new();
        let mut kind = String::new();
        let maps = std::fs::read_to_string("/proc/self/smaps").unwrap_or_default();
        for line in maps.lines() {
            let mut words = line.split_whitespace();
            let first = words.next().unwrap_or_default();
            if first.ends_with(':') {
                if first.starts_with("Private_") {
                    let kib: usize = words.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    *kinds.entry(kind.clone()).or_default() += kib * 1024;
                }
            } else {
                kind = match words.nth(4) {
                    Some(path) => path.rsplit('/').next().unwrap_or(path).to_owned(),
                    None => "no name".to_owned(),
                };
            }
        }
        kinds
    }

    pub fn committed() -> usize {
        smaps().values().sum()
    }

    pub fn report() {
        super::print(smaps());
    }
}

#[cfg(windows)]
mod os {
    use super::Duration;
    use std::collections::HashMap;
    use std::ffi::c_void;

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Region {
        base: usize,
        allocation: usize,
        allocation_protect: u32,
        partition: u16,
        size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    #[repr(C)]
    struct Counters {
        cb: u32,
        faults: u32,
        peak_working_set: usize,
        working_set: usize,
        quota: [usize; 4],
        pagefile: usize,
        peak_pagefile: usize,
        private: usize,
    }

    #[repr(C)]
    struct HeapEntry {
        data: *mut c_void,
        size: u32,
        overhead: u8,
        region: u8,
        flags: u16,
        rest: [usize; 4],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Page {
        address: usize,
        flags: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn GetProcessTimes(
            process: Handle,
            a: *mut u64,
            b: *mut u64,
            c: *mut u64,
            d: *mut u64,
        ) -> i32;
        fn GetSystemTimePreciseAsFileTime(time: *mut u64);
        fn VirtualQuery(address: usize, region: *mut Region, length: usize) -> usize;
        fn K32GetProcessMemoryInfo(process: Handle, counters: *mut Counters, size: u32) -> i32;
        fn K32QueryWorkingSetEx(process: Handle, pages: *mut Page, size: u32) -> i32;
        fn K32GetMappedFileNameW(process: Handle, address: usize, name: *mut u16, size: u32)
        -> u32;
        fn GetProcessHeaps(count: u32, heaps: *mut Handle) -> u32;
        fn HeapWalk(heap: Handle, entry: *mut HeapEntry) -> i32;
        fn HeapLock(heap: Handle) -> i32;
        fn HeapUnlock(heap: Handle) -> i32;
    }

    fn times() -> [u64; 4] {
        let mut t = [0; 4];
        let [a, b, c, d] = &mut t;
        // SAFETY: four valid places for the four times.
        unsafe { GetProcessTimes(GetCurrentProcess(), a, b, c, d) };
        t
    }

    pub fn since_start() -> Duration {
        let mut now = 0;
        // SAFETY: a valid place for the time.
        unsafe { GetSystemTimePreciseAsFileTime(&mut now) };
        Duration::from_nanos(now.saturating_sub(times()[0]) * 100)
    }

    pub fn processor_time() -> Duration {
        let t = times();
        Duration::from_nanos((t[2] + t[3]) * 100)
    }

    fn counters() -> Counters {
        // SAFETY: the struct is plain numbers, for which zero is valid.
        let mut c: Counters = unsafe { std::mem::zeroed() };
        c.cb = size_of::<Counters>() as u32;
        // SAFETY: `c` is as large as its size says.
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        c
    }

    pub fn committed() -> usize {
        counters().private
    }

    fn file_name(address: usize) -> Option<String> {
        let mut name = [0_u16; 512];
        // SAFETY: the buffer is as long as told.
        let n =
            unsafe { K32GetMappedFileNameW(GetCurrentProcess(), address, name.as_mut_ptr(), 512) }
                as usize;
        let name = String::from_utf16_lossy(&name[..n]);
        name.rsplit('\\')
            .next()
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
    }

    /// The resident pages of a region that only this process has.
    fn private_pages(base: usize, size: usize) -> usize {
        let mut count = 0;
        let mut pages = vec![
            Page {
                address: 0,
                flags: 0
            };
            4096
        ];
        let total = size / 4096;
        let mut at = 0;
        while at < total {
            let n = (total - at).min(pages.len());
            for (i, page) in pages[..n].iter_mut().enumerate() {
                *page = Page {
                    address: base + (at + i) * 4096,
                    flags: 0,
                };
            }
            // SAFETY: the array holds `n` entries.
            unsafe {
                K32QueryWorkingSetEx(
                    GetCurrentProcess(),
                    pages.as_mut_ptr(),
                    (n * size_of::<Page>()) as u32,
                )
            };
            // Bit 0: resident. Bit 15: shared.
            count += pages[..n]
                .iter()
                .filter(|p| p.flags & 1 != 0 && p.flags & (1 << 15) == 0)
                .count();
            at += n;
        }
        count * 4096
    }

    /// Allocation bases of every heap, and the bytes in use in each heap.
    fn heaps() -> (HashMap<usize, usize>, Vec<(usize, usize)>) {
        let mut handles = [std::ptr::null_mut(); 256];
        // SAFETY: the buffer is as long as told.
        let n = unsafe { GetProcessHeaps(256, handles.as_mut_ptr()) } as usize;
        let mut bases = HashMap::new();
        let mut used = Vec::new();
        for (i, &heap) in handles[..n.min(256)].iter().enumerate() {
            bases.insert(heap as usize, i);
            let mut entry: HeapEntry = HeapEntry {
                data: std::ptr::null_mut(),
                size: 0,
                overhead: 0,
                region: 0,
                flags: 0,
                rest: [0; 4],
            };
            let (mut bytes, mut count) = (0, 0);
            let mut found = Vec::with_capacity(4096);
            // SAFETY: the heap is locked while it is walked, and nothing is allocated from it: the
            // list of places has its room already.
            unsafe {
                HeapLock(heap);
                while HeapWalk(heap, &mut entry) != 0 {
                    if entry.flags & 4 != 0 {
                        bytes += entry.size as usize;
                        count += 1;
                    }
                    if found.len() < found.capacity()
                        && found
                            .last()
                            .is_none_or(|last: &usize| entry.data as usize >> 16 != last >> 16)
                    {
                        found.push(entry.data as usize);
                    }
                }
                HeapUnlock(heap);
            }
            for address in found {
                if let Some(region) = query(address) {
                    bases.insert(region.allocation, i);
                }
            }
            used.push((bytes, count));
        }
        (bases, used)
    }

    fn query(address: usize) -> Option<Region> {
        // SAFETY: the struct is plain numbers, for which zero is valid.
        let mut region: Region = unsafe { std::mem::zeroed() };
        // SAFETY: the struct is as large as told.
        let n = unsafe { VirtualQuery(address, &mut region, size_of::<Region>()) };
        (n != 0).then_some(region)
    }

    pub fn report() {
        const COMMITTED: u32 = 0x1000;
        const GUARD: u32 = 0x100;
        let c = counters();
        println!(
            "COST private bytes {} KiB, peak {} KiB, working set {} KiB, peak {} KiB",
            c.private / 1024,
            c.peak_pagefile / 1024,
            c.working_set / 1024,
            c.peak_working_set / 1024
        );
        let (heaps, used) = heaps();
        for (i, (bytes, count)) in used.iter().enumerate() {
            println!("COST heap {i}: {} KiB in {count} blocks", bytes / 1024);
        }
        let mut kinds: HashMap<String, usize> = HashMap::new();
        let mut commit: HashMap<String, usize> = HashMap::new();
        let mut regions = Vec::new();
        let mut stacks = std::collections::HashSet::new();
        let mut address = 0;
        while let Some(region) = query(address) {
            if region.state == COMMITTED {
                if region.protect & GUARD != 0 {
                    stacks.insert(region.allocation);
                }
                regions.push(region);
            }
            address = region.base + region.size;
        }
        for r in &regions {
            let private = private_pages(r.base, r.size);
            let kind = match r.kind {
                0x100_0000 => format!("image {}", file_name(r.base).unwrap_or_default()),
                0x4_0000 => match file_name(r.base) {
                    Some(name) => format!("file {name}"),
                    None => format!("section of {} KiB", r.size / 1024),
                },
                _ => match heaps.get(&r.allocation) {
                    Some(i) => format!("heap {i}"),
                    None if stacks.contains(&r.allocation) => "stacks".into(),
                    None if r.size >= 256 * 1024 => format!("block of {} KiB", r.size / 1024),
                    None => "small blocks".into(),
                },
            };
            if r.kind == 0x2_0000 {
                *commit.entry(kind.clone()).or_default() += r.size;
            }
            *kinds.entry(kind).or_default() += private;
        }
        let images: usize = kinds
            .iter()
            .filter(|(k, _)| k.starts_with("image "))
            .map(|(_, n)| n)
            .sum();
        println!("COST images together {} KiB", images / 1024);
        super::print(kinds);
        let mut commit: Vec<_> = commit.into_iter().collect();
        commit.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        for (kind, n) in commit.iter().take(12) {
            println!("COST committed {:>7} KiB {kind}", n / 1024);
        }
    }
}
