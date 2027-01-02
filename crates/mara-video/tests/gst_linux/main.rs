//! Linux GStreamer integration tests. `docs/TESTING.md` says how to run them.
//!
//! Every test runs in a process of its own, with a silent audio sink, so that a
//! crash, a leak or an environment variable of one never reaches another.

#![cfg(target_os = "linux")]

mod support;

mod faults;
mod leaks;
mod licenses;
mod network;
mod playback;
mod sync;
