use std::{cell::Cell, rc::Rc};

use mara::prelude::*;

#[derive(Clone, Default)]
pub struct Monitor(Rc<Cell<Option<FramePresented>>>);

#[derive(Clone, Copy, PartialEq)]
pub struct Sample {
    pub frame_ms: Option<f64>,
    pub memory: Memory,
}

/// The memory of this process in RAM: what only it uses, and everything including the code and
/// files it shares with other programs.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Memory {
    pub own: Option<u64>,
    pub total: Option<u64>,
}

impl Monitor {
    pub fn presented(&self, frame: FramePresented) {
        self.0.set(Some(frame));
    }

    pub fn sample(&self) -> Sample {
        Sample {
            frame_ms: self
                .0
                .get()
                .map(|frame| (frame.submitted_at - frame.started_at).as_secs_f64() * 1000.0),
            memory: memory(),
        }
    }
}

#[cfg(target_os = "linux")]
fn memory() -> Memory {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let bytes = |key: &str| {
        let line = status.lines().find_map(|line| line.strip_prefix(key))?;
        let kib = line.split_ascii_whitespace().next()?.parse::<u64>().ok()?;
        kib.checked_mul(1024)
    };
    Memory {
        own: bytes("RssAnon:"),
        total: bytes("VmRSS:"),
    }
}

#[cfg(windows)]
fn memory() -> Memory {
    use std::{ffi::c_void, mem::size_of};

    /// `PROCESS_MEMORY_COUNTERS_EX2`, known since Windows 10 22H2.
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        bytes: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_nonpaged_pool: usize,
        nonpaged_pool: usize,
        pagefile: usize,
        peak_pagefile: usize,
        private_commit: usize,
        private_working_set: usize,
        shared_commit: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
    }

    #[link(name = "psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCounters,
            size: u32,
        ) -> i32;
    }

    let read = |size: usize| {
        let mut counters = ProcessMemoryCounters {
            bytes: size as u32,
            ..ProcessMemoryCounters::default()
        };
        // SAFETY: the OS-owned pseudo-handle is valid for this process. The initialized
        // repr(C) buffer stays live for the call and is at least as large as the size given.
        let ok =
            unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size as u32) != 0 };
        ok.then_some(counters)
    };
    if let Some(counters) = read(size_of::<ProcessMemoryCounters>()) {
        return Memory {
            own: Some(counters.private_working_set as u64),
            total: Some(counters.working_set as u64),
        };
    }
    // An older Windows refuses the larger size: it can still tell the total.
    let basic = std::mem::offset_of!(ProcessMemoryCounters, private_commit);
    Memory {
        own: None,
        total: read(basic).map(|counters| counters.working_set as u64),
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn memory() -> Memory {
    Memory::default()
}
