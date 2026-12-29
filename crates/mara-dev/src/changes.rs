//! Classifying changed source files into ignored, tweak-only, or rebuild.

use mara_dev::tweak;
use mara_dev::watch::Filter;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ChangeKind {
    Ignore,
    TweakOnly,
    Rebuild,
}

/// Cached content and tweak-blanked content for detecting tweak-only edits.
pub(crate) struct FileCache {
    raw: HashMap<PathBuf, String>,
    masks: HashMap<PathBuf, String>,
}

impl FileCache {
    pub(crate) fn new(roots: &[PathBuf], skip: &[PathBuf]) -> Self {
        let mut cache = FileCache {
            raw: HashMap::new(),
            masks: HashMap::new(),
        };
        let filter = Filter {
            skip: skip.to_vec(),
        };
        for root in roots {
            cache.scan(root, &filter);
        }
        cache
    }

    fn scan(&mut self, dir: &Path, filter: &Filter) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if !filter.skips_dir(&path) {
                    self.scan(&path, filter);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                self.masks.insert(path.clone(), tweak::mask(&text));
                self.raw.insert(path, text);
            }
        }
    }

    pub(crate) fn classify(&mut self, paths: &[PathBuf], explicit_dirs: &[PathBuf]) -> ChangeKind {
        let relevant: Vec<&PathBuf> = paths
            .iter()
            .filter(|p| is_relevant(p, explicit_dirs))
            .collect();
        if relevant.is_empty() {
            return ChangeKind::Ignore;
        }

        let mut changed_any = false;
        let mut tweak_only = true;
        for path in relevant {
            let is_rs = path.extension().and_then(|e| e.to_str()) == Some("rs");
            if !is_rs {
                changed_any = true;
                tweak_only = false;
                continue;
            }
            let Ok(new_text) = std::fs::read_to_string(path) else {
                self.raw.remove(path);
                self.masks.remove(path);
                changed_any = true;
                tweak_only = false;
                continue;
            };
            if self.raw.get(path).is_some_and(|old| old == &new_text) {
                continue;
            }
            changed_any = true;
            let new_mask = tweak::mask(&new_text);
            let same_mask = self
                .masks
                .get(path)
                .is_some_and(|old_mask| old_mask == &new_mask);
            self.raw.insert(path.clone(), new_text);
            self.masks.insert(path.clone(), new_mask);
            if !same_mask {
                tweak_only = false;
            }
        }

        if !changed_any {
            ChangeKind::Ignore
        } else if tweak_only {
            ChangeKind::TweakOnly
        } else {
            ChangeKind::Rebuild
        }
    }
}

fn is_relevant(path: &Path, explicit_dirs: &[PathBuf]) -> bool {
    if explicit_dirs.iter().any(|dir| path.starts_with(dir)) {
        return true;
    }
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        if matches!(ext, "rs" | "wgsl") {
            return true;
        }
        if ext == "toml" {
            return path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml");
        }
    }
    // Cargo updates `Cargo.lock` itself during builds; real dependency edits
    // already touch `Cargo.toml`.
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::{BuildHasher, RandomState};
    use std::time::Instant;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let tag = RandomState::new().hash_one(Instant::now());
            let dir = std::env::temp_dir().join(format!(
                "mara-dev-chg-{label}-{}-{tag:x}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TestDir(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn classifies_tweak_only_vs_rebuild_vs_ignore() {
        let dir = TestDir::new("classify");
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        let view = root.join("src/view.rs");
        let readme = root.join("README.md");
        std::fs::write(&view, "let x = tweak!(12.0);").unwrap();
        std::fs::write(&readme, "hello").unwrap();

        let mut cache = FileCache::new(&[root.to_path_buf()], &[]);
        assert_eq!(
            cache.classify(std::slice::from_ref(&readme), &[]),
            ChangeKind::Ignore
        );
        assert_eq!(
            cache.classify(std::slice::from_ref(&view), &[]),
            ChangeKind::Ignore
        );

        std::fs::write(&view, "let x = tweak!(24.5);").unwrap();
        assert_eq!(
            cache.classify(std::slice::from_ref(&view), &[]),
            ChangeKind::TweakOnly
        );

        std::fs::write(&view, "let x = tweak!(24.5); let y = 1;").unwrap();
        assert_eq!(
            cache.classify(std::slice::from_ref(&view), &[]),
            ChangeKind::Rebuild
        );

        let cargo_toml = root.join("Cargo.toml");
        std::fs::write(&cargo_toml, "[package]").unwrap();
        assert_eq!(cache.classify(&[cargo_toml], &[]), ChangeKind::Rebuild);

        let cargo_lock = root.join("Cargo.lock");
        std::fs::write(&cargo_lock, "version = 4").unwrap();
        assert_eq!(cache.classify(&[cargo_lock], &[]), ChangeKind::Ignore);
    }
}
