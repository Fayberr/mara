//! End-to-end and attacker-case tests for `mara_desktop::update`.

use ed25519_dalek::SigningKey;
use mara_desktop::update::{
    DownloadSummary, HttpClient, LaunchStatus, Manifest, ManifestFile, StagedUpdate, UpdateConfig,
    Updater, Version, begin_launch, current_platform, mark_first_frame,
    resolve_archive_destination, resolve_redirect_url, validate_relative_path,
};
use mara_desktop::{DesktopError, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn public_key(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

struct MinimalHttp;

impl HttpClient for MinimalHttp {
    fn get(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>> {
        let (addr, path) = parse_http(url)?;
        let mut stream = std::net::TcpStream::connect(&addr)?;
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
        )?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw)?;
        let (_, body) = split_http(&raw)?;
        if body.len() as u64 > max_bytes {
            return Err(DesktopError::Protocol("body too large".into()));
        }
        Ok(body.to_vec())
    }

    fn download_to(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<DownloadSummary> {
        let (addr, path) = parse_http(url)?;
        let mut stream = std::net::TcpStream::connect(&addr)?;
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
        )?;
        let mut reader = BufReader::new(stream);
        let mut content_length = None;
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line)?;
            if n == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':')
                && k.trim().eq_ignore_ascii_case("content-length")
            {
                content_length = v.trim().parse::<u64>().ok();
            }
        }
        let mut file = File::create(dest)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 4096];
        let mut bytes = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(DesktopError::Os("cancelled".into()));
            }
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if bytes > max_bytes {
                return Err(DesktopError::Protocol("download exceeds size limit".into()));
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            on_progress(bytes, content_length);
        }
        file.sync_all()?;
        Ok(DownloadSummary {
            bytes,
            sha256: hasher.finalize().into(),
        })
    }
}

fn parse_http(url: &str) -> Result<(String, String)> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| DesktopError::InvalidInput("expected http://".into()))?;
    match rest.split_once('/') {
        Some((host, path)) => Ok((host.to_string(), format!("/{path}"))),
        None => Ok((rest.to_string(), "/".to_string())),
    }
}

fn split_http(raw: &[u8]) -> Result<(&[u8], &[u8])> {
    raw.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (&raw[..i], &raw[i + 4..]))
        .ok_or_else(|| DesktopError::Protocol("malformed HTTP response".into()))
}

fn start_server(
    routes: HashMap<String, (Vec<u8>, Option<usize>)>,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test server");
    let addr = listener.local_addr().expect("local addr").to_string();
    let base = format!("http://{addr}");
    let handle = thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
            let mut first = String::new();
            if reader.read_line(&mut first).is_err() {
                continue;
            }
            let mut hdr = String::new();
            loop {
                hdr.clear();
                match reader.read_line(&mut hdr) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if hdr == "\r\n" || hdr == "\n" => break,
                    Ok(_) => {}
                }
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/");
            if path == "/__stop" {
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Write);
                break;
            }
            if let Some((body, advertised_len)) = routes.get(path) {
                let len = advertised_len.unwrap_or(body.len());
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(body);
            } else {
                let _ = write!(
                    stream,
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }
    });
    (base, handle)
}

fn stop_server(base: &str, handle: thread::JoinHandle<()>) {
    let _ = MinimalHttp.get(&format!("{base}/__stop"), 16);
    let _ = handle.join();
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mara-update-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn full_update_flow_and_rollback_after_two_failed_launches() {
    let seed = [42u8; 32];
    let pk = public_key(&seed);
    let payload = b"new-binary-v0.2.0-bytes-with-payload".repeat(1200);
    let old_bin = b"old-binary-v0.1.0".to_vec();

    let dir = temp_dir("flow");
    let exe_path = dir.join("demo-app");
    fs::write(&exe_path, &old_bin).expect("write old binary");

    let mut routes = HashMap::new();
    routes.insert("/app-0.2.0".to_string(), (payload.clone(), None));
    routes.insert(
        "/truncated".to_string(),
        (payload[..payload.len() / 2].to_vec(), Some(payload.len())),
    );
    routes.insert("/oversized".to_string(), (vec![b'X'; 40_000], None));
    let (data_base, data_server) = start_server(routes);

    let base_manifest = Manifest {
        app: "demo".into(),
        version: "0.2.0".into(),
        platform: current_platform(),
        url: format!("{data_base}/app-0.2.0"),
        sha256: sha256(&payload),
        size: payload.len() as u64,
        files: Vec::new(),
        notes: "Bug fixes\nFaster startup".into(),
    };
    let signed = base_manifest.sign(&seed).into_bytes();

    let mut bad_sig = signed.clone();
    let idx = bad_sig.len() - 3;
    bad_sig[idx] = if bad_sig[idx] == b'a' { b'b' } else { b'a' };

    let trunc_manifest = Manifest {
        url: format!("{data_base}/truncated"),
        ..base_manifest.clone()
    };
    let mut wrong_hash = base_manifest.clone();
    wrong_hash.sha256[0] ^= 0xff;
    let oversized_manifest = Manifest {
        url: format!("{data_base}/oversized"),
        size: 40_000,
        sha256: sha256(&vec![b'X'; 40_000]),
        ..base_manifest.clone()
    };
    let downgrade_manifest = Manifest {
        version: "0.1.0".into(),
        ..base_manifest.clone()
    };
    let older_manifest = Manifest {
        version: "0.0.9".into(),
        ..base_manifest.clone()
    };
    let wrong_app_manifest = Manifest {
        app: "other-app".into(),
        ..base_manifest.clone()
    };
    let wrong_plat_manifest = Manifest {
        platform: "other-os-arch".into(),
        ..base_manifest.clone()
    };

    let mut m_routes = HashMap::new();
    m_routes.insert("/manifest".to_string(), (signed, None));
    m_routes.insert("/bad-manifest".to_string(), (bad_sig, None));
    m_routes.insert(
        "/trunc-manifest".to_string(),
        (trunc_manifest.sign(&seed).into_bytes(), None),
    );
    m_routes.insert(
        "/bad-hash-manifest".to_string(),
        (wrong_hash.sign(&seed).into_bytes(), None),
    );
    m_routes.insert(
        "/oversized-manifest".to_string(),
        (oversized_manifest.sign(&seed).into_bytes(), None),
    );
    m_routes.insert(
        "/same-manifest".to_string(),
        (downgrade_manifest.sign(&seed).into_bytes(), None),
    );
    m_routes.insert(
        "/older-manifest".to_string(),
        (older_manifest.sign(&seed).into_bytes(), None),
    );
    m_routes.insert(
        "/wrong-app".to_string(),
        (wrong_app_manifest.sign(&seed).into_bytes(), None),
    );
    m_routes.insert(
        "/wrong-plat".to_string(),
        (wrong_plat_manifest.sign(&seed).into_bytes(), None),
    );
    let (m_base, m_server) = start_server(m_routes);

    // 1. HTTPS enforcement rejects http:// when allow_http is false.
    let strict_cfg = UpdateConfig::new(
        "demo",
        Version::parse("0.1.0").unwrap(),
        format!("{m_base}/manifest"),
        pk,
        dir.join("state-strict"),
    );
    assert!(
        Updater::new(strict_cfg, Arc::new(MinimalHttp))
            .check()
            .is_err()
    );

    let mk_cfg = |url: String, state: &str| {
        let mut c = UpdateConfig::new(
            "demo",
            Version::parse("0.1.0").unwrap(),
            url,
            pk,
            dir.join(state),
        );
        c.allow_http = true;
        c
    };

    // 2. Broken signature rejected.
    assert!(
        Updater::new(
            mk_cfg(format!("{m_base}/bad-manifest"), "s-bad"),
            Arc::new(MinimalHttp)
        )
        .check()
        .is_err()
    );

    // 3. Downgrade / same signed version returns None from check() and is rejected by stage_swap().
    assert!(
        Updater::new(
            mk_cfg(format!("{m_base}/same-manifest"), "s-same"),
            Arc::new(MinimalHttp)
        )
        .check()
        .unwrap()
        .is_none()
    );
    assert!(
        Updater::new(
            mk_cfg(format!("{m_base}/older-manifest"), "s-old"),
            Arc::new(MinimalHttp)
        )
        .check()
        .unwrap()
        .is_none()
    );

    // 4. Wrong app or wrong platform refused.
    assert!(
        Updater::new(
            mk_cfg(format!("{m_base}/wrong-app"), "s-app"),
            Arc::new(MinimalHttp)
        )
        .check()
        .is_err()
    );
    assert!(
        Updater::new(
            mk_cfg(format!("{m_base}/wrong-plat"), "s-plat"),
            Arc::new(MinimalHttp)
        )
        .check()
        .is_err()
    );

    // 5. Cut-off download rejected and leaves no .part file.
    let trunc_cfg = mk_cfg(format!("{m_base}/trunc-manifest"), "s-trunc");
    let trunc_up = Updater::new(trunc_cfg.clone(), Arc::new(MinimalHttp));
    let trunc_info = trunc_up.check().expect("check trunc").expect("has update");
    assert!(trunc_up.download(&trunc_info).is_err());
    assert!(!trunc_cfg.state_dir.join("update-0.2.0.part").exists());

    // 6. Wrong SHA-256 rejected.
    let hash_cfg = mk_cfg(format!("{m_base}/bad-hash-manifest"), "s-hash");
    let hash_up = Updater::new(hash_cfg, Arc::new(MinimalHttp));
    let hash_info = hash_up.check().expect("check hash").expect("has update");
    assert!(hash_up.download(&hash_info).is_err());

    // 7. Size limit enforced during download (both manifest cap and lying server mid-stream).
    let mut cap_cfg = mk_cfg(format!("{m_base}/oversized-manifest"), "s-cap");
    cap_cfg.max_download_bytes = 10_000;
    assert!(
        Updater::new(cap_cfg, Arc::new(MinimalHttp))
            .check()
            .is_err()
    );

    let lying_manifest = Manifest {
        url: format!("{data_base}/oversized"),
        size: 100, // lies: server actually streams 40,000 bytes
        sha256: sha256(b"short"),
        ..base_manifest.clone()
    };
    let lie_dir = dir.join("s-lie");
    let lie_cfg = mk_cfg(format!("{m_base}/manifest"), "s-lie");
    let lie_up = Updater::new(lie_cfg, Arc::new(MinimalHttp));
    let lie_info = mara_desktop::update::UpdateInfo {
        version: Version::parse("0.2.0").unwrap(),
        manifest: lying_manifest,
    };
    let lie_err = lie_up.download(&lie_info).unwrap_err().to_string();
    assert!(
        lie_err.contains("size limit"),
        "expected size limit error mid-stream, got: {lie_err}"
    );
    assert!(!lie_dir.join("update-0.2.0.part").exists());

    // 8. Happy path: check -> background download -> swap -> rollback on 2 failures -> healthy!
    let cfg = mk_cfg(format!("{m_base}/manifest"), "state");
    let updater = Updater::new(cfg.clone(), Arc::new(MinimalHttp));
    let info = updater.check().expect("check").expect("update available");
    assert_eq!(info.manifest.notes, "Bug fixes\nFaster startup");

    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_bg = Arc::clone(&seen);
    let staged = updater
        .download_in_background(info, move |p| seen_bg.lock().unwrap().push(p.downloaded))
        .join()
        .expect("download ok");
    assert!(!seen.lock().unwrap().is_empty());

    // Attack: downgrade directly through stage_swap() must be refused.
    let forged_downgrade = StagedUpdate {
        path: staged.path.clone(),
        manifest: older_manifest,
    };
    assert!(updater.stage_swap(&exe_path, &forged_downgrade).is_err());
    assert_eq!(fs::read(&exe_path).unwrap(), old_bin);

    // Attack: tampered staged file leaves old binary untouched.
    let saved = fs::read(&staged.path).unwrap();
    let mut tampered = saved.clone();
    tampered[0] ^= 0xff;
    fs::write(&staged.path, &tampered).unwrap();
    assert!(updater.stage_swap(&exe_path, &staged).is_err());
    assert_eq!(fs::read(&exe_path).unwrap(), old_bin);
    fs::write(&staged.path, &saved).unwrap();

    // Attack: staged file outside private state_dir is refused.
    let outside = dir.join("evil-outside");
    fs::write(&outside, &saved).unwrap();
    let outside_staged = StagedUpdate {
        path: outside,
        manifest: staged.manifest.clone(),
    };
    assert!(updater.stage_swap(&exe_path, &outside_staged).is_err());
    assert_eq!(fs::read(&exe_path).unwrap(), old_bin);

    // Normal swap and double crash rollback.
    updater.stage_swap(&exe_path, &staged).expect("swap");
    assert_eq!(fs::read(&exe_path).unwrap(), payload);

    assert!(matches!(
        begin_launch(&cfg.state_dir, &exe_path).unwrap(),
        LaunchStatus::Pending { attempt: 1, .. }
    ));
    assert!(matches!(
        begin_launch(&cfg.state_dir, &exe_path).unwrap(),
        LaunchStatus::Pending { attempt: 2, .. }
    ));
    assert!(matches!(
        begin_launch(&cfg.state_dir, &exe_path).unwrap(),
        LaunchStatus::RolledBack { .. }
    ));
    assert_eq!(fs::read(&exe_path).unwrap(), old_bin);

    // Re-swap and reach first frame -> healthy.
    updater.stage_swap(&exe_path, &staged).expect("re-swap");
    assert!(matches!(
        begin_launch(&cfg.state_dir, &exe_path).unwrap(),
        LaunchStatus::Pending { attempt: 1, .. }
    ));
    mark_first_frame(&cfg.state_dir).unwrap();
    assert_eq!(
        begin_launch(&cfg.state_dir, &exe_path).unwrap(),
        LaunchStatus::Normal
    );
    assert_eq!(fs::read(&exe_path).unwrap(), payload);

    stop_server(&data_base, data_server);
    stop_server(&m_base, m_server);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn manifest_signature_covers_every_file_field_and_rejects_trailing_garbage() {
    let seed = [7u8; 32];
    let pk = public_key(&seed);
    let m = Manifest {
        app: "demo".into(),
        version: "1.0.0".into(),
        platform: "linux-x86_64".into(),
        url: "https://example.com/demo".into(),
        sha256: sha256(b"main"),
        size: 4,
        files: vec![ManifestFile {
            path: "assets/data.bin".into(),
            url: "https://example.com/data.bin".into(),
            sha256: sha256(b"data"),
            size: 4,
        }],
        notes: "multi-file".into(),
    };
    let signed = m.sign(&seed);
    let parsed = Manifest::parse_and_verify(signed.as_bytes(), &pk).expect("valid");
    assert_eq!(parsed.files.len(), 1);

    // Tampering with extra file URL, size, hash, or path breaks verify_strict.
    for (from, to) in [
        (
            "https://example.com/data.bin",
            "https://evil.example/data.bin",
        ),
        ("file.0.size=4", "file.0.size=5"),
        ("assets/data.bin", "assets/evil.bin"),
        ("version=1.0.0", "version=1.0.1"),
        ("platform=linux-x86_64", "platform=windows-x86_64"),
    ] {
        let tampered = signed.replace(from, to);
        assert_ne!(tampered, signed);
        assert!(Manifest::parse_and_verify(tampered.as_bytes(), &pk).is_err());
    }

    // Trailing content after signature is rejected.
    let trailing = format!("{signed}app=evil\n");
    assert!(Manifest::parse_and_verify(trailing.as_bytes(), &pk).is_err());
}

#[test]
fn redirects_must_stay_on_https() {
    assert_eq!(
        resolve_redirect_url("https://a.example/v1/m", "https://b.example/v2/m", false).unwrap(),
        "https://b.example/v2/m"
    );
    assert_eq!(
        resolve_redirect_url("https://a.example/v1/m", "/v2/m", false).unwrap(),
        "https://a.example/v2/m"
    );
    assert_eq!(
        resolve_redirect_url("https://a.example/v1/m", "//cdn.example/m", false).unwrap(),
        "https://cdn.example/m"
    );
    assert!(resolve_redirect_url("https://a.example/m", "http://b.example/m", false).is_err());
    assert!(resolve_redirect_url("https://a.example/m", "file:///etc/passwd", false).is_err());
}

#[test]
fn archive_paths_cannot_escape_target_dir() {
    assert!(validate_relative_path("bin/app").is_ok());
    assert!(validate_relative_path("../evil").is_err());
    assert!(validate_relative_path("a/../../evil").is_err());
    assert!(validate_relative_path("/etc/passwd").is_err());
    assert!(validate_relative_path(r"a\..\evil").is_err());
    assert!(validate_relative_path("bad\0name").is_err());

    #[cfg(unix)]
    {
        let dir = temp_dir("symlink");
        let target = dir.join("dest");
        let outside = dir.join("outside");
        fs::create_dir_all(&target).unwrap();
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, target.join("link")).unwrap();
        assert!(resolve_archive_destination(&target, "link/evil").is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(unix)]
#[test]
fn group_or_world_writable_state_dir_is_rejected() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = temp_dir("perms");
    let bad_state = dir.join("state");
    fs::create_dir_all(&bad_state).unwrap();
    fs::set_permissions(&bad_state, fs::Permissions::from_mode(0o777)).unwrap();
    let cfg = UpdateConfig::new(
        "demo",
        Version::parse("0.1.0").unwrap(),
        "https://example.com/m",
        [0u8; 32],
        &bad_state,
    );
    let fake_staged = StagedUpdate {
        path: bad_state.join("update-0.2.0"),
        manifest: Manifest {
            app: "demo".into(),
            version: "0.2.0".into(),
            platform: current_platform(),
            url: "https://example.com/bin".into(),
            sha256: [0u8; 32],
            size: 0,
            files: Vec::new(),
            notes: String::new(),
        },
    };
    let exe = dir.join("app");
    fs::write(&exe, b"old").unwrap();
    assert!(
        Updater::new(cfg, Arc::new(MinimalHttp))
            .stage_swap(&exe, &fake_staged)
            .is_err()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn version_ordering_handles_prereleases() {
    let a = Version::parse("0.2.0-alpha.1").unwrap();
    let b = Version::parse("0.2.0-beta.1").unwrap();
    let c = Version::parse("0.2.0").unwrap();
    let d = Version::parse("v1.0.0").unwrap();
    assert!(a < b && b < c && c < d);
}
