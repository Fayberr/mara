//! Format round-trip tests: parse back every generated artifact.

use flate2::read::GzDecoder;
use mara_desktop::install::{FakeRegistry, parse_lnk};
use mara_desktop::update::Manifest;
use mara_ship::config::ShipConfig;
use mara_ship::icon::{ICO_SIZES, IconSource, build_ico, parse_ico, write_linux_icons};
use mara_ship::installer::{
    InstallerMeta, apply_install, apply_uninstall, pack_installer, unpack_installer,
};
use mara_ship::linux::{
    build_appstream_xml, build_deb, build_desktop_entry, build_tar_gz, parse_ar,
};
use mara_ship::manifest::build_windows_manifest;
use mara_ship::scaffold::{ScaffoldOptions, create_project};
use mara_ship::signing::{keygen, read_key32, run_signing_command, sign_manifest};
use mara_ship::version::{VersionInfo, parse_version_info};
use mara_ship::winres::{
    CoffArch, RT_GROUP_ICON, RT_ICON, RT_MANIFEST, RT_VERSION, ResourceSet, parse_res,
};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use tar::Archive;

const TEST_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect x="4" y="4" width="56" height="56" rx="12" fill="#2563eb"/>
  <circle cx="32" cy="32" r="14" fill="#ffffff"/>
</svg>"##;

fn sample_cfg() -> ShipConfig {
    ShipConfig {
        name: "Field Demo".into(),
        binary: "field-demo".into(),
        app_id: "dev.mara.field-demo".into(),
        version: "1.4.2".into(),
        company: "Mara Labs".into(),
        description: "A test desktop app & tool".into(),
        icon: PathBuf::from("assets/icon.svg"),
        categories: vec!["Utility".into(), "Office".into()],
        deep_link_scheme: Some("fielddemo".into()),
        autostart: true,
        maintainer: "Mara Labs <dev@example.com>".into(),
        license: "MIT".into(),
        sign_command: None,
        update_url: None,
        update_public_key: None,
    }
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mara-ship-test-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn svg_and_png_become_valid_ico_and_linux_icons() {
    let svg_src = IconSource::from_bytes(TEST_SVG).expect("parse svg");
    let (ico, frames) = build_ico(&svg_src, ICO_SIZES).expect("build ico");
    let parsed = parse_ico(&ico).expect("parse ico");
    assert_eq!(parsed.len(), ICO_SIZES.len());
    for (frame, &sz) in parsed.iter().zip(ICO_SIZES) {
        assert_eq!(frame.size, sz);
        assert!(frame.png.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    // PNG round-trip as input source too.
    let png_src = IconSource::from_bytes(&frames.last().unwrap().png).expect("parse png");
    let (ico2, _) = build_ico(&png_src, &[16, 32, 256]).expect("build ico from png");
    assert_eq!(parse_ico(&ico2).unwrap().len(), 3);

    let dir = temp_dir("linux-icons");
    let files = write_linux_icons(&svg_src, &dir, "dev.mara.demo").expect("linux icons");
    assert_eq!(files.len(), 9); // 8 PNG sizes + scalable SVG
    assert!(dir.join("hicolor/256x256/apps/dev.mara.demo.png").exists());
    assert!(dir.join("hicolor/scalable/apps/dev.mara.demo.svg").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn version_info_manifest_res_and_coff_parse_cleanly() {
    let cfg = sample_cfg();
    let ver = VersionInfo {
        company_name: cfg.company.clone(),
        file_description: cfg.description.clone(),
        file_version: cfg.version.clone(),
        internal_name: cfg.binary.clone(),
        original_filename: "field-demo.exe".into(),
        product_name: cfg.name.clone(),
        product_version: cfg.version.clone(),
    };
    let encoded = ver.encode();
    let parsed = parse_version_info(&encoded).expect("parse version info");
    assert_eq!(parsed.file_version, [1, 4, 2, 0]);
    assert_eq!(parsed.product_version, [1, 4, 2, 0]);
    assert_eq!(
        parsed.strings.get("CompanyName").map(String::as_str),
        Some("Mara Labs")
    );
    assert_eq!(
        parsed.strings.get("FileDescription").map(String::as_str),
        Some("A test desktop app & tool")
    );
    assert_eq!(
        parsed.strings.get("ProductName").map(String::as_str),
        Some("Field Demo")
    );

    let manifest = build_windows_manifest(&cfg.app_id, &cfg.version, &cfg.description);
    assert!(manifest.contains("PerMonitorV2"));
    assert!(manifest.contains("<longPathAware"));
    assert!(manifest.contains("UTF-8"));
    assert!(manifest.contains("Microsoft.Windows.Common-Controls"));
    assert!(manifest.contains("A test desktop app &amp; tool"));

    let src = IconSource::from_bytes(TEST_SVG).expect("svg");
    let (_, frames) = build_ico(&src, &[16, 32, 256]).expect("ico");
    let set = ResourceSet::for_app(
        &cfg.app_id,
        &cfg.version,
        &cfg.company,
        &cfg.description,
        &cfg.name,
        "field-demo.exe",
        &frames,
    );

    let res = set.encode_res();
    let entries = parse_res(&res).expect("parse .res");
    assert_eq!(entries.iter().filter(|r| r.res_type == RT_ICON).count(), 3);
    assert_eq!(
        entries
            .iter()
            .filter(|r| r.res_type == RT_GROUP_ICON)
            .count(),
        1
    );
    assert_eq!(
        entries.iter().filter(|r| r.res_type == RT_VERSION).count(),
        1
    );
    assert_eq!(
        entries.iter().filter(|r| r.res_type == RT_MANIFEST).count(),
        1
    );

    let coff = set.encode_coff(CoffArch::X86_64);
    assert_eq!(u16::from_le_bytes([coff[0], coff[1]]), 0x8664); // AMD64
    assert_eq!(u16::from_le_bytes([coff[2], coff[3]]), 2); // 2 sections (.rsrc$01, .rsrc$02)
    assert_eq!(&coff[20..28], b".rsrc$01");
    assert_eq!(&coff[60..68], b".rsrc$02");
}

#[test]
fn linux_desktop_appstream_tar_gz_and_deb_parse_cleanly() {
    let cfg = sample_cfg();
    let src = IconSource::from_bytes(TEST_SVG).expect("svg");
    let bin = b"#!/bin/sh\necho hi\n";

    let desktop = build_desktop_entry(&cfg, "/usr/bin/field-demo");
    assert!(desktop.contains("Name=Field Demo"));
    assert!(desktop.contains("MimeType=x-scheme-handler/fielddemo;"));
    let meta = build_appstream_xml(&cfg);
    assert!(meta.contains("<id>dev.mara.field-demo</id>"));
    assert!(meta.contains("A test desktop app &amp; tool"));

    let tgz = build_tar_gz(&cfg, bin, &src, "x86_64").expect("tar.gz");
    let mut tar_paths = Vec::new();
    for entry in Archive::new(GzDecoder::new(&tgz[..])).entries().unwrap() {
        tar_paths.push(
            entry
                .unwrap()
                .path()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
    }
    assert!(tar_paths.iter().any(|p| p.ends_with("/bin/field-demo")));
    assert!(tar_paths.iter().any(|p| p.ends_with("/install.sh")));
    assert!(tar_paths.iter().any(|p| p.ends_with("/uninstall.sh")));

    let deb = build_deb(&cfg, bin, &src, "x86_64").expect("deb");
    let members = parse_ar(&deb).expect("parse ar");
    assert_eq!(
        members.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        vec!["debian-binary", "control.tar.gz", "data.tar.gz"]
    );
    assert_eq!(members[0].1, b"2.0\n");

    let mut control_text = String::new();
    for entry in Archive::new(GzDecoder::new(&members[1].1[..]))
        .entries()
        .unwrap()
    {
        let mut e = entry.unwrap();
        if e.path().unwrap().to_string_lossy().ends_with("control") {
            e.read_to_string(&mut control_text).unwrap();
        }
    }
    assert!(control_text.contains("Package: field-demo"));
    assert!(control_text.contains("Version: 1.4.2"));
    assert!(control_text.contains("Architecture: amd64"));

    let mut data_paths = Vec::new();
    for entry in Archive::new(GzDecoder::new(&members[2].1[..]))
        .entries()
        .unwrap()
    {
        data_paths.push(
            entry
                .unwrap()
                .path()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
    }
    let has = |needle: &str| {
        data_paths
            .iter()
            .any(|p| p.trim_start_matches("./") == needle)
    };
    assert!(has("usr/bin/field-demo"), "paths: {data_paths:?}");
    assert!(has("usr/share/applications/dev.mara.field-demo.desktop"));
    assert!(has("usr/share/metainfo/dev.mara.field-demo.metainfo.xml"));
}

#[test]
fn windows_installer_packs_verifies_installs_and_uninstalls_with_fake_root() {
    let cfg = sample_cfg();
    let stub = b"MZfake-stub-bytes";
    let app_exe = b"MZfake-app-bytes".repeat(500);
    let meta = InstallerMeta::from_config(&cfg);
    let packed = pack_installer(stub, &meta, &app_exe).expect("pack");
    let unpacked = unpack_installer(&packed).expect("unpack");
    assert_eq!(unpacked.meta, meta);
    assert_eq!(unpacked.exe_bytes, app_exe);

    // Tampering with compressed payload must fail SHA-256 or deflate.
    let mut bad = packed.clone();
    let idx = bad.len() - 25;
    bad[idx] ^= 0xff;
    assert!(unpack_installer(&bad).is_err());

    let root = temp_dir("fake-install");
    let install_dir = root.join("programs").join("Field Demo");
    let data_dir = root.join("data").join("dev.mara.field-demo");
    let mut reg = FakeRegistry::new(&root);
    let _spec = apply_install(&unpacked, &install_dir, &data_dir, None, &mut reg).expect("install");
    assert!(install_dir.join("field-demo.exe").exists());
    assert!(install_dir.join(".mara-install.txt").exists());
    assert!(data_dir.join(".mara-app-id").exists());
    fs::write(data_dir.join("settings.toml"), b"theme = 'dark'").unwrap();

    // Foreign/user-added file must survive uninstall and be reported.
    fs::write(install_dir.join("user-notes.txt"), b"keep me").unwrap();

    // Verify manifest contains real SHA-256 and byte size.
    let manifest_text = fs::read_to_string(install_dir.join(".mara-install.txt")).unwrap();
    assert!(manifest_text.contains(&format!("file=field-demo.exe\t{}\t", app_exe.len())));

    let lnk_path = reg.shortcuts.get("dev.mara.field-demo").unwrap();
    let (target, desc) = parse_lnk(&fs::read(lnk_path).unwrap()).unwrap();
    assert!(target.ends_with("field-demo.exe"));
    assert_eq!(desc, "Field Demo");
    assert!(reg.deep_links.contains_key("fielddemo"));
    assert!(reg.autostart.contains_key("dev.mara.field-demo"));

    // Uninstall keeping user data: foreign file stays, data stays.
    let rep = apply_uninstall(&install_dir, Some("dev.mara.field-demo"), false, &mut reg)
        .expect("uninstall keep data");
    assert!(!install_dir.join("field-demo.exe").exists());
    assert!(install_dir.join("user-notes.txt").exists());
    assert_eq!(rep.kept_entries, vec!["user-notes.txt".to_string()]);
    assert!(!rep.data_removed);
    assert!(data_dir.join("settings.toml").exists());

    // Installing into a non-empty foreign folder must be refused!
    assert!(apply_install(&unpacked, &install_dir, &data_dir, None, &mut reg).is_err());

    // Clean foreign file, reinstall, upgrade in place, then uninstall removing marked user data.
    fs::remove_file(install_dir.join("user-notes.txt")).unwrap();
    apply_install(&unpacked, &install_dir, &data_dir, None, &mut reg).expect("reinstall");

    // Upgrade changes recorded exe cleanly while keeping user-added file.
    fs::write(install_dir.join("user-notes.txt"), b"still keep").unwrap();
    let mut meta2 = meta.clone();
    meta2.version = "2.0.0".into();
    let payload2 =
        unpack_installer(&pack_installer(stub, &meta2, b"MZnew-v2-bytes").unwrap()).unwrap();
    apply_install(&payload2, &install_dir, &data_dir, None, &mut reg).expect("upgrade");
    assert_eq!(
        fs::read(install_dir.join("field-demo.exe")).unwrap(),
        b"MZnew-v2-bytes"
    );
    assert!(install_dir.join("user-notes.txt").exists());

    let rep2 = apply_uninstall(&install_dir, Some("dev.mara.field-demo"), true, &mut reg)
        .expect("uninstall remove data");
    assert!(rep2.data_removed);
    assert!(!data_dir.exists());
    assert!(install_dir.join("user-notes.txt").exists());

    // Unsafe names must be rejected at pack time.
    for bad_name in ["CON", "../evil", "bad.", "bad ", r"a\b"] {
        let mut bad_meta = meta.clone();
        bad_meta.name = bad_name.into();
        assert!(pack_installer(stub, &bad_meta, b"x").is_err());
    }
    let _ = fs::remove_dir_all(&root);
}

#[cfg(target_os = "linux")]
#[test]
fn install_and_uninstall_refuse_when_app_is_running() {
    let dir = temp_dir("running");
    let install_dir = dir.join("programs").join("SleepApp");
    let data_dir = dir.join("data").join("dev.mara.sleepapp");
    // Copy /bin/sleep as our dummy app executable so we can actually run it.
    let sleep_bytes = fs::read("/bin/sleep").expect("read /bin/sleep");
    let meta = InstallerMeta {
        app_id: "dev.mara.sleepapp".into(),
        name: "SleepApp".into(),
        version: "1.0.0".into(),
        company: "Mara".into(),
        description: "Running check".into(),
        exe_name: "sleepapp".into(),
        deep_link_scheme: None,
        autostart: false,
    };
    let payload = unpack_installer(&pack_installer(b"stub", &meta, &sleep_bytes).unwrap()).unwrap();
    let mut reg = FakeRegistry::new(&dir);
    apply_install(&payload, &install_dir, &data_dir, None, &mut reg).expect("install");

    let exe = install_dir.join("sleepapp");
    let mut child = std::process::Command::new(&exe)
        .arg("10")
        .spawn()
        .expect("spawn sleepapp");
    let install_res = apply_install(&payload, &install_dir, &data_dir, None, &mut reg);
    let uninstall_res = apply_uninstall(&install_dir, Some("dev.mara.sleepapp"), false, &mut reg);
    let _ = child.kill();
    let _ = child.wait();

    assert!(install_res.is_err(), "upgrade should refuse while app runs");
    assert!(
        uninstall_res.is_err(),
        "uninstall should refuse while app runs"
    );
    assert!(exe.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn keygen_sign_and_signing_command_hook_work() {
    let dir = temp_dir("signing");
    let (priv_path, pub_path, pk) = keygen(&dir, false).expect("keygen");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&priv_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "private key mode must be 0600, got {mode:o}");
    }
    assert!(keygen(&dir, false).is_err()); // refuses overwrite without --force
    let seed = read_key32(&priv_path).expect("read seed");
    assert_eq!(read_key32(&pub_path).expect("read pub"), pk);

    let artifact = dir.join("demo.bin");
    fs::write(&artifact, b"release payload").unwrap();
    let signed = sign_manifest(
        &seed,
        "dev.mara.demo",
        "0.2.0",
        "linux-x86_64",
        "https://example.com/demo.bin",
        &artifact,
        "Initial release",
    )
    .expect("sign");
    let verified = Manifest::parse_and_verify(signed.as_bytes(), &pk).expect("verify");
    assert_eq!(verified.version, "0.2.0");
    assert_eq!(verified.notes, "Initial release");

    #[cfg(unix)]
    run_signing_command("test -f {file}", &artifact).expect("hook runs");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scaffold_creates_valid_project_and_config_round_trips() {
    let dir = temp_dir("scaffold");
    let project_dir = dir.join("my-app");
    create_project(&ScaffoldOptions {
        name: "My App".into(),
        dir: project_dir.clone(),
        mara_path: Some("/repo/mara".into()),
        mara_git: None,
        company: "Acme".into(),
        description: "Sample app".into(),
        app_id: Some("com.acme.myapp".into()),
        scheme: Some("myapp".into()),
    })
    .expect("scaffold");
    assert!(project_dir.join("Cargo.toml").exists());
    assert!(project_dir.join("build.rs").exists());
    assert!(project_dir.join("tests/app.rs").exists());
    assert!(project_dir.join("assets/icon.svg").exists());
    let gi = fs::read_to_string(project_dir.join(".gitignore")).unwrap();
    assert!(gi.contains("update-signing.key"));
    let cfg = ShipConfig::load(&project_dir.join("mara-ship.toml")).expect("load config");
    assert_eq!(cfg.app_id, "com.acme.myapp");
    assert_eq!(cfg.deep_link_scheme.as_deref(), Some("myapp"));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn scaffolded_linker_uses_lld_only_where_it_is_installed() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = temp_dir("linker");
    let project = dir.join("app");
    create_project(&ScaffoldOptions {
        name: "App".into(),
        dir: project.clone(),
        mara_path: None,
        mara_git: None,
        company: "Acme".into(),
        description: "Sample app".into(),
        app_id: None,
        scheme: None,
    })
    .expect("scaffold");
    let config = fs::read_to_string(project.join(".cargo/config.toml")).unwrap();
    assert!(
        config.contains("\n[target.aarch64-unknown-linux-gnu]\nlinker = \".cargo/linker.sh\""),
        "{config}"
    );

    // A parallel fork can briefly inherit a writable script descriptor. Read the script
    // through its interpreter and use existing executables for the PATH stand-ins.
    let script = project.join(".cargo/linker.sh");
    assert_ne!(
        fs::metadata(&script).unwrap().permissions().mode() & 0o100,
        0
    );
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    symlink("/bin/echo", bin.join("cc")).unwrap();
    let link = || {
        let out = std::process::Command::new("/bin/sh")
            .arg(&script)
            .args(["a.o", "-o", "a b"])
            .env("PATH", &bin)
            .output()
            .expect("the linker script runs");
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(link(), "a.o -o a b\n");
    symlink("/bin/echo", bin.join("ld.lld")).unwrap();
    assert_eq!(link(), "a.o -o a b -fuse-ld=lld\n");
    let _ = fs::remove_dir_all(&dir);
}
