use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use mara_visuals::{
    Case, Check,
    image::{Picture, Result},
    reference, runner,
};

const SHELL: &str = if cfg!(windows) {
    "chrome-headless-shell.exe"
} else {
    "chrome-headless-shell"
};

fn executable() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("MARA_VISUALS_BROWSER") {
        return Ok(path.into());
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok_or("no home directory; set MARA_VISUALS_BROWSER to the Chromium headless shell")?;
    let cache = PathBuf::from(home).join(".cache/ms-playwright");
    let mut shells = Vec::new();
    if let Ok(entries) = fs::read_dir(cache) {
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let revision = name
                .to_str()
                .and_then(|name| name.strip_prefix("chromium_headless_shell-"))
                .and_then(|revision| revision.parse::<u32>().ok());
            if let Some(revision) = revision {
                for directory in fs::read_dir(entry.path())? {
                    let path = directory?.path().join(SHELL);
                    if path.is_file() {
                        shells.push((revision, path));
                    }
                }
            }
        }
    }
    shells
        .into_iter()
        .max()
        .map(|(_, path)| path)
        .ok_or_else(|| {
            "Chromium headless shell not found; set MARA_VISUALS_BROWSER to its path".into()
        })
}

// Chromium 161 on ARM Linux, calibrated on sizes, weights and wrapped text.
// With optical sizing off, mean channel deltas across the three were 0.37-0.55
// with slight hinting, 1.17-1.40 with none, and 4.78-7.21 with medium/full
// (the default matched full). Slight with --disable-lcd-text gave 1.49-2.20;
// keeping LCD on matches Mara's subpixel coverage. Disabling font subpixel
// positioning changed none of those slight-hinting captures. Leaving optical
// sizing on changed glyph advances and raised the mean to 5.05-8.74.
const FLAGS: &[&str] = &[
    "--headless",
    "--no-sandbox",
    "--disable-dev-shm-usage",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-sync",
    "--no-proxy-server",
    "--host-resolver-rules=MAP * ~NOTFOUND",
    "--allow-file-access-from-files",
    "--hide-scrollbars",
    "--disable-gpu",
    "--font-render-hinting=slight",
    "--force-color-profile=srgb",
    "--virtual-time-budget=3000",
    "--timeout=10000",
];

/// Encodes path characters without changing the wrapped HTML or its digest across checkouts.
fn file_url(path: &Path) -> String {
    use std::fmt::Write;
    #[cfg(unix)]
    use std::os::unix::ffi::OsStrExt;

    #[cfg(unix)]
    let bytes = path.as_os_str().as_bytes();
    #[cfg(not(unix))]
    let normalized = path.to_string_lossy().replace('\\', "/");
    #[cfg(not(unix))]
    let bytes = normalized.as_bytes();

    let mut url = String::from(if bytes.starts_with(b"/") {
        "file://"
    } else {
        "file:///"
    });
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"/-._~:".contains(&byte) {
            url.push(char::from(byte));
        } else {
            let _ = write!(url, "%{byte:02X}");
        }
    }
    url
}

fn screenshot(browser: &Path, stage: &Path, case: &Case) -> Result<PathBuf> {
    let html = stage.join(format!("{}.html", case.id));
    let png = stage.join(format!("{}.png", case.id));
    fs::write(&html, reference::html(case))?;
    let output = Command::new(browser)
        .args(FLAGS)
        .arg(format!("--window-size={},{}", case.size.0, case.size.1))
        .arg(format!("--force-device-scale-factor={}", case.scale))
        .arg(option_path(
            "--user-data-dir=",
            &stage.join(format!("profile-{}", case.id)),
        ))
        .arg(option_path("--screenshot=", &png))
        .arg(file_url(&html))
        .output()?;
    if !output.status.success() || !png.is_file() {
        return Err(format!(
            "Chromium {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let actual = Picture::load(&png)?.size;
    let expected = (
        (case.size.0 as f32 * case.scale).round() as u32,
        (case.size.1 as f32 * case.scale).round() as u32,
    );
    if actual != expected {
        return Err(format!(
            "Chromium produced {}x{}, expected {}x{}",
            actual.0, actual.1, expected.0, expected.1
        )
        .into());
    }
    Ok(png)
}

fn option_path(prefix: &str, path: &Path) -> OsString {
    let mut arg = OsString::from(prefix);
    arg.push(path);
    arg
}

fn copy_directory(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir(to)?;
    if from.is_dir() {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                copy_directory(&entry.path(), &target)?;
            } else if kind.is_file() {
                fs::copy(entry.path(), target)?;
            }
        }
    }
    Ok(())
}

struct Stage(PathBuf);

impl Stage {
    fn new(refs: &Path) -> Result<Self> {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = refs.join(format!(".refresh-{}-{nonce}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }

    fn copy_assets(&self) -> Result<()> {
        let crate_root = reference::root();
        copy_directory(&crate_root.join("assets"), &self.0.join("assets"))?;
        copy_directory(
            &crate_root.join("../../assets/test-fonts"),
            &self.0.join("test-fonts"),
        )
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn save_reference(
    case: &Case,
    result: Result<PathBuf>,
    hashes: &mut BTreeMap<String, u64>,
    stage: &Path,
) -> Result<()> {
    let path = result?;
    fs::rename(path, reference::path(case))?;
    let digest_changed = match case.check {
        Check::Browser(_) => {
            let digest = reference::digest(case);
            hashes.insert(case.id.to_owned(), digest) != Some(digest)
        }
        Check::Own(_) => hashes.remove(case.id).is_some(),
    };
    if digest_changed {
        let source = stage.join(reference::MANIFEST);
        fs::write(&source, reference::manifest(hashes))?;
        fs::rename(
            source,
            reference::root().join("refs").join(reference::MANIFEST),
        )?;
    }
    println!("refreshed {}", case.id);
    Ok(())
}

pub fn refresh(cases: &[&Case], force: bool) -> Result<()> {
    // Lock an existing file so concurrent refreshes in one checkout serialize manifest updates.
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(reference::root().join("Cargo.toml"))?;
    lock.lock()?;
    let mut hashes = reference::hashes()?;
    let mut own = Vec::new();
    let mut browser = Vec::new();
    for &case in cases {
        match case.check {
            Check::Browser(_)
                if force
                    || !reference::path(case).is_file()
                    || hashes.get(case.id) != Some(&reference::digest(case)) =>
            {
                browser.push(case)
            }
            Check::Own(_)
                if force || !reference::path(case).is_file() || hashes.contains_key(case.id) =>
            {
                own.push(case)
            }
            _ => {}
        }
    }
    if own.is_empty() && browser.is_empty() {
        println!("All selected references are current.");
        return Ok(());
    }

    let refs = reference::root().join("refs");
    fs::create_dir_all(&refs)?;
    let stage = Stage::new(&refs)?;
    let mut failures = Vec::new();
    for case in own {
        let result = runner::capture(case).and_then(|(picture, idle_error)| {
            if let Some(error) = idle_error {
                return Err(error.into());
            }
            let path = stage.0.join(format!("{}.png", case.id));
            picture.save(&path)?;
            Ok(path)
        });
        if let Err(error) = save_reference(case, result, &mut hashes, &stage.0) {
            failures.push(format!("{}: {error}", case.id));
        }
    }

    if !browser.is_empty() {
        stage.copy_assets()?;
        let executable = executable()?;
        // Three independent processes, each with a fresh Chromium profile.
        for batch in browser.chunks(3) {
            let results = std::thread::scope(|scope| {
                let jobs: Vec<_> = batch
                    .iter()
                    .map(|&case| {
                        let (executable, stage) = (&executable, &stage.0);
                        (
                            case,
                            scope.spawn(move || screenshot(executable, stage, case)),
                        )
                    })
                    .collect();
                jobs.into_iter()
                    .map(|(case, job)| {
                        (
                            case,
                            job.join()
                                .unwrap_or_else(|_| Err("screenshot worker panicked".into())),
                        )
                    })
                    .collect::<Vec<_>>()
            });
            for (case, result) in results {
                if let Err(error) = save_reference(case, result, &mut hashes, &stage.0) {
                    failures.push(format!("{}: {error}", case.id));
                }
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n").into())
    }
}
