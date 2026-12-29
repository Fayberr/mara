//! Packaging configuration (`mara-ship.toml`).

use std::fs;
use std::path::{Path, PathBuf};

/// Configuration describing an application to package and ship.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShipConfig {
    /// Display name (for example `"Fieldnote"`).
    pub name: String,
    /// Binary name without extension (for example `"fieldnote"`).
    pub binary: String,
    /// Reverse-DNS app identifier (for example `"dev.mara.fieldnote"`).
    pub app_id: String,
    /// Semantic version string (for example `"0.1.0"`).
    pub version: String,
    /// Publisher or company name.
    pub company: String,
    /// Short one-line description.
    pub description: String,
    /// Path to source icon (`.svg` or `.png`), relative to config file directory.
    pub icon: PathBuf,
    /// Freedesktop desktop categories (semicolon-separated when emitted).
    pub categories: Vec<String>,
    /// Optional custom URL scheme (`scheme://`) for deep-link registration.
    pub deep_link_scheme: Option<String>,
    /// Optional start-with-system default for installer registration.
    pub autostart: bool,
    /// Optional maintainer email for `.deb` control metadata.
    pub maintainer: String,
    /// Optional license identifier (for example `"MIT"`).
    pub license: String,
    /// Optional code-signing command template (`{file}` is replaced with the binary path).
    pub sign_command: Option<String>,
    /// Optional update manifest URL (HTTPS).
    pub update_url: Option<String>,
    /// Optional path to Ed25519 public key hex file for updates.
    pub update_public_key: Option<PathBuf>,
}

impl ShipConfig {
    /// Loads `mara-ship.toml` from `path`, resolving relative asset paths against its parent directory.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        Self::parse(&text, base)
    }

    /// Parses `mara-ship.toml` text, resolving relative paths against `base_dir`.
    pub fn parse(text: &str, base_dir: &Path) -> Result<Self, String> {
        let table: toml::Table =
            toml::from_str(text).map_err(|e| format!("invalid mara-ship.toml: {e}"))?;
        let app = table
            .get("app")
            .and_then(toml::Value::as_table)
            .ok_or("mara-ship.toml missing [app] table")?;
        let req = |key: &str| -> Result<String, String> {
            app.get(key)
                .and_then(toml::Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("mara-ship.toml [app] missing string key '{key}'"))
        };
        let opt = |key: &str| -> Option<String> {
            app.get(key)
                .and_then(toml::Value::as_str)
                .map(str::to_string)
        };
        let name = req("name")?;
        let binary = opt("binary").unwrap_or_else(|| slug(&name));
        let app_id = opt("app_id").unwrap_or_else(|| format!("dev.mara.{binary}"));
        let version = req("version")?;
        let company = opt("company").unwrap_or_else(|| name.clone());
        let description = opt("description").unwrap_or_else(|| name.clone());
        let icon_rel = opt("icon").unwrap_or_else(|| "assets/icon.svg".into());
        let categories = app
            .get("categories")
            .and_then(toml::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["Utility".into()]);
        let deep_link_scheme = opt("deep_link_scheme");
        let autostart = app
            .get("autostart")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false);
        let maintainer =
            opt("maintainer").unwrap_or_else(|| format!("{company} <dev@example.com>"));
        let license = opt("license").unwrap_or_else(|| "MIT".into());

        let sign_command = table
            .get("signing")
            .and_then(toml::Value::as_table)
            .and_then(|t| t.get("command"))
            .and_then(toml::Value::as_str)
            .map(str::to_string);

        let updates = table.get("updates").and_then(toml::Value::as_table);
        let update_url = updates
            .and_then(|t| t.get("manifest_url"))
            .and_then(toml::Value::as_str)
            .map(str::to_string);
        let update_public_key = updates
            .and_then(|t| t.get("public_key"))
            .and_then(toml::Value::as_str)
            .map(|p| base_dir.join(p));

        Ok(Self {
            name,
            binary,
            app_id,
            version,
            company,
            description,
            icon: base_dir.join(icon_rel),
            categories,
            deep_link_scheme,
            autostart,
            maintainer,
            license,
            sign_command,
            update_url,
            update_public_key,
        })
    }

    /// Formats `self` as a clean `mara-ship.toml` file.
    pub fn to_toml(&self, icon_rel: &str) -> String {
        let mut out = format!(
            "[app]\n\
             name = {name:?}\n\
             binary = {binary:?}\n\
             app_id = {app_id:?}\n\
             version = {version:?}\n\
             company = {company:?}\n\
             description = {description:?}\n\
             icon = {icon_rel:?}\n\
             categories = {cats:?}\n\
             maintainer = {maintainer:?}\n\
             license = {license:?}\n",
            name = self.name,
            binary = self.binary,
            app_id = self.app_id,
            version = self.version,
            company = self.company,
            description = self.description,
            cats = self.categories,
            maintainer = self.maintainer,
            license = self.license,
        );
        if let Some(scheme) = &self.deep_link_scheme {
            out.push_str(&format!("deep_link_scheme = {scheme:?}\n"));
        }
        if self.autostart {
            out.push_str("autostart = true\n");
        }
        out.push_str(
            "\n# [signing]\n\
             # command = \"signtool sign /fd sha256 /tr http://timestamp.digicert.com /td sha256 /a {file}\"\n\
             \n# [updates]\n\
             # manifest_url = \"https://example.com/updates/manifest.txt\"\n\
             # public_key = \"update-signing.pub\"\n",
        );
        out
    }
}

/// Converts a display name into a lowercase slug suitable for crate and binary names.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() { "app".into() } else { out }
}
