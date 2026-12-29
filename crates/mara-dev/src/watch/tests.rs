use super::*;
use crate::testutil::TempDir;

const WAIT: Duration = Duration::from_secs(5);

fn names(batch: &[PathBuf], root: &Path) -> Vec<String> {
    batch
        .iter()
        .map(|p| {
            p.strip_prefix(root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

/// The behaviour both backends must share.
fn check(make: impl Fn(&Path) -> Watcher) {
    let dir = TempDir::new("watch");
    let root = dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("target/debug")).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join("target/CACHEDIR.TAG"), "tag").unwrap();
    std::fs::write(root.join("src/a.rs"), "one").unwrap();
    let mut watcher = make(root);

    // Nothing changed: nothing reported.
    assert!(
        watcher
            .wait(Some(Duration::from_millis(400)))
            .unwrap()
            .is_empty()
    );

    // Noise only: still nothing.
    std::fs::write(root.join("target/debug/x.rs"), "x").unwrap();
    std::fs::write(root.join(".git/index"), "x").unwrap();
    std::fs::write(root.join("src/.a.rs.swp"), "x").unwrap();
    std::fs::write(root.join("src/a.rs~"), "x").unwrap();
    std::fs::write(root.join("src/4913"), "x").unwrap();
    assert_eq!(
        names(
            &watcher.wait(Some(Duration::from_millis(600))).unwrap(),
            root
        ),
        Vec::<String>::new()
    );

    // A plain save.
    std::fs::write(root.join("src/a.rs"), "two two").unwrap();
    assert_eq!(
        names(&watcher.wait(Some(WAIT)).unwrap(), root),
        ["src/a.rs"]
    );

    // An atomic save, as most editors do it.
    std::fs::write(root.join("src/a.rs.tmp"), "three three three").unwrap();
    std::fs::rename(root.join("src/a.rs.tmp"), root.join("src/a.rs")).unwrap();
    assert!(names(&watcher.wait(Some(WAIT)).unwrap(), root).contains(&"src/a.rs".to_string()));

    // A file in a directory that did not exist yet.
    std::fs::create_dir_all(root.join("src/new/deeper")).unwrap();
    std::fs::write(root.join("src/new/deeper/b.rs"), "b").unwrap();
    let mut seen = Vec::new();
    let end = Instant::now() + WAIT;
    while !seen.contains(&"src/new/deeper/b.rs".to_string()) && Instant::now() < end {
        seen.extend(names(&watcher.wait(Some(WAIT)).unwrap(), root));
    }
    assert!(
        seen.contains(&"src/new/deeper/b.rs".to_string()),
        "{seen:?}"
    );

    // Several quick saves arrive as one batch.
    for i in 0..5 {
        std::fs::write(root.join("src/a.rs"), format!("burst {i}")).unwrap();
        std::fs::write(root.join("src/c.rs"), format!("burst {i}")).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    let batch = names(&watcher.wait(Some(WAIT)).unwrap(), root);
    assert_eq!(batch, ["src/a.rs", "src/c.rs"], "one debounced batch");

    // Deleting counts.
    std::fs::remove_file(root.join("src/c.rs")).unwrap();
    assert_eq!(
        names(&watcher.wait(Some(WAIT)).unwrap(), root),
        ["src/c.rs"]
    );
}

#[test]
fn native_events_report_saves_and_skip_noise() {
    check(|root| {
        let watcher = Watcher::new(&[root.to_path_buf()], &[]).unwrap();
        assert_eq!(
            watcher.is_polling(),
            !cfg!(any(target_os = "linux", windows))
        );
        watcher
    });
}

#[test]
fn polling_reports_saves_and_skip_noise() {
    check(|root| Watcher::polling(&[root.to_path_buf()], &[], Duration::from_millis(100)));
}

#[test]
fn temporary_names_are_recognised() {
    for name in [
        "x~",
        ".#main.rs",
        "#main.rs#",
        ".main.rs.swp",
        "4913",
        "a.tmp",
    ] {
        assert!(temporary_name(name), "{name}");
    }
    for name in ["main.rs", "Cargo.toml", "template.rs", "swap.rs", "49130"] {
        assert!(!temporary_name(name), "{name}");
    }
}

#[test]
fn a_source_module_called_target_is_watched() {
    let dir = TempDir::new("watch-target");
    let module = dir.path().join("src/target");
    std::fs::create_dir_all(&module).unwrap();
    assert!(!Filter::default().skips_dir(&module));
    std::fs::write(module.join("CACHEDIR.TAG"), "tag").unwrap();
    assert!(Filter::default().skips_dir(&module));
}
