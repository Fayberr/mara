//! Ed25519 update key generation, manifest signing, and external code-signing hook.
//!
//! Uses audited crates (`ed25519-dalek`, `sha2`, `getrandom`) with zero
//! home-made cryptography.

use ed25519_dalek::SigningKey;
use mara_desktop::update::{Manifest, from_hex_array, to_hex};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Generates a fresh Ed25519 key pair in `out_dir`.
///
/// Creates `update-signing.key` atomically with mode `0600` on Unix (**never
/// commit**) and `update-signing.pub`. Refuses to overwrite existing keys
/// unless `force` is `true`.
pub fn keygen(out_dir: &Path, force: bool) -> Result<(PathBuf, PathBuf, [u8; 32]), String> {
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let priv_path = out_dir.join("update-signing.key");
    let pub_path = out_dir.join("update-signing.pub");
    if force {
        let _ = fs::remove_file(&priv_path);
        let _ = fs::remove_file(&pub_path);
    } else if priv_path.exists() || pub_path.exists() {
        return Err(format!(
            "key file already exists in {} (pass --force to overwrite)",
            out_dir.display()
        ));
    }

    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| format!("OS CSPRNG failed: {e}"))?;
    let signing_key = SigningKey::from_bytes(&seed);
    let pk = signing_key.verifying_key().to_bytes();

    // Open with owner-only permissions from inode creation so the key is never group/world readable.
    let mut priv_opts = OpenOptions::new();
    priv_opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        priv_opts.mode(0o600);
    }
    let mut priv_file = priv_opts
        .open(&priv_path)
        .map_err(|e| format!("failed to create {}: {e}", priv_path.display()))?;
    priv_file
        .write_all(format!("{}\n", to_hex(&seed)).as_bytes())
        .map_err(|e| e.to_string())?;
    priv_file.sync_all().map_err(|e| e.to_string())?;

    let mut pub_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&pub_path)
        .map_err(|e| format!("failed to create {}: {e}", pub_path.display()))?;
    pub_file
        .write_all(format!("{}\n", to_hex(&pk)).as_bytes())
        .map_err(|e| e.to_string())?;
    Ok((priv_path, pub_path, pk))
}

/// Loads a 32-byte hex Ed25519 key from `path`.
pub fn read_key32(path: &Path) -> Result<[u8; 32], String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("failed to read key {}: {e}", path.display()))?;
    from_hex_array::<32>(&text)
        .ok_or_else(|| format!("key file {} must contain 64 hex characters", path.display()))
}

/// Signs an update artifact file into a `mara-update-v1` manifest.
pub fn sign_manifest(
    seed: &[u8; 32],
    app_id: &str,
    version: &str,
    platform: &str,
    url: &str,
    artifact_path: &Path,
    notes: &str,
) -> Result<String, String> {
    let bytes = fs::read(artifact_path)
        .map_err(|e| format!("failed to read artifact {}: {e}", artifact_path.display()))?;
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    let manifest = Manifest {
        app: app_id.into(),
        version: version.into(),
        platform: platform.into(),
        url: url.into(),
        sha256: digest,
        size: bytes.len() as u64,
        files: Vec::new(),
        notes: notes.into(),
    };
    Ok(manifest.sign(seed))
}

/// Invokes a user-provided code-signing command, replacing `{file}` / `{path}` with `target`.
pub fn run_signing_command(template: &str, target: &Path) -> Result<(), String> {
    let target_str = target.to_string_lossy();
    let expanded = template
        .replace("{file}", &target_str)
        .replace("{path}", &target_str);
    let mut parts = split_shell_words(&expanded)?;
    if parts.is_empty() {
        return Err("signing command is empty".into());
    }
    let program = parts.remove(0);
    let status = Command::new(&program)
        .args(&parts)
        .status()
        .map_err(|e| format!("failed to run signing command '{program}': {e}"))?;
    if !status.success() {
        return Err(format!(
            "signing command '{program}' exited with status {status}"
        ));
    }
    Ok(())
}

fn split_shell_words(input: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut in_word = false;
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(q) => {
                if q == '"' && ch == '\\' {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else {
                    cur.push(ch);
                }
            }
            None => match ch {
                '"' | '\'' => {
                    quote = Some(ch);
                    in_word = true;
                }
                c if c.is_whitespace() => {
                    if in_word {
                        words.push(std::mem::take(&mut cur));
                        in_word = false;
                    }
                }
                c => {
                    cur.push(c);
                    in_word = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err("unclosed quote in signing command".into());
    }
    if in_word {
        words.push(cur);
    }
    Ok(words)
}
