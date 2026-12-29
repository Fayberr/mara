/// Process memory snapshot in bytes.
#[derive(Debug, Clone, Copy, Default)]
pub struct MemoryStats {
    pub private_bytes: u64,
    pub working_set_bytes: u64,
    pub peak_working_set_bytes: u64,
}

/// Read current process memory counters.
pub fn process_memory() -> MemoryStats {
    os::process_memory()
}

/// Read cumulative process CPU time (user + kernel) in milliseconds.
pub fn process_cpu_ms() -> f64 {
    os::process_cpu_ms()
}

/// Read current process thread count.
pub fn thread_count() -> u32 {
    os::thread_count()
}

#[cfg(target_os = "linux")]
mod os {
    use super::MemoryStats;
    use std::fs;

    const SC_CLK_TCK: i32 = 2;

    unsafe extern "C" {
        fn sysconf(name: i32) -> i64;
    }

    fn parse_kb_value(line: &str) -> Option<u64> {
        let kb = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
        kb.checked_mul(1024)
    }

    pub fn process_memory() -> MemoryStats {
        let mut stats = MemoryStats::default();
        if let Ok(rollup) = fs::read_to_string("/proc/self/smaps_rollup") {
            let mut private_clean = 0_u64;
            let mut private_dirty = 0_u64;
            for line in rollup.lines() {
                if line.starts_with("Private_Clean:") {
                    private_clean = parse_kb_value(line).unwrap_or(0);
                } else if line.starts_with("Private_Dirty:") {
                    private_dirty = parse_kb_value(line).unwrap_or(0);
                } else if line.starts_with("Rss:") {
                    stats.working_set_bytes = parse_kb_value(line).unwrap_or(0);
                }
            }
            stats.private_bytes = private_clean.saturating_add(private_dirty);
        }

        if let Ok(status) = fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if line.starts_with("VmHWM:") {
                    stats.peak_working_set_bytes = parse_kb_value(line).unwrap_or(0);
                } else if line.starts_with("VmRSS:") && stats.working_set_bytes == 0 {
                    stats.working_set_bytes = parse_kb_value(line).unwrap_or(0);
                }
            }
        }
        stats
    }

    pub fn process_cpu_ms() -> f64 {
        let Ok(stat) = fs::read_to_string("/proc/self/stat") else {
            return 0.0;
        };
        // comm field may contain spaces or parens, so split after the last ')'.
        let Some(after_comm) = stat.rsplit_once(')').map(|(_, rest)| rest) else {
            return 0.0;
        };
        let fields: Vec<&str> = after_comm.split_whitespace().collect();
        // After ')': field 0 is state (proc field 3). utime is proc field 14 (idx 11),
        // stime is proc field 15 (idx 12).
        let utime = fields
            .get(11)
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let stime = fields
            .get(12)
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        // SAFETY: sysconf(_SC_CLK_TCK) is a read-only POSIX query with no pointers or aliasing.
        let ticks_per_sec = unsafe { sysconf(SC_CLK_TCK) };
        if ticks_per_sec <= 0 {
            return 0.0;
        }
        ((utime.saturating_add(stime)) as f64 / ticks_per_sec as f64) * 1000.0
    }

    pub fn thread_count() -> u32 {
        let Ok(status) = fs::read_to_string("/proc/self/status") else {
            return 0;
        };
        for line in status.lines() {
            if line.starts_with("Threads:") {
                return line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0);
            }
        }
        0
    }
}

#[cfg(windows)]
mod os {
    use super::MemoryStats;
    use std::mem::size_of;
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, GetProcessTimes,
    };

    pub fn process_memory() -> MemoryStats {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        // SAFETY: `counters` is properly initialized and sized for PROCESS_MEMORY_COUNTERS_EX.
        let ok = unsafe {
            GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), counters.cb)
        };
        if ok.is_err() {
            return MemoryStats::default();
        }
        MemoryStats {
            private_bytes: counters.PrivateUsage as u64,
            working_set_bytes: counters.WorkingSetSize as u64,
            peak_working_set_bytes: counters.PeakWorkingSetSize as u64,
        }
    }

    fn filetime_to_100ns(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    pub fn process_cpu_ms() -> f64 {
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: All out-pointers reference valid initialized stack locals.
        let ok = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &raw mut creation,
                &raw mut exit,
                &raw mut kernel,
                &raw mut user,
            )
        };
        if ok.is_err() {
            return 0.0;
        }
        let total_100ns = filetime_to_100ns(kernel).saturating_add(filetime_to_100ns(user));
        total_100ns as f64 / 10_000.0
    }

    pub fn thread_count() -> u32 {
        // SAFETY: GetCurrentProcessId takes no arguments and cannot fail.
        let pid = unsafe { GetCurrentProcessId() };
        // SAFETY: CreateToolhelp32Snapshot with TH32CS_SNAPTHREAD enumerates system threads.
        let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }) else {
            return 0;
        };
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut count = 0_u32;
        // SAFETY: `snap` is valid and `entry.dwSize` is initialized.
        let mut ok = unsafe { Thread32First(snap, &raw mut entry) }.is_ok();
        while ok {
            if entry.th32OwnerProcessID == pid {
                count = count.saturating_add(1);
            }
            // SAFETY: `snap` is valid and `entry` stays initialized with dwSize.
            ok = unsafe { Thread32Next(snap, &raw mut entry) }.is_ok();
        }
        // SAFETY: `snap` was returned by CreateToolhelp32Snapshot and is closed once.
        let _ = unsafe { CloseHandle(snap) };
        count
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod os {
    use super::MemoryStats;

    pub fn process_memory() -> MemoryStats {
        MemoryStats::default()
    }

    pub fn process_cpu_ms() -> f64 {
        0.0
    }

    pub fn thread_count() -> u32 {
        0
    }
}
