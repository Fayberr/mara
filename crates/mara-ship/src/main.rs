//! `mara-ship` command-line tool for creating, packaging, and signing Mara apps.

use mara_ship::config::ShipConfig;
use mara_ship::icon::{ICO_SIZES, IconSource, build_ico, write_linux_icons};
use mara_ship::installer::{InstallerMeta, pack_installer};
use mara_ship::linux::{build_appstream_xml, build_deb, build_desktop_entry, build_tar_gz};
use mara_ship::pe_inspect::parse_pe_resources;
use mara_ship::scaffold::{ScaffoldOptions, create_project};
use mara_ship::signing::{keygen, read_key32, run_signing_command, sign_manifest};
use mara_ship::version::parse_version_info;
use mara_ship::winres::{CoffArch, RT_GROUP_ICON, RT_ICON, RT_MANIFEST, RT_VERSION, ResourceSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    if let Err(err) = run(env::args().skip(1).collect()) {
        eprintln!("mara-ship error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run(args: Vec<String>) -> Result<(), String> {
    let Some((cmd, rest)) = args.split_first() else {
        print_help();
        return Ok(());
    };
    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        "new" => cmd_new(rest),
        "icon" => cmd_icon(rest),
        "resources" => cmd_resources(rest),
        "linux" => cmd_linux(rest),
        "windows-installer" => cmd_windows_installer(rest),
        "keygen" => cmd_keygen(rest),
        "sign" => cmd_sign(rest),
        "inspect-pe" => cmd_inspect_pe(rest),
        other => Err(format!("unknown command '{other}' (run `mara-ship help`)")),
    }
}

fn print_help() {
    println!(
        "\
mara-ship - package, embed resources, and sign Mara applications

Commands:
  new <name> [--dir <path>] [--mara-path <path> | --mara-git <url>] [--company <c>] [--description <d>] [--app-id <id>] [--scheme <s>]
  icon --input <svg|png> --out-ico <path> [--out-linux-dir <dir> --app-id <id>] [--out-window-png <path> --size 64]
  resources --config <mara-ship.toml> [--arch x86_64|aarch64] [--out-res <path>] [--out-coff <path>]
  linux --config <mara-ship.toml> --binary <path> --arch <x86_64|aarch64> --out-dir <dir>
  windows-installer --config <mara-ship.toml> --binary <path> --stub <path> --out <setup.exe> [--sign-cmd <cmd>]
  keygen --out <dir> [--force]
  sign --key <path> --app <id> --version <ver> --platform <p> --url <https://...> --file <artifact> [--notes <text>] --out <manifest.txt>
  inspect-pe <exe>"
    );
}

fn cmd_new(args: &[String]) -> Result<(), String> {
    let name = args
        .first()
        .filter(|a| !a.starts_with('-'))
        .ok_or("usage: mara-ship new <name> [options]")?
        .clone();
    let rest = &args[1..];
    let dir = opt_arg(rest, "--dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(mara_ship::config::slug(&name)));
    let opts = ScaffoldOptions {
        dir,
        mara_path: opt_arg(rest, "--mara-path"),
        mara_git: opt_arg(rest, "--mara-git"),
        company: opt_arg(rest, "--company").unwrap_or_else(|| name.clone()),
        description: opt_arg(rest, "--description")
            .unwrap_or_else(|| format!("{name} desktop app")),
        app_id: opt_arg(rest, "--app-id"),
        scheme: opt_arg(rest, "--scheme"),
        name,
    };
    create_project(&opts)?;
    println!("Created Mara app project in {}", opts.dir.display());
    Ok(())
}

fn cmd_icon(args: &[String]) -> Result<(), String> {
    let input = req_arg(args, "--input")?;
    let source = IconSource::load(Path::new(&input))?;
    if let Some(out_ico) = opt_arg(args, "--out-ico") {
        let (ico, _) = build_ico(&source, ICO_SIZES)?;
        write_bytes(Path::new(&out_ico), &ico)?;
        println!("Wrote {out_ico} ({} bytes)", ico.len());
    }
    if let Some(out_linux) = opt_arg(args, "--out-linux-dir") {
        let app_id = req_arg(args, "--app-id")?;
        let files = write_linux_icons(&source, Path::new(&out_linux), &app_id)?;
        println!("Wrote {} Linux icon files under {out_linux}", files.len());
    }
    if let Some(out_png) = opt_arg(args, "--out-window-png") {
        let size = opt_arg(args, "--size")
            .map(|s| s.parse::<u32>().map_err(|_| "invalid --size"))
            .transpose()?
            .unwrap_or(64);
        let png = source.render_png(size)?;
        write_bytes(Path::new(&out_png), &png)?;
        println!("Wrote {out_png} ({} bytes)", png.len());
    }
    Ok(())
}

fn cmd_resources(args: &[String]) -> Result<(), String> {
    let cfg = ShipConfig::load(Path::new(&req_arg(args, "--config")?))?;
    let arch_str = opt_arg(args, "--arch").unwrap_or_else(|| "x86_64".into());
    let arch = CoffArch::from_cargo_arch(&arch_str)?;
    let source = IconSource::load(&cfg.icon)?;
    let (_ico, frames) = build_ico(&source, ICO_SIZES)?;
    let exe = format!("{}.exe", cfg.binary);
    let set = ResourceSet::for_app(
        &cfg.app_id,
        &cfg.version,
        &cfg.company,
        &cfg.description,
        &cfg.name,
        &exe,
        &frames,
    );
    if let Some(out_res) = opt_arg(args, "--out-res") {
        let bytes = set.encode_res();
        write_bytes(Path::new(&out_res), &bytes)?;
        println!("Wrote {out_res} ({} bytes)", bytes.len());
    }
    if let Some(out_coff) = opt_arg(args, "--out-coff") {
        let bytes = set.encode_coff(arch);
        write_bytes(Path::new(&out_coff), &bytes)?;
        println!("Wrote {out_coff} ({} bytes)", bytes.len());
    }
    Ok(())
}

fn cmd_linux(args: &[String]) -> Result<(), String> {
    let cfg = ShipConfig::load(Path::new(&req_arg(args, "--config")?))?;
    let bin_path = PathBuf::from(req_arg(args, "--binary")?);
    let arch = opt_arg(args, "--arch").unwrap_or_else(|| env::consts::ARCH.into());
    let out_dir = PathBuf::from(req_arg(args, "--out-dir")?);
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    let bin = fs::read(&bin_path).map_err(|e| format!("read {}: {e}", bin_path.display()))?;
    let icon = IconSource::load(&cfg.icon)?;

    let tar_gz = build_tar_gz(&cfg, &bin, &icon, &arch)?;
    let tar_path = out_dir.join(format!(
        "{}-{}-linux-{arch}.tar.gz",
        cfg.binary, cfg.version
    ));
    write_bytes(&tar_path, &tar_gz)?;

    let deb = build_deb(&cfg, &bin, &icon, &arch)?;
    let deb_arch = mara_ship::linux::deb_arch(&arch);
    let deb_path = out_dir.join(format!("{}_{}_{deb_arch}.deb", cfg.binary, cfg.version));
    write_bytes(&deb_path, &deb)?;

    let desktop_path = out_dir.join(format!("{}.desktop", cfg.app_id));
    write_bytes(
        &desktop_path,
        build_desktop_entry(&cfg, &format!("/usr/bin/{}", cfg.binary)).as_bytes(),
    )?;
    let meta_path = out_dir.join(format!("{}.metainfo.xml", cfg.app_id));
    write_bytes(&meta_path, build_appstream_xml(&cfg).as_bytes())?;

    println!("Wrote {} ({} bytes)", tar_path.display(), tar_gz.len());
    println!("Wrote {} ({} bytes)", deb_path.display(), deb.len());
    Ok(())
}

fn cmd_windows_installer(args: &[String]) -> Result<(), String> {
    let cfg = ShipConfig::load(Path::new(&req_arg(args, "--config")?))?;
    let bin_path = PathBuf::from(req_arg(args, "--binary")?);
    let stub_path = PathBuf::from(req_arg(args, "--stub")?);
    let out_path = PathBuf::from(req_arg(args, "--out")?);
    let sign_cmd = opt_arg(args, "--sign-cmd").or_else(|| cfg.sign_command.clone());

    if let Some(cmd) = &sign_cmd {
        run_signing_command(cmd, &bin_path)?;
    }

    let bin_bytes = fs::read(&bin_path).map_err(|e| format!("read {}: {e}", bin_path.display()))?;
    let stub_bytes =
        fs::read(&stub_path).map_err(|e| format!("read {}: {e}", stub_path.display()))?;
    let meta = InstallerMeta::from_config(&cfg);
    let packed = pack_installer(&stub_bytes, &meta, &bin_bytes)?;
    write_bytes(&out_path, &packed)?;

    if let Some(cmd) = &sign_cmd {
        run_signing_command(cmd, &out_path)?;
    }
    println!("Wrote {} ({} bytes)", out_path.display(), packed.len());
    Ok(())
}

fn cmd_keygen(args: &[String]) -> Result<(), String> {
    let out = PathBuf::from(req_arg(args, "--out")?);
    let force = args.iter().any(|a| a == "--force");
    let (priv_path, pub_path, _) = keygen(&out, force)?;
    println!("Generated private key: {}", priv_path.display());
    println!("Generated public key:  {}", pub_path.display());
    println!(
        "WARNING: never commit {} to version control.",
        priv_path.display()
    );
    Ok(())
}

fn cmd_sign(args: &[String]) -> Result<(), String> {
    let seed = read_key32(Path::new(&req_arg(args, "--key")?))?;
    let app = req_arg(args, "--app")?;
    let version = req_arg(args, "--version")?;
    let platform = req_arg(args, "--platform")?;
    let url = req_arg(args, "--url")?;
    let file = PathBuf::from(req_arg(args, "--file")?);
    let notes = opt_arg(args, "--notes").unwrap_or_default();
    let out = PathBuf::from(req_arg(args, "--out")?);
    let signed = sign_manifest(&seed, &app, &version, &platform, &url, &file, &notes)?;
    write_bytes(&out, signed.as_bytes())?;
    println!("Wrote signed manifest {}", out.display());
    Ok(())
}

fn cmd_inspect_pe(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("usage: mara-ship inspect-pe <exe>")?;
    let pe = fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let resources = parse_pe_resources(&pe)?;
    println!("{path}: {} resource entries", resources.len());
    for r in &resources {
        match r.res_type {
            RT_ICON => println!("  RT_ICON id={} ({} bytes)", r.id, r.data.len()),
            RT_GROUP_ICON => println!("  RT_GROUP_ICON id={} ({} bytes)", r.id, r.data.len()),
            RT_VERSION => {
                let v = parse_version_info(&r.data)?;
                println!(
                    "  RT_VERSION id={} file={:?} product={:?} strings={:?}",
                    r.id, v.file_version, v.product_version, v.strings
                );
            }
            RT_MANIFEST => {
                let text = String::from_utf8_lossy(&r.data);
                let dpi_v2 = text.contains("PerMonitorV2");
                let long_path = text.contains("longPathAware");
                let utf8 = text.contains("UTF-8");
                println!(
                    "  RT_MANIFEST id={} ({} bytes) PerMonitorV2={dpi_v2} longPathAware={long_path} UTF-8={utf8}",
                    r.id,
                    r.data.len()
                );
            }
            other => println!("  type={other} id={} ({} bytes)", r.id, r.data.len()),
        }
    }
    Ok(())
}

fn opt_arg(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn req_arg(args: &[String], flag: &str) -> Result<String, String> {
    opt_arg(args, flag).ok_or_else(|| format!("missing required flag {flag}"))
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, bytes).map_err(|e| format!("failed to write {}: {e}", path.display()))
}
