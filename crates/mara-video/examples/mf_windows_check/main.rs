//! Copy this executable and the generated media directory to a Windows PC.
//! It writes one text result and stops its child if the shared deadline expires.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../../tests/mf_windows/cases.rs"]
mod cases;
#[cfg(windows)]
#[path = "../../tests/mf_windows/faults.rs"]
mod faults;
#[cfg(windows)]
mod measure;
#[cfg(windows)]
#[path = "../../tests/mf_windows/network.rs"]
mod network;
#[cfg(windows)]
#[path = "../../tests/mf_windows/support.rs"]
mod support;

#[cfg(not(windows))]
fn main() {
    eprintln!("This check runs on Windows.");
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    win::run().map_or(std::process::ExitCode::FAILURE, |ok| {
        if ok {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        }
    })
}

#[cfg(windows)]
mod win {
    use std::fs::{File, OpenOptions};
    use std::io::{self, Write};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::{cases, faults, measure};

    pub fn run() -> io::Result<bool> {
        let mut args = std::env::args_os().skip(1);
        let command = args.next();
        if let Some(stage) = command
            .as_deref()
            .and_then(|stage| stage.to_str())
            .filter(|arg| arg.starts_with("--"))
        {
            let media = PathBuf::from(args.next().ok_or(io::ErrorKind::InvalidInput)?);
            let result = PathBuf::from(args.next().ok_or(io::ErrorKind::InvalidInput)?);
            let scratch = PathBuf::from(args.next().ok_or(io::ErrorKind::InvalidInput)?);
            return child(stage, &media, &result, &scratch);
        }
        let media = command.map_or_else(|| PathBuf::from("media"), PathBuf::from);
        let result = args
            .next()
            .map_or_else(|| PathBuf::from("mara-video-result.txt"), PathBuf::from);
        let mut report = File::create(&result)?;
        let scratch = result.with_extension(format!("mf-check-{}", std::process::id()));
        std::fs::create_dir(&scratch)?;
        writeln!(
            report,
            "Mara Media Foundation and WASAPI, silent and windowless"
        )?;
        let deadline = Instant::now() + Duration::from_secs(173);
        let mut ok = true;
        // The minute of sound needs hardly any processor time, so the tests share it.
        // Measurements run alone.
        let phases: [&[(&str, &str)]; 4] = [
            &[("--tests", "silent"), ("--sound", "device")],
            &[("--no-device", "none")],
            &[("--bench", "silent")],
            &[("--leaks", "fakesink")],
        ];
        for stages in phases {
            let mut workers = Vec::new();
            for (stage, sink) in stages {
                let worker = Command::new(std::env::current_exe()?)
                    .arg(stage)
                    .arg(&media)
                    .arg(&result)
                    .arg(&scratch)
                    .env("MARA_VIDEO_AUDIO_SINK", sink)
                    .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()?;
                workers.push((stage, worker));
            }
            for (stage, worker) in &mut workers {
                let status = loop {
                    let status = worker.try_wait()?;
                    if status.is_some() || Instant::now() >= deadline {
                        break status;
                    }
                    thread::sleep(Duration::from_millis(50));
                };
                let failure = match status {
                    Some(status) if status.success() => continue,
                    Some(status) => format!("Failed phase {stage}: {status}\n"),
                    None => {
                        let _ = worker.kill();
                        let _ = worker.wait();
                        format!("TIMEOUT {stage}\n")
                    }
                };
                ok = false;
                let mut report = OpenOptions::new().append(true).open(&result)?;
                report.write_all(failure.as_bytes())?;
            }
            if Instant::now() >= deadline {
                let _ = std::fs::remove_dir_all(&scratch);
                return Ok(false);
            }
        }
        std::fs::remove_dir_all(&scratch)?;
        let mut report = OpenOptions::new().append(true).open(&result)?;
        writeln!(report, "{}", if ok { "PASS" } else { "FAIL" })?;
        Ok(ok)
    }

    fn child(stage: &str, media: &Path, result: &Path, scratch: &Path) -> io::Result<bool> {
        let mut report = OpenOptions::new().append(true).open(result)?;
        let panic_report = result.to_owned();
        std::panic::set_hook(Box::new(move |panic| {
            if let Ok(mut report) = OpenOptions::new().append(true).open(&panic_report) {
                let _ = writeln!(report, "{panic}");
            }
        }));
        let mut ok = true;
        match stage {
            "--tests" => {
                ok &= case(&mut report, "lazy startup", measure::lazy)?;
                for (name, check) in cases::CASES {
                    ok &= case(&mut report, name, || check(media, scratch))?;
                }
            }
            "--no-device" => {
                ok &= case(&mut report, "no output device", || {
                    cases::no_device(media, scratch)
                })?
            }
            "--sound" => {
                ok &= case(&mut report, "sound clock at volume 0", || {
                    faults::sound_clock(media, scratch)
                })?
            }
            "--bench" => {
                ok &= case(&mut report, "CPU and GPU pixels", || measure::pixels(media))?;
                for round in 1..=3 {
                    for gpu in [false, true] {
                        let name =
                            format!("{} renderer round {round}", if gpu { "GPU" } else { "CPU" });
                        ok &= case(&mut report, &name, || measure::cpu(media, gpu))?;
                    }
                }
            }
            "--leaks" => {
                ok &= case(&mut report, "open/close", || {
                    measure::leaks(media, |line| {
                        let mut report = OpenOptions::new()
                            .append(true)
                            .open(result)
                            .expect("append checkpoint");
                        writeln!(report, "{line}").expect("write checkpoint");
                    })
                })?;
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
        Ok(ok)
    }

    /// Writes a result at once, so that phases that run together do not mix their lines.
    fn case(report: &mut File, name: &str, check: impl FnOnce() -> String) -> io::Result<bool> {
        let start = Instant::now();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)) {
            Ok(message) => {
                let line = format!("PASS {name} ({:?})\n{message}\n", start.elapsed());
                report.write_all(line.as_bytes())?;
                Ok(true)
            }
            Err(failure) => {
                let detail = failure
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| failure.downcast_ref::<&str>().copied())
                    .unwrap_or("non-text panic");
                let line = format!("FAIL {name} ({:?})\n{detail}\n", start.elapsed());
                report.write_all(line.as_bytes())?;
                Ok(false)
            }
        }
    }
}
