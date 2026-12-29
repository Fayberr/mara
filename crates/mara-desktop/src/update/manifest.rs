//! Canonical signed update manifest (`mara-update-v1`) and semver ordering.
//!
//! Signature verification uses `ed25519_dalek::VerifyingKey::verify_strict`
//! over the exact raw bytes preceding `signature=` before any field is parsed.

use crate::{DesktopError, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use std::cmp::Ordering;
use std::fmt;
use std::fmt::Write as _;

/// Manifest format identifier.
pub const MANIFEST_FORMAT: &str = "mara-update-v1";

/// Hex-encodes `bytes` as lowercase ASCII.
pub fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Decodes an ASCII hex string into bytes, returning `None` on invalid length or digits.
pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

/// Decodes a fixed-size hex string into `[u8; N]`.
pub fn from_hex_array<const N: usize>(s: &str) -> Option<[u8; N]> {
    let bytes = from_hex(s)?;
    bytes.try_into().ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Simple semantic version (`major.minor.patch[-prerelease]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Option<String>,
}

impl Version {
    /// Parses a version string such as `"1.2.3"`, `"v1.2.3"`, or `"1.2.3-beta.1"`.
    pub fn parse(raw: &str) -> Result<Self> {
        let s = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
            Some(_) => {
                return Err(DesktopError::InvalidInput(format!(
                    "empty prerelease in version {raw:?}"
                )));
            }
            None => (s, None),
        };
        let core = core.split_once('+').map_or(core, |(c, _)| c);
        let mut parts = core.split('.');
        let major = parts
            .next()
            .and_then(|p| p.parse::<u64>().ok())
            .ok_or_else(|| DesktopError::InvalidInput(format!("invalid version {raw:?}")))?;
        let minor = parts
            .next()
            .and_then(|p| p.parse::<u64>().ok())
            .ok_or_else(|| DesktopError::InvalidInput(format!("invalid version {raw:?}")))?;
        let patch = parts
            .next()
            .and_then(|p| p.parse::<u64>().ok())
            .ok_or_else(|| DesktopError::InvalidInput(format!("invalid version {raw:?}")))?;
        if parts.next().is_some() {
            return Err(DesktopError::InvalidInput(format!(
                "too many segments in version {raw:?}"
            )));
        }
        Ok(Self {
            major,
            minor,
            patch,
            prerelease: pre,
        })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.prerelease, &other.prerelease) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.prerelease {
            write!(f, "-{pre}")?;
        }
        Ok(())
    }
}

/// An extra signed file entry included in a multi-file release manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestFile {
    /// Relative destination path inside the install directory (no `..` or root).
    pub path: String,
    /// Download URL (HTTPS required unless `allow_http` is set).
    pub url: String,
    /// Expected SHA-256 digest of the file.
    pub sha256: [u8; 32],
    /// Expected byte length of the file.
    pub size: u64,
}

/// Unsigned update manifest payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// Application identifier (must match [`super::UpdateConfig::app_id`]).
    pub app: String,
    /// Release version string.
    pub version: String,
    /// Target platform string (for example `"windows-x86_64"` or `"linux-x86_64"`).
    pub platform: String,
    /// Primary artifact download URL (HTTPS required unless `allow_http` is set).
    pub url: String,
    /// Expected SHA-256 digest of the primary artifact.
    pub sha256: [u8; 32],
    /// Expected byte length of the primary artifact.
    pub size: u64,
    /// Optional additional signed files covered by the same Ed25519 signature.
    pub files: Vec<ManifestFile>,
    /// Optional human-readable release notes.
    pub notes: String,
}

impl Manifest {
    /// Serializes the canonical bytes covered by the Ed25519 signature.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let escaped_notes = escape_value(&self.notes);
        let mut s = format!(
            "format={MANIFEST_FORMAT}\n\
             app={app}\n\
             version={version}\n\
             platform={platform}\n\
             url={url}\n\
             sha256={sha}\n\
             size={size}\n\
             notes={escaped_notes}\n",
            app = sanitize_single_line(&self.app),
            version = sanitize_single_line(&self.version),
            platform = sanitize_single_line(&self.platform),
            url = sanitize_single_line(&self.url),
            sha = to_hex(&self.sha256),
            size = self.size,
        );
        for (idx, file) in self.files.iter().enumerate() {
            let _ = writeln!(s, "file.{idx}.path={}", sanitize_single_line(&file.path));
            let _ = writeln!(s, "file.{idx}.url={}", sanitize_single_line(&file.url));
            let _ = writeln!(s, "file.{idx}.sha256={}", to_hex(&file.sha256));
            let _ = writeln!(s, "file.{idx}.size={}", file.size);
        }
        s.into_bytes()
    }

    /// Signs this manifest with a 32-byte Ed25519 secret seed and returns the complete manifest text.
    pub fn sign(&self, seed: &[u8; 32]) -> String {
        let signing_key = SigningKey::from_bytes(seed);
        let payload = self.canonical_bytes();
        let sig = signing_key.sign(&payload);
        let mut out = String::from_utf8(payload).unwrap_or_default();
        out.push_str("signature=");
        out.push_str(&to_hex(&sig.to_bytes()));
        out.push('\n');
        out
    }

    /// Verifies the Ed25519 signature strictly over the exact raw bytes before parsing any field.
    pub fn parse_and_verify(raw: &[u8], public_key: &[u8; 32]) -> Result<Self> {
        let text = std::str::from_utf8(raw)
            .map_err(|_| DesktopError::Protocol("manifest is not valid UTF-8".into()))?;
        let Some(sig_marker) = text.rfind("\nsignature=") else {
            return Err(DesktopError::Protocol("manifest missing signature".into()));
        };
        let signed_bytes = &raw[..=sig_marker];
        let sig_line = text[sig_marker + 1 + "signature=".len()..].trim();
        let sig_bytes = from_hex_array::<64>(sig_line).ok_or_else(|| {
            DesktopError::Protocol("manifest signature is not 64-byte hex".into())
        })?;
        let verifying_key = VerifyingKey::from_bytes(public_key)
            .map_err(|_| DesktopError::InvalidInput("invalid Ed25519 public key".into()))?;
        let signature = Signature::from_bytes(&sig_bytes);
        verifying_key
            .verify_strict(signed_bytes, &signature)
            .map_err(|_| DesktopError::Protocol("manifest signature verification failed".into()))?;

        // Reject any trailing bytes after the signature line.
        let after_sig = &text[sig_marker + 1 + "signature=".len()..];
        if after_sig.trim_end_matches(['\r', '\n']).contains('\n') {
            return Err(DesktopError::Protocol(
                "unexpected trailing content after manifest signature".into(),
            ));
        }

        // Only after strict signature verification do we parse fields.
        let mut format = None;
        let mut app = None;
        let mut version = None;
        let mut platform = None;
        let mut url = None;
        let mut sha256 = None;
        let mut size = None;
        let mut notes = String::new();
        #[derive(Default)]
        struct PartialFile {
            path: Option<String>,
            url: Option<String>,
            sha256: Option<[u8; 32]>,
            size: Option<u64>,
        }
        let mut file_fields: std::collections::BTreeMap<usize, PartialFile> =
            std::collections::BTreeMap::new();

        let body = &text[..=sig_marker];
        for line in body.lines() {
            let Some((key, val)) = line.split_once('=') else {
                return Err(DesktopError::Protocol(format!(
                    "malformed manifest line: {line:?}"
                )));
            };
            match key {
                "format" => format = Some(val.to_string()),
                "app" => app = Some(val.to_string()),
                "version" => version = Some(val.to_string()),
                "platform" => platform = Some(val.to_string()),
                "url" => url = Some(val.to_string()),
                "sha256" => {
                    sha256 = Some(from_hex_array::<32>(val).ok_or_else(|| {
                        DesktopError::Protocol("manifest sha256 is not 32-byte hex".into())
                    })?);
                }
                "size" => {
                    size = Some(val.parse::<u64>().map_err(|_| {
                        DesktopError::Protocol("manifest size is not an integer".into())
                    })?);
                }
                "notes" => notes = unescape_value(val),
                other if other.starts_with("file.") => {
                    let rest = &other["file.".len()..];
                    let Some((idx_s, field)) = rest.split_once('.') else {
                        return Err(DesktopError::Protocol(format!(
                            "malformed manifest file key: {other:?}"
                        )));
                    };
                    let idx = idx_s.parse::<usize>().map_err(|_| {
                        DesktopError::Protocol(format!("invalid file index: {idx_s:?}"))
                    })?;
                    let slot = file_fields.entry(idx).or_default();
                    match field {
                        "path" => slot.path = Some(val.to_string()),
                        "url" => slot.url = Some(val.to_string()),
                        "sha256" => {
                            slot.sha256 = Some(from_hex_array::<32>(val).ok_or_else(|| {
                                DesktopError::Protocol(
                                    "manifest file sha256 is not 32-byte hex".into(),
                                )
                            })?);
                        }
                        "size" => {
                            slot.size = Some(val.parse::<u64>().map_err(|_| {
                                DesktopError::Protocol(
                                    "manifest file size is not an integer".into(),
                                )
                            })?);
                        }
                        _ => {
                            return Err(DesktopError::Protocol(format!(
                                "unexpected manifest file field: {field:?}"
                            )));
                        }
                    }
                }
                other => {
                    return Err(DesktopError::Protocol(format!(
                        "unexpected manifest key: {other:?}"
                    )));
                }
            }
        }

        if format.as_deref() != Some(MANIFEST_FORMAT) {
            return Err(DesktopError::Protocol(format!(
                "unsupported manifest format: {format:?}"
            )));
        }
        let mut files = Vec::with_capacity(file_fields.len());
        for (_, partial) in file_fields {
            let path = partial
                .path
                .ok_or_else(|| DesktopError::Protocol("manifest file missing path".into()))?;
            super::validate_relative_path(&path)?;
            files.push(ManifestFile {
                path,
                url: partial
                    .url
                    .ok_or_else(|| DesktopError::Protocol("manifest file missing url".into()))?,
                sha256: partial
                    .sha256
                    .ok_or_else(|| DesktopError::Protocol("manifest file missing sha256".into()))?,
                size: partial
                    .size
                    .ok_or_else(|| DesktopError::Protocol("manifest file missing size".into()))?,
            });
        }
        let manifest = Self {
            app: app.ok_or_else(|| DesktopError::Protocol("manifest missing app".into()))?,
            version: version
                .ok_or_else(|| DesktopError::Protocol("manifest missing version".into()))?,
            platform: platform
                .ok_or_else(|| DesktopError::Protocol("manifest missing platform".into()))?,
            url: url.ok_or_else(|| DesktopError::Protocol("manifest missing url".into()))?,
            sha256: sha256
                .ok_or_else(|| DesktopError::Protocol("manifest missing sha256".into()))?,
            size: size.ok_or_else(|| DesktopError::Protocol("manifest missing size".into()))?,
            files,
            notes,
        };
        Version::parse(&manifest.version)?;
        Ok(manifest)
    }
}

/// Returns the default platform identifier for the running binary.
pub fn current_platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

fn sanitize_single_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

fn escape_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}
