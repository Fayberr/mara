pub mod json;
pub mod metrics;
pub mod scene;

use std::time::{Duration, Instant};

/// Parsed command-line options shared by windowed probes.
#[derive(Debug, Clone)]
pub struct ProbeArgs {
    pub frames: u32,
    pub idle_secs: u64,
    pub no_anim: bool,
    pub single_thread: bool,
    pub memory_hint: String,
    pub latency: u32,
    pub out_dir: String,
    pub font: Option<String>,
}

impl Default for ProbeArgs {
    fn default() -> Self {
        Self {
            frames: 300,
            idle_secs: 5,
            no_anim: false,
            single_thread: false,
            memory_hint: "usage".to_string(),
            latency: 2,
            out_dir: "probe-text-out".to_string(),
            font: None,
        }
    }
}

impl ProbeArgs {
    /// Parse CLI arguments, returning an error message on invalid values.
    pub fn parse() -> Result<Self, String> {
        let mut args = Self::default();
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--frames" => {
                    let val = it.next().ok_or("--frames requires a number")?;
                    args.frames = val
                        .parse::<u32>()
                        .map_err(|_| format!("invalid --frames value: {val}"))?;
                }
                "--idle-secs" => {
                    let val = it.next().ok_or("--idle-secs requires a number")?;
                    args.idle_secs = val
                        .parse::<u64>()
                        .map_err(|_| format!("invalid --idle-secs value: {val}"))?;
                }
                "--no-anim" => args.no_anim = true,
                "--single-thread" => args.single_thread = true,
                "--memory-hint" => {
                    let val = it.next().ok_or("--memory-hint requires performance|usage")?;
                    match val.as_str() {
                        "performance" | "usage" => args.memory_hint = val,
                        _ => {
                            return Err(format!(
                                "invalid --memory-hint value: {val} (expected performance|usage)"
                            ));
                        }
                    }
                }
                "--latency" => {
                    let val = it.next().ok_or("--latency requires 1|2")?;
                    let parsed = val
                        .parse::<u32>()
                        .map_err(|_| format!("invalid --latency value: {val}"))?;
                    if !matches!(parsed, 1 | 2) {
                        return Err(format!("invalid --latency value: {val} (expected 1|2)"));
                    }
                    args.latency = parsed;
                }
                "--out-dir" => {
                    args.out_dir = it.next().ok_or("--out-dir requires a path")?;
                }
                "--font" => {
                    args.font = Some(it.next().ok_or("--font requires a path")?);
                }
                other => return Err(format!("unknown argument: {other}")),
            }
        }
        Ok(args)
    }

    pub fn idle_duration(&self) -> Duration {
        Duration::from_secs(self.idle_secs)
    }
}

/// Statistics for a completed probe run.
#[derive(Debug, Clone)]
pub struct ProbeReport {
    pub probe: String,
    pub adapter: String,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub no_anim: bool,
    pub idle_secs: u64,
    pub first_pixel_ms: f64,
    pub frame_avg_ms: f64,
    pub frame_p99_ms: f64,
    pub idle_cpu_ms: f64,
    pub private_bytes: u64,
    pub working_set_bytes: u64,
    pub peak_working_set_bytes: u64,
    pub thread_count: u32,
    pub memory_hint: String,
    pub latency: u32,
    pub notes: String,
}

impl ProbeReport {
    pub fn to_json_line(&self) -> String {
        let mut j = json::JsonObj::new();
        j.str("probe", &self.probe);
        j.str("platform", std::env::consts::OS);
        j.str("adapter", &self.adapter);
        j.u64("width", u64::from(self.width));
        j.u64("height", u64::from(self.height));
        j.u64("frames", u64::from(self.frames));
        j.bool("no_anim", self.no_anim);
        j.u64("idle_secs", self.idle_secs);
        j.f64("first_pixel_ms", self.first_pixel_ms);
        j.f64("frame_avg_ms", self.frame_avg_ms);
        j.f64("frame_p99_ms", self.frame_p99_ms);
        j.f64("idle_cpu_ms", self.idle_cpu_ms);
        j.u64("private_bytes", self.private_bytes);
        j.u64("working_set_bytes", self.working_set_bytes);
        j.u64("peak_working_set_bytes", self.peak_working_set_bytes);
        j.u64("thread_count", u64::from(self.thread_count));
        j.str("memory_hint", &self.memory_hint);
        j.u64("latency", u64::from(self.latency));
        if !self.notes.is_empty() {
            j.str("notes", &self.notes);
        }
        j.finish()
    }
}

/// Compute average and p99 frame times in milliseconds.
pub fn frame_stats_ms(samples: &[f64]) -> (f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let sum: f64 = samples.iter().copied().sum();
    let avg = sum / samples.len() as f64;
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let idx = ((sorted.len() as f64 * 0.99).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    (avg, sorted[idx])
}

/// Elapsed milliseconds since `start`.
pub fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// Build a `ProbeReport` from runtime measurements and a current OS snapshot.
pub fn build_report(
    probe: &str,
    adapter: &str,
    args: &ProbeArgs,
    first_pixel_ms: f64,
    frame_samples_ms: &[f64],
    idle_cpu_ms: f64,
    notes: &str,
) -> ProbeReport {
    let mem = metrics::process_memory();
    let threads = metrics::thread_count();
    let (frame_avg_ms, frame_p99_ms) = frame_stats_ms(frame_samples_ms);
    ProbeReport {
        probe: probe.to_string(),
        adapter: adapter.to_string(),
        width: scene::WIDTH,
        height: scene::HEIGHT,
        frames: if args.no_anim { 0 } else { args.frames },
        no_anim: args.no_anim,
        idle_secs: args.idle_secs,
        first_pixel_ms,
        frame_avg_ms,
        frame_p99_ms,
        idle_cpu_ms,
        private_bytes: mem.private_bytes,
        working_set_bytes: mem.working_set_bytes,
        peak_working_set_bytes: mem.peak_working_set_bytes,
        thread_count: threads,
        memory_hint: args.memory_hint.clone(),
        latency: args.latency,
        notes: notes.to_string(),
    }
}
