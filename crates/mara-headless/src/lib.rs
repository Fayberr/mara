//! Headless rendering, CLI inspection, scripting, daemon mode, and clip
//! recording for Mara applications.

pub mod cli;
pub mod daemon;
pub mod json;
pub mod script;
mod session;
pub mod strip;
mod target;
pub mod tree_json;
pub mod video;

pub use cli::{CliArgs, MountOptions, SceneSpec, WindowSpec, has_headless_args, run_cli};
pub use daemon::{DaemonReply, exec_command, exec_command_line, run_daemon, run_daemon_io};
pub use mara_testing::{LintConfig, LintReport, Pixels, Query, fonts};
pub use script::{Script, run_script};
pub use session::{
    Backend, FrameRecord, FrameSink, GpuDiff, HeadlessConfig, HeadlessSession, WindowBridge,
};
pub use strip::{StripCollector, apply_overlays};
pub use target::HeadlessTarget;
pub use video::{ClipMetadata, TraceWriter, VideoConfig, VideoEncoder, write_clip_sidecar};

use std::fmt;

/// Error returned by headless rendering, script replay, linting, and CLI operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeadlessError {
    InvalidArg(String),
    Io(String),
    Script(String),
    Query(String),
    DamageMismatch(String),
    Gpu(String),
    Lint(String),
    Timeout(String),
    Video(String),
}

impl fmt::Display for HeadlessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArg(m) => write!(f, "invalid argument: {m}"),
            Self::Io(m) => write!(f, "I/O error: {m}"),
            Self::Script(m) => write!(f, "script error: {m}"),
            Self::Query(m) => write!(f, "query error: {m}"),
            Self::DamageMismatch(m) => write!(f, "{m}"),
            Self::Gpu(m) => write!(f, "GPU error: {m}"),
            Self::Lint(m) => write!(f, "{m}"),
            Self::Timeout(m) => write!(f, "timeout: {m}"),
            Self::Video(m) => write!(f, "video error: {m}"),
        }
    }
}

impl std::error::Error for HeadlessError {}
