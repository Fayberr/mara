//! Opt-in signed auto-update flow with background download, swap, and rollback.
//!
//! Mara runs no update server and performs no silent network access: an app must
//! construct an [`Updater`] with its own HTTPS manifest URL and Ed25519 public
//! key and explicitly call [`Updater::check`].
//!
//! Cryptographic verification uses `ed25519-dalek` (`verify_strict`) and `sha2`.
//! HTTP goes through [`HttpClient`]. Apps that want a built-in HTTPS client
//! enable the `update-http` feature to use [`UreqHttpClient`]; apps that bring
//! their own client pay zero TLS compile time or binary size.

pub mod manifest;

use crate::{DesktopError, Result};
pub use manifest::{
    MANIFEST_FORMAT, Manifest, ManifestFile, Version, current_platform, from_hex_array, to_hex,
};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

const STATE_FILE: &str = "update-state.txt";
const MAX_MANIFEST_BYTES: u64 = 128 * 1024;
const MAX_FAILED_LAUNCHES: u32 = 2;
#[cfg(feature = "update-http")]
const MAX_REDIRECTS: u32 = 5;

/// Summary of a downloaded artifact returned by [`HttpClient::download_to`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadSummary {
    /// Total bytes written to the destination file.
    pub bytes: u64,
    /// SHA-256 digest of the bytes written.
    pub sha256: [u8; 32],
}

/// Pluggable HTTP transport for update checks and downloads.
pub trait HttpClient: Send + Sync {
    /// Downloads a small response body (such as the signed manifest) up to `max_bytes`.
    fn get(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>>;

    /// Streams `url` into `dest`, invoking `on_progress(downloaded, total_opt)` as chunks arrive.
    ///
    /// Should abort promptly when `cancel` becomes `true` or when `max_bytes` is exceeded.
    fn download_to(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<DownloadSummary>;
}

/// Default HTTPS client backed by `ureq` with native TLS (Schannel / OpenSSL).
///
/// Follows redirects manually so every redirect hop is checked to remain on
/// `https://` unless `allow_http` is explicitly enabled.
#[cfg(feature = "update-http")]
#[derive(Clone, Debug)]
pub struct UreqHttpClient {
    allow_http: bool,
}

#[cfg(feature = "update-http")]
impl Default for UreqHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "update-http")]
impl UreqHttpClient {
    /// Creates a new HTTPS-only client (redirects must remain on `https://`).
    pub fn new() -> Self {
        Self { allow_http: false }
    }

    /// Creates a client that permits `http://` for local integration tests only.
    pub fn allowing_http_for_tests() -> Self {
        Self { allow_http: true }
    }

    fn get_following_safe_redirects(
        &self,
        initial_url: &str,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let agent = ureq::Agent::config_builder()
            .max_redirects(0)
            .build()
            .new_agent();
        let mut current = initial_url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            validate_url_scheme(&current, self.allow_http)?;
            let resp = agent
                .get(&current)
                .call()
                .map_err(|e| DesktopError::Protocol(format!("http request failed: {e}")))?;
            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok()) else {
                    return Err(DesktopError::Protocol(
                        "redirect missing Location header".into(),
                    ));
                };
                current = resolve_redirect_url(&current, loc, self.allow_http)?;
                continue;
            }
            return Ok(resp);
        }
        Err(DesktopError::Protocol("too many redirects".into()))
    }
}

/// Validates and resolves a redirect `Location` target, enforcing HTTPS when `allow_http` is false.
pub fn resolve_redirect_url(base_url: &str, location: &str, allow_http: bool) -> Result<String> {
    let resolved = if location.contains("://") {
        location.to_string()
    } else if location.starts_with("//") {
        let scheme = base_url
            .split_once("://")
            .map(|(s, _)| s)
            .unwrap_or("https");
        format!("{scheme}:{location}")
    } else if location.starts_with('/') {
        let (scheme, rest) = base_url
            .split_once("://")
            .ok_or_else(|| DesktopError::InvalidInput(format!("invalid base URL {base_url:?}")))?;
        let authority = rest.split('/').next().unwrap_or(rest);
        format!("{scheme}://{authority}{location}")
    } else {
        let base_dir = base_url
            .rfind('/')
            .map(|i| &base_url[..=i])
            .unwrap_or(base_url);
        format!("{base_dir}{location}")
    };
    validate_url_scheme(&resolved, allow_http)?;
    Ok(resolved)
}

#[cfg(feature = "update-http")]
impl HttpClient for UreqHttpClient {
    fn get(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>> {
        let resp = self.get_following_safe_redirects(url)?;
        let mut reader = resp.into_body().into_reader().take(max_bytes + 1);
        let mut buf = Vec::new();
        reader.read_to_end(&mut buf)?;
        if buf.len() as u64 > max_bytes {
            return Err(DesktopError::Protocol("manifest exceeds size limit".into()));
        }
        Ok(buf)
    }

    fn download_to(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<DownloadSummary> {
        let resp = self.get_following_safe_redirects(url)?;
        let total = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        if let Some(len) = total
            && len > max_bytes
        {
            return Err(DesktopError::Protocol("download exceeds size limit".into()));
        }
        let mut reader = resp.into_body().into_reader();
        if let Some(parent) = dest.parent() {
            ensure_private_dir(parent)?;
        }
        let mut file = open_private_new(dest)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 16 * 1024];
        let mut bytes = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(DesktopError::Os("download cancelled".into()));
            }
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            bytes = bytes.saturating_add(n as u64);
            if bytes > max_bytes {
                return Err(DesktopError::Protocol("download exceeds size limit".into()));
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            on_progress(bytes, total);
        }
        file.sync_all()?;
        Ok(DownloadSummary {
            bytes,
            sha256: hasher.finalize().into(),
        })
    }
}

/// Configuration for [`Updater`].
#[derive(Clone, Debug)]
pub struct UpdateConfig {
    /// Expected `app=` value inside the signed manifest.
    pub app_id: String,
    /// Currently running application version.
    pub current_version: Version,
    /// Expected `platform=` value (defaults to [`current_platform`]).
    pub platform: String,
    /// App-chosen HTTPS manifest URL.
    pub manifest_url: String,
    /// Embedded Ed25519 public key used to verify manifests.
    pub public_key: [u8; 32],
    /// Local directory for staged downloads and rollback state (must be owner-only).
    pub state_dir: PathBuf,
    /// Maximum allowed artifact download size in bytes.
    pub max_download_bytes: u64,
    /// Permits plain `http://` URLs. Keep `false` in production; useful for local tests.
    pub allow_http: bool,
}

impl UpdateConfig {
    /// Creates a production config requiring HTTPS URLs and enforcing a 256 MiB download cap.
    pub fn new(
        app_id: impl Into<String>,
        current_version: Version,
        manifest_url: impl Into<String>,
        public_key: [u8; 32],
        state_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            app_id: app_id.into(),
            current_version,
            platform: current_platform(),
            manifest_url: manifest_url.into(),
            public_key,
            state_dir: state_dir.into(),
            max_download_bytes: 256 * 1024 * 1024,
            allow_http: false,
        }
    }
}

/// Verified update available for download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Verified manifest fields.
    pub manifest: Manifest,
    /// Parsed target version.
    pub version: Version,
}

/// Download progress snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    /// Bytes received so far.
    pub downloaded: u64,
    /// Total bytes if known.
    pub total: Option<u64>,
}

/// A verified update artifact staged on disk in an owner-only folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedUpdate {
    /// Path to the verified staged artifact inside `state_dir`.
    pub path: PathBuf,
    /// Verified manifest metadata.
    pub manifest: Manifest,
}

/// Outcome returned by [`begin_launch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchStatus {
    /// Normal startup with no pending update.
    Normal,
    /// A newly swapped version is starting for attempt `attempt` (1-based).
    Pending {
        version: String,
        previous_version: String,
        attempt: u32,
    },
    /// The new version failed to reach its first frame twice and was rolled back.
    RolledBack {
        failed_version: String,
        restored_version: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WatchdogState {
    version: String,
    previous_version: String,
    backup: PathBuf,
    attempts: u32,
}

/// Handle to a background update download.
pub struct DownloadTask {
    cancel: Arc<AtomicBool>,
    handle: Option<JoinHandle<Result<StagedUpdate>>>,
    progress: Arc<Mutex<DownloadProgress>>,
}

impl std::fmt::Debug for DownloadTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DownloadTask")
            .field("finished", &self.is_finished())
            .finish()
    }
}

impl DownloadTask {
    /// Returns the latest download progress.
    pub fn progress(&self) -> DownloadProgress {
        self.progress
            .lock()
            .map(|p| p.clone())
            .unwrap_or(DownloadProgress {
                downloaded: 0,
                total: None,
            })
    }

    /// Requests cancellation of the background download.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Returns `true` when the download thread has exited.
    pub fn is_finished(&self) -> bool {
        self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Waits for the download to finish and returns the verified [`StagedUpdate`].
    pub fn join(mut self) -> Result<StagedUpdate> {
        let handle = self
            .handle
            .take()
            .ok_or_else(|| DesktopError::Os("download task already joined".into()))?;
        handle
            .join()
            .map_err(|_| DesktopError::Os("download thread panicked".into()))?
    }
}

impl Drop for DownloadTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Explicit, opt-in signed updater.
pub struct Updater {
    config: UpdateConfig,
    http: Arc<dyn HttpClient>,
}

impl std::fmt::Debug for Updater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updater")
            .field("config", &self.config)
            .finish()
    }
}

impl Updater {
    /// Creates an updater with an explicit HTTP transport. No network call happens here.
    pub fn new(config: UpdateConfig, http: Arc<dyn HttpClient>) -> Self {
        Self { config, http }
    }

    /// Fetches and strictly verifies the signed manifest, returning `Some` only if newer.
    pub fn check(&self) -> Result<Option<UpdateInfo>> {
        validate_url_scheme(&self.config.manifest_url, self.config.allow_http)?;
        let raw = self
            .http
            .get(&self.config.manifest_url, MAX_MANIFEST_BYTES)?;
        let manifest = Manifest::parse_and_verify(&raw, &self.config.public_key)?;
        self.validate_manifest(&manifest)?;
        let version = Version::parse(&manifest.version)?;
        if version > self.config.current_version {
            Ok(Some(UpdateInfo { manifest, version }))
        } else {
            Ok(None)
        }
    }

    /// Downloads and verifies `info` on a background thread, calling `on_progress` as bytes arrive.
    pub fn download_in_background<F>(&self, info: UpdateInfo, mut on_progress: F) -> DownloadTask
    where
        F: FnMut(DownloadProgress) + Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(DownloadProgress {
            downloaded: 0,
            total: Some(info.manifest.size),
        }));
        let cfg = self.config.clone();
        let http = Arc::clone(&self.http);
        let cancel_bg = Arc::clone(&cancel);
        let progress_bg = Arc::clone(&progress);
        let handle = thread::spawn(move || {
            download_and_verify(
                &cfg,
                http.as_ref(),
                &info.manifest,
                &cancel_bg,
                &mut |downloaded, total| {
                    let snap = DownloadProgress {
                        downloaded,
                        total: total.or(Some(info.manifest.size)),
                    };
                    if let Ok(mut guard) = progress_bg.lock() {
                        *guard = snap.clone();
                    }
                    on_progress(snap);
                },
            )
        });
        DownloadTask {
            cancel,
            handle: Some(handle),
            progress,
        }
    }

    /// Downloads and verifies `info` synchronously on the current thread.
    pub fn download(&self, info: &UpdateInfo) -> Result<StagedUpdate> {
        let cancel = AtomicBool::new(false);
        download_and_verify(
            &self.config,
            self.http.as_ref(),
            &info.manifest,
            &cancel,
            &mut |_, _| {},
        )
    }

    /// Swaps a verified staged artifact into `current_exe` and arms the rollback watchdog.
    ///
    /// Reads the staged file through a single `O_NOFOLLOW` descriptor inside the
    /// verified owner-only `state_dir`, hashing the exact bytes copied into the
    /// sibling temp file before replacing `current_exe`.
    pub fn stage_swap(&self, current_exe: &Path, staged: &StagedUpdate) -> Result<()> {
        self.validate_manifest(&staged.manifest)?;
        let target_ver = Version::parse(&staged.manifest.version)?;
        if target_ver <= self.config.current_version {
            return Err(DesktopError::Protocol(format!(
                "refusing downgrade from {} to {}",
                self.config.current_version, target_ver
            )));
        }

        ensure_private_dir(&self.config.state_dir)?;
        let canonical_state = fs::canonicalize(&self.config.state_dir)?;
        let canonical_staged = fs::canonicalize(&staged.path)?;
        if !canonical_staged.starts_with(&canonical_state) {
            return Err(DesktopError::Protocol(
                "staged update path is outside private state_dir".into(),
            ));
        }

        let mut src = open_no_follow(&canonical_staged)?;
        let sibling_tmp = current_exe.with_extension("new.tmp");
        let _ = fs::remove_file(&sibling_tmp);
        let mut dst = open_private_new(&sibling_tmp)?;

        // Stream directly from the open staged handle into sibling_tmp while hashing
        // so the exact bytes installed are the exact bytes verified (no TOCTOU re-read).
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 32 * 1024];
        let mut copied = 0u64;
        let copy_res: Result<()> = (|| {
            loop {
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                copied = copied.saturating_add(n as u64);
                if copied > self.config.max_download_bytes || copied > staged.manifest.size {
                    return Err(DesktopError::Protocol(
                        "staged artifact exceeds declared size".into(),
                    ));
                }
                dst.write_all(&buf[..n])?;
                hasher.update(&buf[..n]);
            }
            dst.sync_all()?;
            Ok(())
        })();
        drop(dst);
        if let Err(err) = copy_res {
            let _ = fs::remove_file(&sibling_tmp);
            return Err(err);
        }
        let digest: [u8; 32] = hasher.finalize().into();
        if copied != staged.manifest.size || digest != staged.manifest.sha256 {
            let _ = fs::remove_file(&sibling_tmp);
            return Err(DesktopError::Protocol(
                "staged artifact size or sha256 mismatch".into(),
            ));
        }
        copy_executable_perms(current_exe, &sibling_tmp);

        let backup = self.config.state_dir.join(format!(
            "backup-{}-{}",
            self.config.current_version,
            current_exe
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("app")
        ));
        if let Err(err) = fs::copy(current_exe, &backup) {
            let _ = fs::remove_file(&sibling_tmp);
            return Err(err.into());
        }
        if let Ok(bf) = File::open(&backup) {
            let _ = bf.sync_all();
        }

        let state = WatchdogState {
            version: staged.manifest.version.clone(),
            previous_version: self.config.current_version.to_string(),
            backup,
            attempts: 0,
        };
        if let Err(err) = save_watchdog_state(&self.config.state_dir, &state) {
            let _ = fs::remove_file(&sibling_tmp);
            return Err(err);
        }

        // On Windows a running exe cannot be overwritten directly; move it aside first.
        let displaced = current_exe.with_extension("old");
        let _ = fs::remove_file(&displaced);
        if fs::rename(&sibling_tmp, current_exe).is_err() {
            if let Err(err) = fs::rename(current_exe, &displaced) {
                let _ = fs::remove_file(&sibling_tmp);
                let _ = fs::remove_file(self.config.state_dir.join(STATE_FILE));
                return Err(err.into());
            }
            if let Err(err) = fs::rename(&sibling_tmp, current_exe) {
                let _ = fs::rename(&displaced, current_exe);
                let _ = fs::remove_file(&sibling_tmp);
                let _ = fs::remove_file(self.config.state_dir.join(STATE_FILE));
                return Err(err.into());
            }
        }
        Ok(())
    }

    fn validate_manifest(&self, manifest: &Manifest) -> Result<()> {
        if manifest.app != self.config.app_id {
            return Err(DesktopError::Protocol(format!(
                "manifest app {:?} does not match {:?}",
                manifest.app, self.config.app_id
            )));
        }
        if manifest.platform != self.config.platform {
            return Err(DesktopError::Protocol(format!(
                "manifest platform {:?} does not match {:?}",
                manifest.platform, self.config.platform
            )));
        }
        validate_url_scheme(&manifest.url, self.config.allow_http)?;
        if manifest.size > self.config.max_download_bytes {
            return Err(DesktopError::Protocol(
                "manifest artifact exceeds configured download limit".into(),
            ));
        }
        for file in &manifest.files {
            validate_relative_path(&file.path)?;
            validate_url_scheme(&file.url, self.config.allow_http)?;
            if file.size > self.config.max_download_bytes {
                return Err(DesktopError::Protocol(
                    "manifest extra file exceeds configured download limit".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Validates that an archive or manifest entry path stays strictly inside `target_dir`.
///
/// Rejects absolute paths, drive prefixes, `..` traversal, backslashes, and NUL bytes.
pub fn validate_relative_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') {
        return Err(DesktopError::Protocol(format!(
            "unsafe archive path {raw:?}"
        )));
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(DesktopError::Protocol(format!(
            "archive path must be relative: {raw:?}"
        )));
    }
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DesktopError::Protocol(format!(
                    "archive path escapes target directory: {raw:?}"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(DesktopError::Protocol(format!(
            "empty archive path: {raw:?}"
        )));
    }
    Ok(clean)
}

/// Joins a relative archive path onto `target_dir` and rejects symlink escapes.
pub fn resolve_archive_destination(target_dir: &Path, entry_path: &str) -> Result<PathBuf> {
    let rel = validate_relative_path(entry_path)?;
    let mut cur = target_dir.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        if let Ok(meta) = fs::symlink_metadata(&cur)
            && meta.file_type().is_symlink()
        {
            return Err(DesktopError::Protocol(format!(
                "archive destination traverses symlink: {}",
                cur.display()
            )));
        }
    }
    Ok(cur)
}

/// Ensures `dir` exists, is not a symlink, and is not writable by group or others on Unix.
pub fn ensure_private_dir(dir: &Path) -> Result<()> {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(DesktopError::Protocol(format!(
                "update state directory must be a real directory: {}",
                dir.display()
            )));
        }
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        #[cfg(not(unix))]
        {
            fs::create_dir_all(dir)?;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let meta = fs::symlink_metadata(dir)?;
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o022 != 0 {
            return Err(DesktopError::Protocol(format!(
                "update state directory {} is writable by group/others (mode {mode:o}); require owner-only",
                dir.display()
            )));
        }
        if mode != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// Call at startup before creating the window.
///
/// If a newly installed update failed to call [`mark_first_frame`] twice in a
/// row, restores the backup executable over `current_exe` and returns
/// [`LaunchStatus::RolledBack`].
pub fn begin_launch(state_dir: &Path, current_exe: &Path) -> Result<LaunchStatus> {
    let Some(mut state) = load_watchdog_state(state_dir)? else {
        return Ok(LaunchStatus::Normal);
    };
    state.attempts = state.attempts.saturating_add(1);
    if state.attempts > MAX_FAILED_LAUNCHES {
        let displaced = current_exe.with_extension("failed");
        let _ = fs::remove_file(&displaced);
        let sibling_tmp = current_exe.with_extension("rollback.tmp");
        let _ = fs::remove_file(&sibling_tmp);
        fs::copy(&state.backup, &sibling_tmp)?;
        copy_executable_perms(&state.backup, &sibling_tmp);
        if fs::rename(&sibling_tmp, current_exe).is_err() {
            fs::rename(current_exe, &displaced)?;
            fs::rename(&sibling_tmp, current_exe)?;
        }
        let _ = fs::remove_file(state_dir.join(STATE_FILE));
        return Ok(LaunchStatus::RolledBack {
            failed_version: state.version,
            restored_version: state.previous_version,
        });
    }
    save_watchdog_state(state_dir, &state)?;
    Ok(LaunchStatus::Pending {
        version: state.version,
        previous_version: state.previous_version,
        attempt: state.attempts,
    })
}

/// Call once the app has presented its first frame after startup.
pub fn mark_first_frame(state_dir: &Path) -> Result<()> {
    let state_path = state_dir.join(STATE_FILE);
    match fs::remove_file(state_path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn validate_url_scheme(url: &str, allow_http: bool) -> Result<()> {
    if url.starts_with("https://") {
        return Ok(());
    }
    if allow_http && url.starts_with("http://") {
        return Ok(());
    }
    Err(DesktopError::InvalidInput(format!(
        "update URL must use https:// (got {url:?})"
    )))
}

fn download_and_verify(
    cfg: &UpdateConfig,
    http: &dyn HttpClient,
    manifest: &Manifest,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<StagedUpdate> {
    validate_url_scheme(&manifest.url, cfg.allow_http)?;
    ensure_private_dir(&cfg.state_dir)?;
    let part = cfg
        .state_dir
        .join(format!("update-{}.part", manifest.version));
    let final_path = cfg.state_dir.join(format!("update-{}", manifest.version));
    let _ = fs::remove_file(&part);
    let cap = cfg.max_download_bytes.min(manifest.size);
    let summary = http.download_to(&manifest.url, &part, cap, cancel, on_progress);
    let summary = match summary {
        Ok(s) => s,
        Err(err) => {
            let _ = fs::remove_file(&part);
            return Err(err);
        }
    };
    if summary.bytes != manifest.size {
        let _ = fs::remove_file(&part);
        return Err(DesktopError::Protocol(format!(
            "downloaded size {} does not match manifest size {}",
            summary.bytes, manifest.size
        )));
    }
    if summary.sha256 != manifest.sha256 {
        let _ = fs::remove_file(&part);
        return Err(DesktopError::Protocol(format!(
            "downloaded sha256 {} does not match manifest {}",
            to_hex(&summary.sha256),
            to_hex(&manifest.sha256)
        )));
    }
    let _ = fs::remove_file(&final_path);
    fs::rename(&part, &final_path)?;
    Ok(StagedUpdate {
        path: final_path,
        manifest: manifest.clone(),
    })
}

fn save_watchdog_state(state_dir: &Path, state: &WatchdogState) -> Result<()> {
    ensure_private_dir(state_dir)?;
    let path = state_dir.join(STATE_FILE);
    let tmp = state_dir.join("update-state.txt.tmp");
    let _ = fs::remove_file(&tmp);
    let body = format!(
        "version={}\nprevious_version={}\nbackup={}\nattempts={}\n",
        state.version,
        state.previous_version,
        state.backup.display(),
        state.attempts
    );
    let mut f = open_private_new(&tmp)?;
    f.write_all(body.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn load_watchdog_state(state_dir: &Path) -> Result<Option<WatchdogState>> {
    let path = state_dir.join(STATE_FILE);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    let mut version = None;
    let mut previous_version = None;
    let mut backup = None;
    let mut attempts = None;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k {
            "version" => version = Some(v.to_string()),
            "previous_version" => previous_version = Some(v.to_string()),
            "backup" => backup = Some(PathBuf::from(v)),
            "attempts" => attempts = v.parse::<u32>().ok(),
            _ => {}
        }
    }
    match (version, previous_version, backup, attempts) {
        (Some(version), Some(previous_version), Some(backup), Some(attempts)) => {
            Ok(Some(WatchdogState {
                version,
                previous_version,
                backup,
                attempts,
            }))
        }
        _ => Err(DesktopError::Protocol("corrupted update state file".into())),
    }
}

fn open_private_new(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    Ok(opts.open(path)?)
}

fn open_no_follow(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
        const O_NOFOLLOW: i32 = 0o100_000;
        #[cfg(all(
            target_os = "linux",
            not(any(target_arch = "aarch64", target_arch = "arm"))
        ))]
        const O_NOFOLLOW: i32 = 0o400_000;
        #[cfg(not(target_os = "linux"))]
        const O_NOFOLLOW: i32 = 0;
        if O_NOFOLLOW != 0 {
            opts.custom_flags(O_NOFOLLOW);
        }
    }
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(DesktopError::Protocol(format!(
            "staged update must be a regular file: {}",
            path.display()
        )));
    }
    Ok(opts.open(path)?)
}

#[cfg(unix)]
fn copy_executable_perms(src: &Path, dst: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    if let Ok(meta) = fs::metadata(src) {
        let mode = meta.permissions().mode() | 0o111;
        let _ = fs::set_permissions(dst, fs::Permissions::from_mode(mode));
    }
}

#[cfg(not(unix))]
fn copy_executable_perms(_src: &Path, _dst: &Path) {}
