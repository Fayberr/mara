//! Tiny `build.rs` helper for embedding icon, version info, and manifest on Windows.
//!
//! No external resource compiler is needed: this writes a COFF `.obj` with
//! `.rsrc$01` / `.rsrc$02` sections and passes it directly to the linker.
//!
//! ```no_run
//! // build.rs
//! mara_ship::build::run().expect("embed Windows resources");
//! ```

use crate::config::ShipConfig;
use crate::icon::{ICO_SIZES, IconSource, build_ico};
use crate::winres::{CoffArch, ResourceSet};
use std::env;
use std::fs;
use std::path::Path;

/// Reads `mara-ship.toml` from the crate root and embeds Windows resources when targeting Windows.
pub fn run() -> Result<(), String> {
    println!("cargo:rerun-if-changed=mara-ship.toml");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return Ok(());
    }
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?;
    let cfg_path = Path::new(&manifest_dir).join("mara-ship.toml");
    let cfg = ShipConfig::load(&cfg_path)?;
    emit_windows_resources(&cfg)
}

/// Emits a COFF resource object for `cfg` into `OUT_DIR` and links it into binaries.
pub fn emit_windows_resources(cfg: &ShipConfig) -> Result<(), String> {
    println!("cargo:rerun-if-changed={}", cfg.icon.display());
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".into());
    let arch = CoffArch::from_cargo_arch(&target_arch)?;
    let out_dir = env::var("OUT_DIR").map_err(|e| e.to_string())?;
    let out_path = Path::new(&out_dir).join("mara_resources.obj");

    let source = IconSource::load(&cfg.icon)?;
    let (_ico, frames) = build_ico(&source, ICO_SIZES)?;
    let exe_name = format!("{}.exe", cfg.binary);
    let resources = ResourceSet::for_app(
        &cfg.app_id,
        &cfg.version,
        &cfg.company,
        &cfg.description,
        &cfg.name,
        &exe_name,
        &frames,
    );
    let coff = resources.encode_coff(arch);
    fs::write(&out_path, coff)
        .map_err(|e| format!("failed to write {}: {e}", out_path.display()))?;
    println!("cargo:rustc-link-arg-bins={}", out_path.display());
    Ok(())
}
