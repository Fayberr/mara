//! Windows per-user self-extracting installer payload format and runner.
//!
//! Why self-made stub + appended payload instead of MSI?
//! - MSI requires WiX on Windows (cannot cross-build cleanly from Linux) or a
//!   hand-encoded OLE compound file + relational SQL database (thousands of
//!   brittle lines).
//! - A tiny Rust stub executable with an appended deflate-compressed payload
//!   (`MARA_INST_V1`) needs zero external tools, works identically when
//!   cross-built from Linux for Windows, requires no admin rights (installs
//!   under `%LOCALAPPDATA%\Programs\<Name>`), and shares the exact same
//!   manifest-tracked registration/uninstall code with `mara_desktop::install`.

use crate::config::ShipConfig;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use mara_desktop::install::{
    InstallManifest, InstallRegistry, InstallSpec, RecordedFile, UninstallReport,
    check_install_target, is_executable_running, is_symlink_or_reparse, perform_uninstall,
    register_install, validate_plain_name, write_data_marker,
};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Trailer magic identifying an appended `mara-ship` installer payload.
pub const INSTALLER_MAGIC: &[u8; 12] = b"MARA_INST_V1";

/// Metadata stored inside a self-extracting installer payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerMeta {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub company: String,
    pub description: String,
    pub exe_name: String,
    pub deep_link_scheme: Option<String>,
    pub autostart: bool,
}

impl InstallerMeta {
    /// Derives installer metadata from a [`ShipConfig`].
    pub fn from_config(cfg: &ShipConfig) -> Self {
        Self {
            app_id: cfg.app_id.clone(),
            name: cfg.name.clone(),
            version: cfg.version.clone(),
            company: cfg.company.clone(),
            description: cfg.description.clone(),
            exe_name: format!("{}.exe", cfg.binary),
            deep_link_scheme: cfg.deep_link_scheme.clone(),
            autostart: cfg.autostart,
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut s = format!(
            "app_id={}\nname={}\nversion={}\ncompany={}\ndescription={}\nexe_name={}\nautostart={}\n",
            clean(&self.app_id),
            clean(&self.name),
            clean(&self.version),
            clean(&self.company),
            clean(&self.description),
            clean(&self.exe_name),
            self.autostart,
        );
        if let Some(scheme) = &self.deep_link_scheme {
            s.push_str(&format!("deep_link_scheme={}\n", clean(scheme)));
        }
        s.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "installer metadata is not UTF-8")?;
        let mut app_id = None;
        let mut name = None;
        let mut version = None;
        let mut company = None;
        let mut description = None;
        let mut exe_name = None;
        let mut deep_link_scheme = None;
        let mut autostart = false;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "app_id" => app_id = Some(v.to_string()),
                "name" => name = Some(v.to_string()),
                "version" => version = Some(v.to_string()),
                "company" => company = Some(v.to_string()),
                "description" => description = Some(v.to_string()),
                "exe_name" => exe_name = Some(v.to_string()),
                "deep_link_scheme" if !v.is_empty() => deep_link_scheme = Some(v.to_string()),
                "autostart" => autostart = v == "true",
                _ => {}
            }
        }
        let meta = Self {
            app_id: app_id.ok_or("missing app_id")?,
            name: name.ok_or("missing name")?,
            version: version.ok_or("missing version")?,
            company: company.unwrap_or_default(),
            description: description.unwrap_or_default(),
            exe_name: exe_name.ok_or("missing exe_name")?,
            deep_link_scheme,
            autostart,
        };
        validate_meta(&meta)?;
        Ok(meta)
    }
}

fn validate_meta(meta: &InstallerMeta) -> Result<(), String> {
    validate_plain_name(&meta.app_id, "app_id").map_err(|e| e.to_string())?;
    validate_plain_name(&meta.name, "name").map_err(|e| e.to_string())?;
    validate_plain_name(&meta.exe_name, "exe_name").map_err(|e| e.to_string())?;
    Ok(())
}

/// Decoded installer payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerPayload {
    pub meta: InstallerMeta,
    pub exe_bytes: Vec<u8>,
}

/// Packs `stub_bytes` + compressed `meta` + `exe_bytes` + SHA-256 + trailer into one installer file.
pub fn pack_installer(
    stub_bytes: &[u8],
    meta: &InstallerMeta,
    exe_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    validate_meta(meta)?;
    let meta_bytes = meta.encode();
    let digest: [u8; 32] = Sha256::digest(exe_bytes).into();

    let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
    enc.write_all(exe_bytes)
        .map_err(|e| format!("deflate write: {e}"))?;
    let compressed = enc.finish().map_err(|e| format!("deflate finish: {e}"))?;

    let mut out = Vec::with_capacity(stub_bytes.len() + meta_bytes.len() + compressed.len() + 68);
    out.extend_from_slice(stub_bytes);
    let payload_offset = out.len() as u64;
    out.extend_from_slice(&(meta_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&meta_bytes);
    out.extend_from_slice(&(exe_bytes.len() as u64).to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
    out.extend_from_slice(&digest);
    out.extend_from_slice(&compressed);

    out.extend_from_slice(&payload_offset.to_le_bytes());
    out.extend_from_slice(INSTALLER_MAGIC);
    Ok(out)
}

/// Unpacks and verifies the appended installer payload from a complete setup executable.
pub fn unpack_installer(bytes: &[u8]) -> Result<InstallerPayload, String> {
    if bytes.len() < 20 {
        return Err("installer too short".into());
    }
    let tail = &bytes[bytes.len() - 20..];
    if &tail[8..20] != INSTALLER_MAGIC {
        return Err("missing installer trailer magic".into());
    }
    let payload_off = u64::from_le_bytes(tail[0..8].try_into().unwrap_or([0; 8])) as usize;
    let payload_end = bytes.len() - 20;
    if payload_off >= payload_end {
        return Err("invalid installer payload offset".into());
    }
    let p = &bytes[payload_off..payload_end];
    if p.len() < 4 {
        return Err("truncated metadata length".into());
    }
    let meta_len = u32::from_le_bytes(p[0..4].try_into().unwrap_or([0; 4])) as usize;
    let after_meta = 4 + meta_len;
    if p.len() < after_meta + 8 + 8 + 32 {
        return Err("truncated installer header".into());
    }
    let meta = InstallerMeta::decode(&p[4..after_meta])?;
    let raw_len = u64::from_le_bytes(p[after_meta..after_meta + 8].try_into().unwrap_or([0; 8]));
    let comp_len = u64::from_le_bytes(
        p[after_meta + 8..after_meta + 16]
            .try_into()
            .unwrap_or([0; 8]),
    ) as usize;
    let expected_sha: [u8; 32] = p[after_meta + 16..after_meta + 48]
        .try_into()
        .map_err(|_| "missing payload sha256")?;
    let comp_start = after_meta + 48;
    if comp_start + comp_len != p.len() {
        return Err("installer compressed payload length mismatch".into());
    }
    let mut dec = DeflateDecoder::new(&p[comp_start..]);
    let mut exe_bytes = Vec::new();
    dec.read_to_end(&mut exe_bytes)
        .map_err(|e| format!("deflate decode failed: {e}"))?;
    if exe_bytes.len() as u64 != raw_len {
        return Err("installer decompressed size mismatch".into());
    }
    let actual: [u8; 32] = Sha256::digest(&exe_bytes).into();
    if actual != expected_sha {
        return Err("installer payload sha256 verification failed".into());
    }
    Ok(InstallerPayload { meta, exe_bytes })
}

/// Installs or updates an unpacked payload safely, writing `.mara-install.txt` and `.mara-app-id`.
///
/// Refuses non-empty foreign directories, drive roots, home/well-known folders,
/// symlinks/junctions, and running instances of the app.
pub fn apply_install(
    payload: &InstallerPayload,
    install_dir: &Path,
    data_dir: &Path,
    stub_source: Option<&Path>,
    registry: &mut dyn InstallRegistry,
) -> Result<InstallSpec, String> {
    validate_meta(&payload.meta)?;
    let previous =
        check_install_target(install_dir, &payload.meta.app_id).map_err(|e| e.to_string())?;

    let exe_path = install_dir.join(&payload.meta.exe_name);
    if is_executable_running(&exe_path) {
        return Err(format!(
            "{} is currently running. Please close it and try again.",
            payload.meta.name
        ));
    }
    if is_symlink_or_reparse(&exe_path) {
        return Err("refusing to overwrite a symlink or junction executable".into());
    }

    fs::create_dir_all(install_dir).map_err(|e| e.to_string())?;
    // A folder with files from before stays unmarked: uninstalling will then never delete it.
    write_data_marker(data_dir, &payload.meta.app_id).map_err(|e| e.to_string())?;

    // Write executable atomically via sibling temp file.
    let tmp_exe = install_dir.join(format!(".{}.tmp", payload.meta.exe_name));
    fs::write(&tmp_exe, &payload.exe_bytes).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&tmp_exe, fs::Permissions::from_mode(0o755));
    }
    fs::rename(&tmp_exe, &exe_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_exe);
        e.to_string()
    })?;

    let mut recorded_files = vec![RecordedFile {
        rel_path: payload.meta.exe_name.clone(),
        size: payload.exe_bytes.len() as u64,
        sha256: sha256_hex(&payload.exe_bytes),
    }];

    let uninst_name = format!("{} Uninstall.exe", payload.meta.name);
    validate_plain_name(&uninst_name, "uninstaller name").map_err(|e| e.to_string())?;
    let uninst_path = install_dir.join(&uninst_name);
    let uninstall_cmd = if let Some(src) = stub_source {
        if src.exists() && src != uninst_path {
            if is_symlink_or_reparse(&uninst_path) {
                return Err("refusing to overwrite symlink or junction uninstaller".into());
            }
            let stub_bytes = fs::read(src).map_err(|e| e.to_string())?;
            fs::write(&uninst_path, &stub_bytes).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let _ = fs::set_permissions(&uninst_path, fs::Permissions::from_mode(0o755));
            }
            recorded_files.push(RecordedFile {
                rel_path: uninst_name,
                size: stub_bytes.len() as u64,
                sha256: sha256_hex(&stub_bytes),
            });
        }
        Some(format!("\"{}\" --uninstall", uninst_path.display()))
    } else {
        None
    };

    // On upgrade, remove files from the previous manifest that are no longer part of the app.
    if let Some(prev) = previous {
        for old in prev.files {
            if !recorded_files.iter().any(|f| f.rel_path == old.rel_path) {
                let stale = install_dir.join(&old.rel_path);
                if !is_symlink_or_reparse(&stale) && stale.is_file() {
                    let _ = fs::remove_file(&stale);
                }
            }
        }
    }

    let manifest = InstallManifest {
        app_id: payload.meta.app_id.clone(),
        name: payload.meta.name.clone(),
        version: payload.meta.version.clone(),
        publisher: payload.meta.company.clone(),
        exe_name: payload.meta.exe_name.clone(),
        data_dir: data_dir.to_path_buf(),
        deep_link_scheme: payload.meta.deep_link_scheme.clone(),
        autostart: payload.meta.autostart,
        dirs: Vec::new(),
        files: recorded_files,
    };
    manifest.save(install_dir).map_err(|e| e.to_string())?;

    let spec = InstallSpec {
        app_id: payload.meta.app_id.clone(),
        name: payload.meta.name.clone(),
        version: payload.meta.version.clone(),
        publisher: payload.meta.company.clone(),
        install_dir: install_dir.to_path_buf(),
        exe_name: payload.meta.exe_name.clone(),
        data_dir: data_dir.to_path_buf(),
        deep_link_scheme: payload.meta.deep_link_scheme.clone(),
        autostart: payload.meta.autostart,
        uninstall_command: uninstall_cmd,
    };
    register_install(&spec, registry).map_err(|e| e.to_string())?;
    Ok(spec)
}

/// Runs manifest-based clean uninstall; `data_dir` comes strictly from `.mara-install.txt`.
pub fn apply_uninstall(
    install_dir: &Path,
    expected_app_id: Option<&str>,
    remove_user_data: bool,
    registry: &mut dyn InstallRegistry,
) -> Result<UninstallReport, String> {
    perform_uninstall(install_dir, expected_app_id, remove_user_data, registry)
        .map_err(|e| e.to_string())
}

/// Default per-user install root (`%LOCALAPPDATA%\Programs\<Name>` or `~/.local/share/<Name>`).
pub fn default_install_dir(name: &str) -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("Programs").join(name)
    } else if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home).join(".local/share").join(name)
    } else {
        PathBuf::from(name)
    }
}

/// Default per-user data directory (`%LOCALAPPDATA%\<app_id>` or `$XDG_DATA_HOME/<app_id>`).
pub fn default_data_dir(app_id: &str) -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join(app_id)
    } else if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        PathBuf::from(xdg).join(app_id)
    } else if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home).join(".local/share").join(app_id)
    } else {
        PathBuf::from(app_id)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn clean(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}
