//! Per-user install/uninstall helpers with manifest tracking and injectable fake roots.
//!
//! Safety guarantees:
//! - Installing records the exact files (relative path, size, SHA-256) and
//!   directories it created in [`.mara-install.txt`](INSTALL_MANIFEST_FILE).
//! - Uninstalling removes **only** those recorded files and removes recorded
//!   folders only when empty (never `remove_dir_all` on `install_dir`).
//! - Symlinks and Windows NTFS junctions/reparse points are never followed.
//! - User data is deleted **only** when the recorded `data_dir` in
//!   `.mara-install.txt` carries a matching [`.mara-app-id`](DATA_MARKER_FILE)
//!   marker file.
//! - Names and app IDs reject path separators, `..`, reserved Windows device
//!   names, trailing dots, and trailing spaces.

mod os;

use crate::{DesktopError, Result};
pub use os::{OsRegistry, schedule_temp_cleanup, show_message, wait_for_pid};
use std::collections::BTreeMap;
use std::fs;
#[cfg(windows)]
use std::fs::OpenOptions;
use std::path::{Component, Path, PathBuf};

/// Recorded install manifest placed inside `install_dir`.
pub const INSTALL_MANIFEST_FILE: &str = ".mara-install.txt";

/// Ownership marker placed inside `data_dir` at install time.
pub const DATA_MARKER_FILE: &str = ".mara-app-id";

/// Format identifier for `.mara-install.txt`.
pub const INSTALL_MANIFEST_FORMAT: &str = "mara-install-v1";

/// Metadata describing an installed application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallSpec {
    /// Reverse-DNS or plain slug identifier (for example `"dev.mara.counter"`).
    pub app_id: String,
    /// Display name shown in menus and Add/Remove Programs.
    pub name: String,
    /// Version string.
    pub version: String,
    /// Publisher or company name.
    pub publisher: String,
    /// Per-user install directory holding the executable.
    pub install_dir: PathBuf,
    /// Executable file name inside `install_dir`.
    pub exe_name: String,
    /// Per-user data directory (kept or removed by user choice on uninstall).
    pub data_dir: PathBuf,
    /// Optional custom URL scheme (`scheme://`).
    pub deep_link_scheme: Option<String>,
    /// Whether to register start-with-system.
    pub autostart: bool,
    /// Optional uninstall command string.
    pub uninstall_command: Option<String>,
}

/// A single file recorded by an installer inside `install_dir`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedFile {
    /// Relative path inside `install_dir` using forward slashes.
    pub rel_path: String,
    /// File size in bytes when installed.
    pub size: u64,
    /// Lowercase hex SHA-256 digest when installed (may be empty if caller has no hasher).
    pub sha256: String,
}

/// Complete manifest stored in `.mara-install.txt` inside `install_dir`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallManifest {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub exe_name: String,
    pub data_dir: PathBuf,
    pub deep_link_scheme: Option<String>,
    pub autostart: bool,
    /// Relative directories created inside `install_dir`.
    pub dirs: Vec<String>,
    /// Exact relative files installed inside `install_dir`.
    pub files: Vec<RecordedFile>,
}

impl InstallManifest {
    /// Encodes the manifest into deterministic UTF-8 text.
    pub fn encode(&self) -> String {
        let mut out = format!(
            "format={INSTALL_MANIFEST_FORMAT}\n\
             app_id={}\n\
             name={}\n\
             version={}\n\
             publisher={}\n\
             exe_name={}\n\
             data_dir={}\n\
             autostart={}\n",
            clean_line(&self.app_id),
            clean_line(&self.name),
            clean_line(&self.version),
            clean_line(&self.publisher),
            clean_line(&self.exe_name),
            clean_line(&self.data_dir.to_string_lossy()),
            self.autostart,
        );
        if let Some(scheme) = &self.deep_link_scheme {
            out.push_str(&format!("deep_link_scheme={}\n", clean_line(scheme)));
        }
        for d in &self.dirs {
            out.push_str(&format!("dir={}\n", clean_line(d)));
        }
        for f in &self.files {
            out.push_str(&format!(
                "file={}\t{}\t{}\n",
                clean_line(&f.rel_path),
                f.size,
                clean_line(&f.sha256)
            ));
        }
        out
    }

    /// Parses and validates a `.mara-install.txt` manifest.
    pub fn decode(text: &str) -> Result<Self> {
        let mut format = None;
        let mut app_id = None;
        let mut name = None;
        let mut version = None;
        let mut publisher = String::new();
        let mut exe_name = None;
        let mut data_dir = None;
        let mut deep_link_scheme = None;
        let mut autostart = false;
        let mut dirs = Vec::new();
        let mut files = Vec::new();

        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "format" => format = Some(v.to_string()),
                "app_id" => app_id = Some(v.to_string()),
                "name" => name = Some(v.to_string()),
                "version" => version = Some(v.to_string()),
                "publisher" => publisher = v.to_string(),
                "exe_name" => exe_name = Some(v.to_string()),
                "data_dir" => data_dir = Some(PathBuf::from(v)),
                "deep_link_scheme" if !v.is_empty() => deep_link_scheme = Some(v.to_string()),
                "autostart" => autostart = v == "true",
                "dir" => {
                    validate_manifest_rel_path(v)?;
                    dirs.push(v.to_string());
                }
                "file" => {
                    let mut parts = v.splitn(3, '\t');
                    let rel_path = parts.next().ok_or_else(|| {
                        DesktopError::Protocol("manifest file missing path".into())
                    })?;
                    validate_manifest_rel_path(rel_path)?;
                    let size = parts
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .ok_or_else(|| DesktopError::Protocol("manifest file bad size".into()))?;
                    let sha256 = parts.next().unwrap_or_default().to_string();
                    files.push(RecordedFile {
                        rel_path: rel_path.to_string(),
                        size,
                        sha256,
                    });
                }
                _ => {}
            }
        }
        if format.as_deref() != Some(INSTALL_MANIFEST_FORMAT) {
            return Err(DesktopError::Protocol(format!(
                "unsupported install manifest format: {format:?}"
            )));
        }
        let app_id = app_id
            .ok_or_else(|| DesktopError::Protocol("install manifest missing app_id".into()))?;
        let name =
            name.ok_or_else(|| DesktopError::Protocol("install manifest missing name".into()))?;
        let exe_name = exe_name
            .ok_or_else(|| DesktopError::Protocol("install manifest missing exe_name".into()))?;
        validate_plain_name(&app_id, "app_id")?;
        validate_plain_name(&name, "name")?;
        validate_plain_name(&exe_name, "exe_name")?;
        let data_dir = data_dir
            .ok_or_else(|| DesktopError::Protocol("install manifest missing data_dir".into()))?;
        Ok(Self {
            app_id,
            name,
            version: version.unwrap_or_else(|| "0.0.0".into()),
            publisher,
            exe_name,
            data_dir,
            deep_link_scheme,
            autostart,
            dirs,
            files,
        })
    }

    /// Reads `.mara-install.txt` from `install_dir` (refusing symlinks/reparse points).
    pub fn load(install_dir: &Path) -> Result<Self> {
        let path = install_dir.join(INSTALL_MANIFEST_FILE);
        if is_symlink_or_reparse(&path) {
            return Err(DesktopError::Protocol(format!(
                "install manifest is a symlink or reparse point: {}",
                path.display()
            )));
        }
        let text = fs::read_to_string(&path)?;
        Self::decode(&text)
    }

    /// Writes `.mara-install.txt` inside `install_dir`.
    pub fn save(&self, install_dir: &Path) -> Result<()> {
        let path = install_dir.join(INSTALL_MANIFEST_FILE);
        if is_symlink_or_reparse(&path) {
            return Err(DesktopError::Protocol(
                "install manifest path is a symlink or reparse point".into(),
            ));
        }
        let tmp = install_dir.join(".mara-install.txt.tmp");
        fs::write(&tmp, self.encode())?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

/// Summary of what [`perform_uninstall`] removed and kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UninstallReport {
    /// Recorded files deleted from `install_dir`.
    pub removed_files: Vec<String>,
    /// Files or folders left behind inside `install_dir` because they were not installed by us.
    pub kept_entries: Vec<String>,
    /// Whether the recorded `data_dir` was removed.
    pub data_removed: bool,
    /// Human-readable notes (for example why files or data were kept).
    pub notes: Vec<String>,
}

/// Abstract store for Start Menu, Uninstall, deep-link, and autostart entries.
pub trait InstallRegistry {
    fn write_shortcut(&mut self, app_id: &str, name: &str, target: &Path) -> Result<PathBuf>;
    fn remove_shortcut(&mut self, app_id: &str, name: &str) -> Result<()>;
    fn write_uninstall(&mut self, spec: &InstallSpec) -> Result<()>;
    fn remove_uninstall(&mut self, app_id: &str) -> Result<()>;
    fn register_deep_link(&mut self, scheme: &str, name: &str, exe: &Path) -> Result<()>;
    fn unregister_deep_link(&mut self, scheme: &str) -> Result<()>;
    fn set_autostart(&mut self, app_id: &str, name: &str, exe: &Path, enabled: bool) -> Result<()>;
}

/// In-memory + directory-backed fake registry for portable tests.
#[derive(Clone, Debug)]
pub struct FakeRegistry {
    pub root: PathBuf,
    pub shortcuts: BTreeMap<String, PathBuf>,
    pub uninstall_entries: BTreeMap<String, BTreeMap<String, String>>,
    pub deep_links: BTreeMap<String, PathBuf>,
    pub autostart: BTreeMap<String, PathBuf>,
}

impl FakeRegistry {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            shortcuts: BTreeMap::new(),
            uninstall_entries: BTreeMap::new(),
            deep_links: BTreeMap::new(),
            autostart: BTreeMap::new(),
        }
    }
}

impl InstallRegistry for FakeRegistry {
    fn write_shortcut(&mut self, app_id: &str, name: &str, target: &Path) -> Result<PathBuf> {
        validate_plain_name(name, "name")?;
        let dir = self.root.join("start-menu");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{name}.lnk"));
        fs::write(&path, encode_lnk(&target.to_string_lossy(), name))?;
        self.shortcuts.insert(app_id.to_string(), path.clone());
        Ok(path)
    }

    fn remove_shortcut(&mut self, app_id: &str, name: &str) -> Result<()> {
        validate_plain_name(name, "name")?;
        let path = self.root.join("start-menu").join(format!("{name}.lnk"));
        remove_if_exists(&path)?;
        self.shortcuts.remove(app_id);
        Ok(())
    }

    fn write_uninstall(&mut self, spec: &InstallSpec) -> Result<()> {
        let mut values = BTreeMap::new();
        values.insert("DisplayName".into(), spec.name.clone());
        values.insert("DisplayVersion".into(), spec.version.clone());
        values.insert("Publisher".into(), spec.publisher.clone());
        values.insert(
            "InstallLocation".into(),
            spec.install_dir.to_string_lossy().into_owned(),
        );
        if let Some(cmd) = &spec.uninstall_command {
            values.insert("UninstallString".into(), cmd.clone());
        }
        values.insert("NoModify".into(), "1".into());
        values.insert("NoRepair".into(), "1".into());
        self.uninstall_entries.insert(spec.app_id.clone(), values);
        Ok(())
    }

    fn remove_uninstall(&mut self, app_id: &str) -> Result<()> {
        self.uninstall_entries.remove(app_id);
        Ok(())
    }

    fn register_deep_link(&mut self, scheme: &str, _name: &str, exe: &Path) -> Result<()> {
        self.deep_links
            .insert(scheme.to_ascii_lowercase(), exe.to_path_buf());
        Ok(())
    }

    fn unregister_deep_link(&mut self, scheme: &str) -> Result<()> {
        self.deep_links.remove(&scheme.to_ascii_lowercase());
        Ok(())
    }

    fn set_autostart(
        &mut self,
        app_id: &str,
        _name: &str,
        exe: &Path,
        enabled: bool,
    ) -> Result<()> {
        if enabled {
            self.autostart.insert(app_id.to_string(), exe.to_path_buf());
        } else {
            self.autostart.remove(app_id);
        }
        Ok(())
    }
}

/// Validates that `value` is a plain single name safe for paths, shortcuts, and registry keys.
///
/// Rejects empty strings, path separators, `:`, wildcards, quotes, control chars,
/// `.` / `..`, trailing dots or spaces, and reserved Windows device names.
pub fn validate_plain_name(value: &str, label: &str) -> Result<()> {
    if value.is_empty() {
        return Err(DesktopError::InvalidInput(format!(
            "{label} must not be empty"
        )));
    }
    if value == "." || value == ".." {
        return Err(DesktopError::InvalidInput(format!(
            "{label} must not be '.' or '..'"
        )));
    }
    if value.ends_with('.') || value.ends_with(' ') {
        return Err(DesktopError::InvalidInput(format!(
            "{label} must not end with a dot or space: {value:?}"
        )));
    }
    if value.chars().any(|c| {
        c == '/'
            || c == '\\'
            || c == ':'
            || c == '*'
            || c == '?'
            || c == '"'
            || c == '<'
            || c == '>'
            || c == '|'
            || c.is_control()
    }) {
        return Err(DesktopError::InvalidInput(format!(
            "{label} contains unsafe characters: {value:?}"
        )));
    }
    let stem = value
        .split('.')
        .next()
        .unwrap_or(value)
        .to_ascii_uppercase();
    let is_reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        return Err(DesktopError::InvalidInput(format!(
            "{label} uses a reserved Windows device name: {value:?}"
        )));
    }
    Ok(())
}

/// Validates that `dir` is not a drive root, home directory, well-known folder, or symlink/junction.
pub fn validate_install_dir(dir: &Path) -> Result<()> {
    let raw = dir.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(DesktopError::InvalidInput(
            "install directory is empty".into(),
        ));
    }
    // Reject filesystem or drive roots ("/", "C:\", "C:", "\\server\share").
    if dir.parent().is_none() {
        return Err(DesktopError::InvalidInput(format!(
            "refusing root directory: {}",
            dir.display()
        )));
    }
    let win_norm = raw.replace('/', "\\");
    let trimmed = win_norm.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        return Err(DesktopError::InvalidInput(format!(
            "refusing drive root: {}",
            dir.display()
        )));
    }
    if is_symlink_or_reparse(dir) {
        return Err(DesktopError::InvalidInput(format!(
            "refusing symlink or junction directory: {}",
            dir.display()
        )));
    }

    let canon_or_norm = |p: &Path| {
        p.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase()
    };
    let target_norm = canon_or_norm(dir);

    let mut forbidden: Vec<String> = [
        "/usr", "/etc", "/var", "/tmp", "/bin", "/sbin", "/lib", "/opt", "/home", "/users",
        "/root", "/proc", "/sys", "/dev",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    for env_key in [
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "WINDIR",
        "SYSTEMROOT",
    ] {
        if let Some(val) = std::env::var_os(env_key) {
            let base = PathBuf::from(val);
            let bn = canon_or_norm(&base);
            if !bn.is_empty() {
                forbidden.push(bn);
                if matches!(env_key, "HOME" | "USERPROFILE") {
                    for sub in [
                        "Desktop",
                        "Documents",
                        "Downloads",
                        "Pictures",
                        "Music",
                        "Videos",
                        "AppData",
                        "AppData/Local",
                        "AppData/Roaming",
                        "AppData/Local/Programs",
                    ] {
                        forbidden.push(canon_or_norm(&base.join(sub)));
                    }
                }
            }
        }
    }
    if forbidden.iter().any(|f| f == &target_norm) {
        return Err(DesktopError::InvalidInput(format!(
            "refusing well-known or home directory: {}",
            dir.display()
        )));
    }
    Ok(())
}

/// Returns `true` if `path` is a symlink (Unix/Windows) or NTFS junction/reparse point (Windows).
pub fn is_symlink_or_reparse(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Refuses installing into a non-empty folder unless it already holds a manifest for `app_id`.
pub fn check_install_target(install_dir: &Path, app_id: &str) -> Result<Option<InstallManifest>> {
    validate_plain_name(app_id, "app_id")?;
    validate_install_dir(install_dir)?;
    if !install_dir.exists() {
        return Ok(None);
    }
    let has_entries = fs::read_dir(install_dir)?.next().is_some();
    if !has_entries {
        return Ok(None);
    }
    let manifest = InstallManifest::load(install_dir).map_err(|_| {
        DesktopError::AlreadyExists(format!(
            "install directory {} is not empty and does not belong to {app_id}",
            install_dir.display()
        ))
    })?;
    if manifest.app_id != app_id {
        return Err(DesktopError::AlreadyExists(format!(
            "install directory {} belongs to {:?}, not {:?}",
            install_dir.display(),
            manifest.app_id,
            app_id
        )));
    }
    Ok(Some(manifest))
}

/// Writes the ownership marker inside `data_dir` so future uninstalls know it belongs to `app_id`.
/// Returns `false`, and marks nothing, if the folder already holds files that were not marked for this app.
pub fn write_data_marker(data_dir: &Path, app_id: &str) -> Result<bool> {
    validate_plain_name(app_id, "app_id")?;
    validate_install_dir(data_dir)?;
    fs::create_dir_all(data_dir)?;
    let marker = data_dir.join(DATA_MARKER_FILE);
    if is_symlink_or_reparse(&marker) {
        return Err(DesktopError::Protocol(
            "data marker is a symlink or reparse point".into(),
        ));
    }
    // Marking a folder allows `--remove-data` to delete all of it later, so a folder that
    // already holds something is only accepted when it was marked for this app before.
    if !has_matching_data_marker(data_dir, app_id) && fs::read_dir(data_dir)?.next().is_some() {
        return Ok(false);
    }
    fs::write(&marker, format!("app_id={app_id}\n"))?;
    Ok(true)
}

/// Returns `true` only if `data_dir` exists, is not a symlink/reparse point, and holds a matching marker.
pub fn has_matching_data_marker(data_dir: &Path, app_id: &str) -> bool {
    if validate_install_dir(data_dir).is_err() || is_symlink_or_reparse(data_dir) {
        return false;
    }
    let marker = data_dir.join(DATA_MARKER_FILE);
    if is_symlink_or_reparse(&marker) {
        return false;
    }
    fs::read_to_string(&marker)
        .ok()
        .is_some_and(|text| text.lines().any(|l| l == format!("app_id={app_id}")))
}

/// Detects whether the executable at `exe_path` is currently running.
pub fn is_executable_running(exe_path: &Path) -> bool {
    if !exe_path.exists() {
        return false;
    }
    #[cfg(windows)]
    {
        // A running Windows image denies write access with ERROR_SHARING_VIOLATION (32)
        // or ERROR_ACCESS_DENIED (5).
        match OpenOptions::new().read(true).write(true).open(exe_path) {
            Ok(_) => false,
            Err(e) => matches!(e.raw_os_error(), Some(5 | 32)),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let Ok(target) = fs::canonicalize(exe_path) else {
            return false;
        };
        let my_pid = std::process::id();
        let Ok(proc_dir) = fs::read_dir("/proc") else {
            return false;
        };
        for entry in proc_dir.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            if pid == my_pid {
                continue;
            }
            if let Ok(proc_exe) = fs::read_link(entry.path().join("exe"))
                && proc_exe == target
            {
                return true;
            }
        }
        false
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = exe_path;
        false
    }
}

/// Applies all per-user OS registrations described by `spec`.
pub fn register_install(spec: &InstallSpec, registry: &mut dyn InstallRegistry) -> Result<()> {
    validate_plain_name(&spec.app_id, "app_id")?;
    validate_plain_name(&spec.name, "name")?;
    validate_plain_name(&spec.exe_name, "exe_name")?;
    let exe = spec.install_dir.join(&spec.exe_name);
    registry.write_shortcut(&spec.app_id, &spec.name, &exe)?;
    registry.write_uninstall(spec)?;
    if let Some(scheme) = &spec.deep_link_scheme {
        registry.register_deep_link(scheme, &spec.name, &exe)?;
    }
    registry.set_autostart(&spec.app_id, &spec.name, &exe, spec.autostart)?;
    Ok(())
}

/// Uninstalls strictly what `.mara-install.txt` recorded, keeping any foreign files.
///
/// Never calls `remove_dir_all` on `install_dir`. Removes `data_dir` only when
/// `remove_user_data` is `true`, `data_dir` came from the manifest, and
/// `data_dir/.mara-app-id` matches `app_id`.
pub fn perform_uninstall(
    install_dir: &Path,
    expected_app_id: Option<&str>,
    remove_user_data: bool,
    registry: &mut dyn InstallRegistry,
) -> Result<UninstallReport> {
    validate_install_dir(install_dir)?;
    let manifest = InstallManifest::load(install_dir)?;
    if let Some(expected) = expected_app_id
        && manifest.app_id != expected
    {
        return Err(DesktopError::Protocol(format!(
            "refusing to uninstall {:?} when expecting {:?}",
            manifest.app_id, expected
        )));
    }
    let exe_path = install_dir.join(&manifest.exe_name);
    if is_executable_running(&exe_path) {
        return Err(DesktopError::AlreadyExists(format!(
            "{} is currently running. Please close it and try again.",
            manifest.name
        )));
    }

    registry.remove_shortcut(&manifest.app_id, &manifest.name)?;
    registry.remove_uninstall(&manifest.app_id)?;
    if let Some(scheme) = &manifest.deep_link_scheme {
        registry.unregister_deep_link(scheme)?;
    }
    registry.set_autostart(&manifest.app_id, &manifest.name, Path::new(""), false)?;

    let mut report = UninstallReport::default();
    for file in &manifest.files {
        let Ok(rel) = validate_manifest_rel_path(&file.rel_path) else {
            report
                .notes
                .push(format!("Skipped unsafe path {:?}", file.rel_path));
            continue;
        };
        let full = match join_without_following(install_dir, &rel) {
            Ok(p) => p,
            Err(_) => {
                report
                    .notes
                    .push(format!("Skipped symlink/junction {}", file.rel_path));
                continue;
            }
        };
        if is_symlink_or_reparse(&full) {
            report
                .notes
                .push(format!("Skipped symlink/junction {}", file.rel_path));
            continue;
        }
        if full.exists() {
            let meta = fs::symlink_metadata(&full)?;
            if meta.is_file() {
                remove_if_exists(&full)?;
                report.removed_files.push(file.rel_path.clone());
            }
        }
    }
    let manifest_path = install_dir.join(INSTALL_MANIFEST_FILE);
    if !is_symlink_or_reparse(&manifest_path) {
        let _ = remove_if_exists(&manifest_path);
    }

    // Remove recorded subdirectories deepest-first, only when empty.
    let mut dirs = manifest.dirs.clone();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    for d in &dirs {
        if let Ok(rel) = validate_manifest_rel_path(d)
            && let Ok(full) = join_without_following(install_dir, &rel)
            && !is_symlink_or_reparse(&full)
        {
            let _ = fs::remove_dir(&full);
        }
    }

    // Record any foreign/user-added files left in install_dir and only remove if empty.
    if let Ok(entries) = fs::read_dir(install_dir) {
        for entry in entries.flatten() {
            report
                .kept_entries
                .push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    report.kept_entries.sort();
    if report.kept_entries.is_empty() {
        let _ = fs::remove_dir(install_dir);
    } else {
        report.notes.push(format!(
            "Kept {} file(s) not created by the installer in {}.",
            report.kept_entries.len(),
            install_dir.display()
        ));
    }

    if remove_user_data {
        if has_matching_data_marker(&manifest.data_dir, &manifest.app_id) {
            remove_tree_no_follow(&manifest.data_dir)?;
            report.data_removed = true;
        } else {
            report.notes.push(format!(
                "Kept user data folder {} (missing or mismatched {DATA_MARKER_FILE} marker).",
                manifest.data_dir.display()
            ));
        }
    }
    Ok(report)
}

fn validate_manifest_rel_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') {
        return Err(DesktopError::Protocol(format!(
            "unsafe manifest path {raw:?}"
        )));
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(DesktopError::Protocol(format!(
            "manifest path must be relative: {raw:?}"
        )));
    }
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DesktopError::Protocol(format!(
                    "manifest path escapes install directory: {raw:?}"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(DesktopError::Protocol(format!(
            "empty manifest path: {raw:?}"
        )));
    }
    Ok(clean)
}

fn join_without_following(root: &Path, rel: &Path) -> Result<PathBuf> {
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        if is_symlink_or_reparse(&cur) {
            return Err(DesktopError::Protocol(format!(
                "refusing to traverse symlink/junction: {}",
                cur.display()
            )));
        }
    }
    Ok(cur)
}

fn remove_tree_no_follow(dir: &Path) -> Result<()> {
    if is_symlink_or_reparse(dir) {
        return Err(DesktopError::Protocol(format!(
            "refusing to delete symlink/junction: {}",
            dir.display()
        )));
    }
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if is_symlink_or_reparse(&path) {
            // Unlink the link itself without recursing into its target.
            let _ = fs::remove_file(&path).or_else(|_| fs::remove_dir(&path));
            continue;
        }
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            remove_tree_no_follow(&path)?;
        } else {
            let _ = fs::remove_file(&path);
        }
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}

/// Encodes a minimal valid Windows Shell Link (`.lnk`, MS-SHLLINK) pointing to `target_path`.
pub fn encode_lnk(target_path: &str, description: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0x4Cu32.to_le_bytes());
    out.extend_from_slice(&[
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ]);
    let flags: u32 = 0x02 | 0x04 | 0x80;
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&[0u8; 4 + 8 + 8 + 8 + 4 + 4]);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 12]);

    let mut local_path_ansi: Vec<u8> = target_path
        .bytes()
        .map(|b| if b.is_ascii() { b } else { b'?' })
        .collect();
    local_path_ansi.push(0);
    let volume_id_size: u32 = 17;
    let link_info_header_size: u32 = 28;
    let volume_id_offset = link_info_header_size;
    let local_base_path_offset = volume_id_offset + volume_id_size;
    let common_path_suffix_offset = local_base_path_offset + local_path_ansi.len() as u32;
    let link_info_size = common_path_suffix_offset + 1;

    out.extend_from_slice(&link_info_size.to_le_bytes());
    out.extend_from_slice(&link_info_header_size.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&volume_id_offset.to_le_bytes());
    out.extend_from_slice(&local_base_path_offset.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&common_path_suffix_offset.to_le_bytes());
    out.extend_from_slice(&volume_id_size.to_le_bytes());
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&16u32.to_le_bytes());
    out.push(0);
    out.extend_from_slice(&local_path_ansi);
    out.push(0);

    let utf16: Vec<u16> = description.encode_utf16().collect();
    out.extend_from_slice(&(utf16.len() as u16).to_le_bytes());
    for unit in utf16 {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Parses the target path and description back out of a `.lnk` created by [`encode_lnk`].
pub fn parse_lnk(bytes: &[u8]) -> Result<(String, String)> {
    // Every offset and size comes from the file, so every range is checked.
    let bad = |what: &str| DesktopError::Protocol(format!("lnk {what}"));
    let le = |at: usize| {
        let four = bytes.get(at..)?.first_chunk::<4>()?;
        usize::try_from(u32::from_le_bytes(*four)).ok()
    };
    if le(0) != Some(0x4C) || bytes.len() < 76 {
        return Err(bad("header is not a shortcut header"));
    }
    let link_info = le(76)
        .filter(|&size| size >= 28)
        .and_then(|size| bytes.get(76..)?.get(..size))
        .ok_or_else(|| bad("LinkInfo size is wrong"))?;
    let path = le(76 + 16)
        .and_then(|offset| link_info.get(offset..))
        .ok_or_else(|| bad("path offset is wrong"))?;
    let path = path.split(|&b| b == 0).next().unwrap_or_default();
    let target = String::from_utf8_lossy(path).into_owned();
    let (count, rest) = bytes[76 + link_info.len()..]
        .split_first_chunk::<2>()
        .ok_or_else(|| bad("is missing NAME_STRING"))?;
    let name = rest
        .get(..usize::from(u16::from_le_bytes(*count)) * 2)
        .ok_or_else(|| bad("NAME_STRING is truncated"))?;
    let units: Vec<u16> = name
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let desc = String::from_utf16_lossy(&units);
    Ok((target, desc))
}

pub(crate) fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn clean_line(s: &str) -> String {
    s.replace(['\n', '\r', '\t'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mara-install-safe-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn lnk_round_trips_path_and_description() {
        let bytes = encode_lnk(r"C:\Users\Ada\AppData\Local\Programs\Demo\demo.exe", "Demo");
        let (target, desc) = parse_lnk(&bytes).expect("parse lnk");
        assert_eq!(target, r"C:\Users\Ada\AppData\Local\Programs\Demo\demo.exe");
        assert_eq!(desc, "Demo");
    }

    #[test]
    fn a_damaged_shortcut_is_refused_not_a_crash() {
        let good = encode_lnk(r"C:\Apps\Demo\demo.exe", "Demo");
        for len in 0..good.len() {
            assert!(parse_lnk(&good[..len]).is_err(), "cut after {len} bytes");
        }
        // Every offset and size in the file, pointing anywhere.
        for at in 0..good.len() - 3 {
            for value in [0_u32, 1, 27, 28, 0x100, 0x7fff_ffff, u32::MAX] {
                let mut bad = good.clone();
                bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
                let _ = parse_lnk(&bad);
            }
        }
    }

    #[test]
    fn rejects_unsafe_names_and_sensitive_dirs() {
        for bad in [
            "", ".", "..", "a/b", r"a\b", "CON", "nul.txt", "COM1", "app.", "app ", "a:b",
        ] {
            assert!(
                validate_plain_name(bad, "name").is_err(),
                "should reject {bad:?}"
            );
        }
        assert!(validate_plain_name("dev.mara.demo", "app_id").is_ok());
        assert!(validate_plain_name("Field Note", "name").is_ok());

        assert!(validate_install_dir(Path::new("/")).is_err());
        assert!(validate_install_dir(Path::new("/usr")).is_err());
        assert!(validate_install_dir(Path::new("/home")).is_err());
        assert!(validate_install_dir(Path::new("C:\\")).is_err());
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            assert!(validate_install_dir(&h).is_err());
            assert!(validate_install_dir(&h.join("Documents")).is_err());
        }
    }

    #[test]
    fn uninstall_only_removes_recorded_files_and_keeps_foreign_files() {
        let root = temp_dir("foreign");
        let install_dir = root.join("programs").join("Demo");
        let data_dir = root.join("data").join("dev.mara.demo");
        fs::create_dir_all(&install_dir).unwrap();
        fs::write(install_dir.join("demo.exe"), b"bin").unwrap();
        fs::write(install_dir.join("keep-me.txt"), b"user file").unwrap();
        write_data_marker(&data_dir, "dev.mara.demo").unwrap();
        fs::write(data_dir.join("prefs.txt"), b"user prefs").unwrap();

        let manifest = InstallManifest {
            app_id: "dev.mara.demo".into(),
            name: "Demo".into(),
            version: "0.1.0".into(),
            publisher: "Mara".into(),
            exe_name: "demo.exe".into(),
            data_dir: data_dir.clone(),
            deep_link_scheme: Some("demo".into()),
            autostart: true,
            dirs: Vec::new(),
            files: vec![RecordedFile {
                rel_path: "demo.exe".into(),
                size: 3,
                sha256: String::new(),
            }],
        };
        manifest.save(&install_dir).unwrap();

        let mut reg = FakeRegistry::new(&root);
        let report =
            perform_uninstall(&install_dir, Some("dev.mara.demo"), false, &mut reg).unwrap();
        assert!(!install_dir.join("demo.exe").exists());
        assert!(install_dir.join("keep-me.txt").exists());
        assert_eq!(report.kept_entries, vec!["keep-me.txt".to_string()]);
        assert!(!report.data_removed);
        assert!(data_dir.join("prefs.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_with_foreign_files_is_never_claimed_as_app_data() {
        let root = temp_dir("claim");
        let mine = root.join("mine");
        assert!(write_data_marker(&mine, "dev.mara.demo").unwrap());
        fs::write(mine.join("settings"), b"x").unwrap();
        assert!(
            write_data_marker(&mine, "dev.mara.demo").unwrap(),
            "an update"
        );
        assert!(!write_data_marker(&mine, "other.app").unwrap());
        assert!(has_matching_data_marker(&mine, "dev.mara.demo"));

        let foreign = root.join("photos");
        fs::create_dir_all(&foreign).unwrap();
        fs::write(foreign.join("holiday.jpg"), b"x").unwrap();
        assert!(!write_data_marker(&foreign, "dev.mara.demo").unwrap());
        assert!(!foreign.join(DATA_MARKER_FILE).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn remove_data_refuses_unmarked_or_mismatched_folder() {
        let root = temp_dir("unmarked");
        let install_dir = root.join("programs").join("Demo");
        let stranger_data = root.join("data").join("stranger");
        fs::create_dir_all(&install_dir).unwrap();
        fs::create_dir_all(&stranger_data).unwrap();
        fs::write(install_dir.join("demo.exe"), b"bin").unwrap();
        fs::write(stranger_data.join("important.doc"), b"do not delete").unwrap();

        let manifest = InstallManifest {
            app_id: "dev.mara.demo".into(),
            name: "Demo".into(),
            version: "0.1.0".into(),
            publisher: "Mara".into(),
            exe_name: "demo.exe".into(),
            data_dir: stranger_data.clone(),
            deep_link_scheme: None,
            autostart: false,
            dirs: Vec::new(),
            files: vec![RecordedFile {
                rel_path: "demo.exe".into(),
                size: 3,
                sha256: String::new(),
            }],
        };
        manifest.save(&install_dir).unwrap();

        let mut reg = FakeRegistry::new(&root);
        let report =
            perform_uninstall(&install_dir, Some("dev.mara.demo"), true, &mut reg).unwrap();
        assert!(!report.data_removed);
        assert!(stranger_data.join("important.doc").exists());

        // Mismatched app_id marker must also protect data.
        fs::create_dir_all(&install_dir).unwrap();
        fs::write(install_dir.join("demo.exe"), b"bin").unwrap();
        fs::write(stranger_data.join(DATA_MARKER_FILE), "app_id=other.app\n").unwrap();
        manifest.save(&install_dir).unwrap();
        let report2 =
            perform_uninstall(&install_dir, Some("dev.mara.demo"), true, &mut reg).unwrap();
        assert!(!report2.data_removed);
        assert!(stranger_data.join("important.doc").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn install_refuses_non_empty_foreign_directory() {
        let root = temp_dir("nonempty");
        let foreign = root.join("games");
        fs::create_dir_all(&foreign).unwrap();
        fs::write(foreign.join("save.dat"), b"keep").unwrap();
        assert!(check_install_target(&foreign, "dev.mara.demo").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn uninstall_never_follows_symlink_target() {
        let root = temp_dir("symlink");
        let install_dir = root.join("programs").join("Demo");
        let victim_dir = root.join("victim");
        fs::create_dir_all(&install_dir).unwrap();
        fs::create_dir_all(&victim_dir).unwrap();
        let victim_file = victim_dir.join("secret.txt");
        fs::write(&victim_file, b"untouched").unwrap();
        std::os::unix::fs::symlink(&victim_file, install_dir.join("demo.exe")).unwrap();

        let manifest = InstallManifest {
            app_id: "dev.mara.demo".into(),
            name: "Demo".into(),
            version: "0.1.0".into(),
            publisher: "Mara".into(),
            exe_name: "demo.exe".into(),
            data_dir: root.join("data"),
            deep_link_scheme: None,
            autostart: false,
            dirs: Vec::new(),
            files: vec![RecordedFile {
                rel_path: "demo.exe".into(),
                size: 9,
                sha256: String::new(),
            }],
        };
        manifest.save(&install_dir).unwrap();
        let mut reg = FakeRegistry::new(&root);
        let _ = perform_uninstall(&install_dir, Some("dev.mara.demo"), false, &mut reg).unwrap();
        assert!(victim_file.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
