//! Linux desktop entry, AppStream metadata, `.tar.gz` bundle, and pure-Rust `.deb` builder.

use crate::config::ShipConfig;
use crate::icon::{IconSource, LINUX_ICON_SIZES};
use crate::manifest::xml_escape;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::io::Write;
use tar::{Builder, Header};

/// Generates a freedesktop.org `.desktop` entry file.
pub fn build_desktop_entry(cfg: &ShipConfig, exec_path: &str) -> String {
    let mut out = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.5\n\
         Name={name}\n\
         Comment={desc}\n\
         Exec={exec}\n\
         Icon={id}\n\
         Terminal=false\n\
         Categories={cats};\n\
         StartupWMClass={id}\n",
        name = cfg.name,
        desc = cfg.description,
        exec = exec_path,
        id = cfg.app_id,
        cats = cfg.categories.join(";"),
    );
    if let Some(scheme) = &cfg.deep_link_scheme {
        out.push_str(&format!("MimeType=x-scheme-handler/{scheme};\n"));
    }
    out
}

/// Generates an AppStream metainfo XML file (`<app_id>.metainfo.xml`).
pub fn build_appstream_xml(cfg: &ShipConfig) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>{id}</id>
  <name>{name}</name>
  <summary>{desc}</summary>
  <metadata_license>CC0-1.0</metadata_license>
  <project_license>{license}</project_license>
  <developer id="{id}">
    <name>{company}</name>
  </developer>
  <description>
    <p>{desc}</p>
  </description>
  <launchable type="desktop-id">{id}.desktop</launchable>
  <releases>
    <release version="{version}"/>
  </releases>
</component>
"#,
        id = xml_escape(&cfg.app_id),
        name = xml_escape(&cfg.name),
        desc = xml_escape(&cfg.description),
        license = xml_escape(&cfg.license),
        company = xml_escape(&cfg.company),
        version = xml_escape(&cfg.version),
    )
}

/// Generates a POSIX per-user `install.sh` for the `.tar.gz` bundle.
pub fn build_install_script(cfg: &ShipConfig) -> String {
    format!(
        r#"#!/bin/sh
set -eu

DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
PREFIX="${{XDG_DATA_HOME:-$HOME/.local/share}}"
BIN_DIR="${{HOME}}/.local/bin"

mkdir -p "$BIN_DIR" "$PREFIX/applications" "$PREFIX/metainfo" "$PREFIX/icons"
install -m 755 "$DIR/bin/{bin}" "$BIN_DIR/{bin}"
cp -R "$DIR/share/icons/." "$PREFIX/icons/"
sed "s|@EXEC@|$BIN_DIR/{bin}|g" "$DIR/share/applications/{id}.desktop" > "$PREFIX/applications/{id}.desktop"
cp "$DIR/share/metainfo/{id}.metainfo.xml" "$PREFIX/metainfo/{id}.metainfo.xml"

echo "Installed {name} to $BIN_DIR/{bin}"
"#,
        bin = cfg.binary,
        id = cfg.app_id,
        name = cfg.name,
    )
}

/// Generates a POSIX per-user `uninstall.sh` with optional `--remove-data`.
pub fn build_uninstall_script(cfg: &ShipConfig) -> String {
    format!(
        r#"#!/bin/sh
set -eu

REMOVE_DATA=0
for arg in "$@"; do
  if [ "$arg" = "--remove-data" ]; then
    REMOVE_DATA=1
  fi
done

DATA_HOME="${{XDG_DATA_HOME:-$HOME/.local/share}}"
CONFIG_HOME="${{XDG_CONFIG_HOME:-$HOME/.config}}"
BIN_DIR="${{HOME}}/.local/bin"

rm -f "$BIN_DIR/{bin}"
rm -f "$DATA_HOME/applications/{id}.desktop"
rm -f "$DATA_HOME/metainfo/{id}.metainfo.xml"
for sz in 16 24 32 48 64 128 256 512; do
  rm -f "$DATA_HOME/icons/hicolor/${{sz}}x${{sz}}/apps/{id}.png"
done
rm -f "$DATA_HOME/icons/hicolor/scalable/apps/{id}.svg"

if [ "$REMOVE_DATA" = "1" ]; then
  rm -rf "$DATA_HOME/{bin}" "$CONFIG_HOME/{bin}"
  echo "Removed {name} and its user data."
else
  echo "Removed {name}. User data was kept (pass --remove-data to delete it)."
fi
"#,
        bin = cfg.binary,
        id = cfg.app_id,
        name = cfg.name,
    )
}

/// Builds a self-contained `.tar.gz` bundle containing binary, icons, metadata, and install/uninstall scripts.
pub fn build_tar_gz(
    cfg: &ShipConfig,
    bin_bytes: &[u8],
    icon: &IconSource,
    arch: &str,
) -> Result<Vec<u8>, String> {
    let root = format!("{}-{}-linux-{arch}", cfg.binary, cfg.version);
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    {
        let mut tar = Builder::new(&mut gz);
        append_bytes(
            &mut tar,
            &format!("{root}/bin/{}", cfg.binary),
            bin_bytes,
            0o755,
        )?;
        let desktop = build_desktop_entry(cfg, "@EXEC@");
        append_bytes(
            &mut tar,
            &format!("{root}/share/applications/{}.desktop", cfg.app_id),
            desktop.as_bytes(),
            0o644,
        )?;
        let metainfo = build_appstream_xml(cfg);
        append_bytes(
            &mut tar,
            &format!("{root}/share/metainfo/{}.metainfo.xml", cfg.app_id),
            metainfo.as_bytes(),
            0o644,
        )?;
        for &size in LINUX_ICON_SIZES {
            let png = icon.render_png(size)?;
            append_bytes(
                &mut tar,
                &format!(
                    "{root}/share/icons/hicolor/{size}x{size}/apps/{}.png",
                    cfg.app_id
                ),
                &png,
                0o644,
            )?;
        }
        if let Some(svg) = icon.svg_bytes() {
            append_bytes(
                &mut tar,
                &format!(
                    "{root}/share/icons/hicolor/scalable/apps/{}.svg",
                    cfg.app_id
                ),
                svg,
                0o644,
            )?;
        }
        let install_sh = build_install_script(cfg);
        append_bytes(
            &mut tar,
            &format!("{root}/install.sh"),
            install_sh.as_bytes(),
            0o755,
        )?;
        let uninstall_sh = build_uninstall_script(cfg);
        append_bytes(
            &mut tar,
            &format!("{root}/uninstall.sh"),
            uninstall_sh.as_bytes(),
            0o755,
        )?;
        tar.finish().map_err(|e| format!("tar finish: {e}"))?;
    }
    gz.finish().map_err(|e| format!("gzip finish: {e}"))
}

/// Maps a Rust/Cargo architecture string to a Debian architecture name.
pub fn deb_arch(arch: &str) -> &'static str {
    match arch {
        "x86_64" | "amd64" => "amd64",
        "aarch64" | "arm64" => "arm64",
        "x86" | "i386" | "i686" => "i386",
        _ => "amd64",
    }
}

/// Builds a valid Debian `.deb` archive in pure Rust (no `dpkg-deb` needed).
pub fn build_deb(
    cfg: &ShipConfig,
    bin_bytes: &[u8],
    icon: &IconSource,
    arch: &str,
) -> Result<Vec<u8>, String> {
    let mut installed_bytes = bin_bytes.len() as u64;

    // data.tar.gz
    let mut data_gz = GzEncoder::new(Vec::new(), Compression::default());
    {
        let mut tar = Builder::new(&mut data_gz);
        let exec = format!("/usr/bin/{}", cfg.binary);
        append_bytes(
            &mut tar,
            &format!("./usr/bin/{}", cfg.binary),
            bin_bytes,
            0o755,
        )?;

        let desktop = build_desktop_entry(cfg, &exec);
        installed_bytes += desktop.len() as u64;
        append_bytes(
            &mut tar,
            &format!("./usr/share/applications/{}.desktop", cfg.app_id),
            desktop.as_bytes(),
            0o644,
        )?;

        let metainfo = build_appstream_xml(cfg);
        installed_bytes += metainfo.len() as u64;
        append_bytes(
            &mut tar,
            &format!("./usr/share/metainfo/{}.metainfo.xml", cfg.app_id),
            metainfo.as_bytes(),
            0o644,
        )?;

        for &size in LINUX_ICON_SIZES {
            let png = icon.render_png(size)?;
            installed_bytes += png.len() as u64;
            append_bytes(
                &mut tar,
                &format!(
                    "./usr/share/icons/hicolor/{size}x{size}/apps/{}.png",
                    cfg.app_id
                ),
                &png,
                0o644,
            )?;
        }
        if let Some(svg) = icon.svg_bytes() {
            installed_bytes += svg.len() as u64;
            append_bytes(
                &mut tar,
                &format!("./usr/share/icons/hicolor/scalable/apps/{}.svg", cfg.app_id),
                svg,
                0o644,
            )?;
        }
        tar.finish().map_err(|e| format!("data tar finish: {e}"))?;
    }
    let data_tar_gz = data_gz
        .finish()
        .map_err(|e| format!("data gzip finish: {e}"))?;

    // control.tar.gz
    let installed_kb = installed_bytes.div_ceil(1024).max(1);
    let pkg_name = sanitize_deb_package(&cfg.binary);
    let control = format!(
        "Package: {pkg_name}\n\
         Version: {version}\n\
         Section: utils\n\
         Priority: optional\n\
         Architecture: {darch}\n\
         Installed-Size: {installed_kb}\n\
         Maintainer: {maint}\n\
         Description: {desc}\n",
        version = cfg.version,
        darch = deb_arch(arch),
        maint = cfg.maintainer,
        desc = cfg.description,
    );
    let mut ctrl_gz = GzEncoder::new(Vec::new(), Compression::default());
    {
        let mut tar = Builder::new(&mut ctrl_gz);
        append_bytes(&mut tar, "./control", control.as_bytes(), 0o644)?;
        tar.finish()
            .map_err(|e| format!("control tar finish: {e}"))?;
    }
    let control_tar_gz = ctrl_gz
        .finish()
        .map_err(|e| format!("control gzip finish: {e}"))?;

    // GNU ar archive: !<arch>\n + debian-binary + control.tar.gz + data.tar.gz
    let mut deb = Vec::new();
    deb.extend_from_slice(b"!<arch>\n");
    append_ar_member(&mut deb, "debian-binary", b"2.0\n");
    append_ar_member(&mut deb, "control.tar.gz", &control_tar_gz);
    append_ar_member(&mut deb, "data.tar.gz", &data_tar_gz);
    Ok(deb)
}

/// Parses members of a GNU `ar` archive (used to verify generated `.deb` files).
pub fn parse_ar(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if !bytes.starts_with(b"!<arch>\n") {
        return Err("missing GNU ar magic".into());
    }
    let mut pos = 8usize;
    let mut out = Vec::new();
    while pos < bytes.len() {
        if pos + 60 > bytes.len() {
            return Err("truncated ar member header".into());
        }
        let header = &bytes[pos..pos + 60];
        if &header[58..60] != b"`\n" {
            return Err("invalid ar member terminator".into());
        }
        let name = std::str::from_utf8(&header[0..16])
            .map_err(|_| "non-utf8 ar name")?
            .trim()
            .trim_end_matches('/')
            .to_string();
        let size_str = std::str::from_utf8(&header[48..58])
            .map_err(|_| "non-utf8 ar size")?
            .trim();
        let size = size_str
            .parse::<usize>()
            .map_err(|_| format!("invalid ar size {size_str:?}"))?;
        pos += 60;
        if pos + size > bytes.len() {
            return Err("ar member body truncated".into());
        }
        out.push((name, bytes[pos..pos + size].to_vec()));
        pos += size;
        if pos % 2 == 1 {
            pos += 1;
        }
    }
    Ok(out)
}

fn append_bytes<W: Write>(
    tar: &mut Builder<W>,
    path: &str,
    data: &[u8],
    mode: u32,
) -> Result<(), String> {
    let mut header = Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(mode);
    header.set_uid(0);
    header.set_gid(0);
    header.set_cksum();
    tar.append_data(&mut header, path, data)
        .map_err(|e| format!("tar append {path}: {e}"))
}

fn append_ar_member(out: &mut Vec<u8>, name: &str, data: &[u8]) {
    let hdr = format!(
        "{name:<16}{mtime:<12}{uid:<6}{gid:<6}{mode:<8}{size:<10}`\n",
        mtime = 0,
        uid = 0,
        gid = 0,
        mode = "100644",
        size = data.len(),
    );
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(data);
    if !data.len().is_multiple_of(2) {
        out.push(b'\n');
    }
}

fn sanitize_deb_package(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if s.is_empty() { "app".into() } else { s }
}
