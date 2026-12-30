//! `mara-ship new <name>`: creates a ready-to-build, ready-to-test Mara app project.

use crate::config::{ShipConfig, slug};
use std::fs;
use std::path::Path;

/// Options for scaffolding a new project.
#[derive(Clone, Debug)]
pub struct ScaffoldOptions {
    pub name: String,
    pub dir: std::path::PathBuf,
    pub mara_path: Option<String>,
    pub mara_git: Option<String>,
    pub company: String,
    pub description: String,
    pub app_id: Option<String>,
    pub scheme: Option<String>,
}

/// Writes a complete Mara application project into `opts.dir`.
pub fn create_project(opts: &ScaffoldOptions) -> Result<(), String> {
    let bin = slug(&opts.name);
    let app_id = opts
        .app_id
        .clone()
        .unwrap_or_else(|| format!("dev.mara.{bin}"));
    let dir = &opts.dir;
    if dir.exists() && dir.read_dir().map_err(|e| e.to_string())?.next().is_some() {
        return Err(format!(
            "destination directory {} is not empty",
            dir.display()
        ));
    }
    fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    fs::create_dir_all(dir.join("assets")).map_err(|e| e.to_string())?;
    fs::create_dir_all(dir.join("tests")).map_err(|e| e.to_string())?;
    fs::create_dir_all(dir.join(".cargo")).map_err(|e| e.to_string())?;

    let (mara_dep, testing_dep, ship_dep) = if let Some(path) = &opts.mara_path {
        let p = path.trim_end_matches('/');
        (
            format!("mara = {{ path = \"{p}/crates/mara\" }}"),
            format!("mara-testing = {{ path = \"{p}/crates/mara-testing\" }}"),
            format!("mara-ship = {{ path = \"{p}/crates/mara-ship\" }}"),
        )
    } else if let Some(git) = &opts.mara_git {
        (
            format!("mara = {{ git = \"{git}\" }}"),
            format!("mara-testing = {{ git = \"{git}\" }}"),
            format!("mara-ship = {{ git = \"{git}\" }}"),
        )
    } else {
        (
            "mara = { path = \"../mara/crates/mara\" }".into(),
            "mara-testing = { path = \"../mara/crates/mara-testing\" }".into(),
            "mara-ship = { path = \"../mara/crates/mara-ship\" }".into(),
        )
    };

    let cargo_toml = format!(
        r#"[package]
name = "{bin}"
version = "0.1.0"
edition = "2024"

[dependencies]
{mara_dep}

[build-dependencies]
{ship_dep}

[dev-dependencies]
{testing_dep}

[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
opt-level = 2
debug = false

{DEV_PACKAGES}
[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 4
panic = "abort"
strip = true
"#
    );
    write_file(&dir.join("Cargo.toml"), &cargo_toml)?;

    write_cargo_config(dir)?;

    let cfg = ShipConfig {
        name: opts.name.clone(),
        binary: bin.clone(),
        app_id,
        version: "0.1.0".into(),
        company: opts.company.clone(),
        description: opts.description.clone(),
        icon: "assets/icon.svg".into(),
        categories: vec!["Utility".into()],
        deep_link_scheme: opts.scheme.clone(),
        autostart: false,
        maintainer: format!("{} <dev@example.com>", opts.company),
        license: "MIT".into(),
        sign_command: None,
        update_url: None,
        update_public_key: None,
    };
    write_file(&dir.join("mara-ship.toml"), &cfg.to_toml("assets/icon.svg"))?;

    let build_rs = r#"fn main() {
    if let Err(err) = mara_ship::build::run() {
        panic!("failed to embed Windows resources: {err}");
    }
}
"#;
    write_file(&dir.join("build.rs"), build_rs)?;

    let icon_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <rect x="8" y="8" width="112" height="112" rx="28" fill="#1e3a5f"/>
  <path d="M36 88V40l28 24 28-24v48" fill="none" stroke="#f8fafc" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/>
</svg>
"##;
    write_file(&dir.join("assets/icon.svg"), icon_svg)?;

    let lib_rs = format!(
        r#"use mara::prelude::*;

pub fn app_view(cx: Scope) -> Element {{
    let count = cx.signal(0);
    let theme = cx.signal(Theme::light());
    themed(theme, move |_cx| {{
        column()
            .grow(1.0)
            .justify(Justify::Center)
            .align(Align::Center)
            .gap(16.0)
            .padding(24.0)
            .child(
                text("{name}")
                    .font_size(24.0)
                    .font_weight(650),
            )
            .child(
                text_rx(move || format!("Clicked {{}} times", count.get()))
                    .test_id("count"),
            )
            .child(
                button("Click me")
                    .primary()
                    .test_id("increment")
                    .on_click(move || count.update(|n| *n += 1)),
            )
    }})
}}
"#,
        name = opts.name,
    );
    write_file(&dir.join("src/lib.rs"), &lib_rs)?;

    let main_rs = format!(
        r#"use mara::prelude::*;

fn main() -> mara::Result<()> {{
    App::new()
        .window(Window::new("{name}").size(520.0, 360.0), {crate_ident}::app_view)
        .run()
}}
"#,
        name = opts.name,
        crate_ident = bin.replace('-', "_"),
    );
    write_file(&dir.join("src/main.rs"), &main_rs)?;

    let test_rs = format!(
        r#"use mara_testing::{{TestApp, test_id}};

#[test]
fn counter_updates_and_passes_lint() {{
    let mut app = TestApp::builder()
        .size(520.0, 360.0)
        .build({crate_ident}::app_view);
    app.render();
    assert!(app.lint().is_clean(), "{{}}", app.lint());
    app.click(test_id("increment"));
    app.render();
    let count = app.find(test_id("count")).expect("count node");
    assert!(app.ui().text_content(count).contains("1"));
}}
"#,
        crate_ident = bin.replace('-', "_"),
    );
    write_file(&dir.join("tests/app.rs"), &test_rs)?;

    let gitignore = "/target\n/dist\n*.key\nsigning-key*\nupdate-signing.key\n";
    write_file(&dir.join(".gitignore"), gitignore)?;

    Ok(())
}

/// The dependencies a new app builds unoptimized in debug. The workspace `Cargo.toml` and the guide
/// hold the same list, which a test checks.
const DEV_PACKAGES: &str = include_str!("dev-packages.toml");

/// The script Mara's own repository links with, so that the two cannot drift apart.
#[cfg(unix)]
const LINKER: &str = include_str!("../../../scripts/linker");

fn write_cargo_config(dir: &Path) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut config = String::from(
        "# Faster linking during development (see docs/GUIDE.md, \"Build speed\").\n\
         # On Windows the linker is a small part of a rebuild. The one that comes with\n\
         # Rust makes it about a tenth faster:\n\
         #\n\
         # [target.x86_64-pc-windows-msvc]\n\
         # linker = \"rust-lld.exe\"\n",
    );
    // A script needs its executable bit, which only a Unix system can set.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join(".cargo/linker.sh");
        write_file(&script, LINKER)?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("failed to make {} executable: {e}", script.display()))?;
        config.push_str(
            "\n# ARM64 Linux: links with lld when it is installed, as before when it is not.\n\
             # x86-64 Linux needs nothing, rustc already uses lld there.\n\
             [target.aarch64-unknown-linux-gnu]\n\
             linker = \".cargo/linker.sh\"\n",
        );
    }
    write_file(&dir.join(".cargo/config.toml"), &config)
}

fn write_file(path: &Path, content: &str) -> Result<(), String> {
    fs::write(path, content).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::DEV_PACKAGES;

    #[test]
    fn workspace_and_guide_hold_the_same_unoptimized_packages() {
        for copy in [
            include_str!("../../../Cargo.toml"),
            include_str!("../../../docs/GUIDE.md"),
        ] {
            assert!(
                copy.replace("\r\n", "\n")
                    .contains(&DEV_PACKAGES.replace("\r\n", "\n"))
            );
        }
    }
}
