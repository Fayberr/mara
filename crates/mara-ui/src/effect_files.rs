//! Effects whose WGSL is in a file of its own, read again when the file is saved. Only with the
//! `dev` feature; without it the text that was compiled in is used.

use super::Effect;
use mara_reactive::{Scope, Signal, SignalSender};
use mara_types::SharedStr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

/// How often files are looked at.
const PAUSE: Duration = Duration::from_millis(250);

#[derive(Default)]
struct Files {
    files: HashMap<PathBuf, File>,
    /// One per UI thread, told after every change.
    threads: Vec<SignalSender<u64>>,
    watching: bool,
}

struct File {
    text: SharedStr,
    saved: Option<SystemTime>,
}

static FILES: LazyLock<Mutex<Files>> = LazyLock::new(Mutex::default);

fn files() -> MutexGuard<'static, Files> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    /// Counts changes, so that what uses an effect from a file runs again.
    static CHANGES: Signal<u64> = {
        let changes = Scope::new_root().signal(0);
        files().threads.push(changes.sender());
        changes
    };
}

/// Finds `path`, given from the source file `beside`, which cargo names from the workspace:
/// the manifest directory or one above it.
fn find(manifest: &str, beside: &str, path: &str) -> Option<PathBuf> {
    let folder = Path::new(beside).parent()?;
    let mut bases = Path::new(manifest).ancestors();
    bases.find_map(|base| base.join(folder).join(path).canonicalize().ok())
}

fn saved(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Effect {
    /// Ties an effect to the file its source is from.
    pub(crate) fn follow(mut self, manifest: &str, beside: &str, path: &str) -> Self {
        let Some(path) = find(manifest, beside, path) else {
            return self;
        };
        let mut files = files();
        files.files.entry(path.clone()).or_insert_with(|| File {
            text: self.body.source.clone(),
            saved: saved(&path),
        });
        if !std::mem::replace(&mut files.watching, true) {
            // Without the thread the effect stays as it was built.
            let _ = std::thread::Builder::new()
                .name("mara-effect-files".into())
                .spawn(|| {
                    loop {
                        std::thread::sleep(PAUSE);
                        reload();
                    }
                });
        }
        drop(files);
        self = self.change(|body| body.file = Some(path.into()));
        self
    }

    /// The effect as its file is now. Read in a closure, it runs again when that changes.
    pub(crate) fn current(self) -> Self {
        let Some(path) = &self.body.file else {
            return self;
        };
        CHANGES.with(|changes| changes.get());
        let text = files().files.get(&**path).map(|file| file.text.clone());
        match text {
            Some(text) if text != self.body.source => self.change(|body| body.source = text),
            _ => self,
        }
    }

    pub(crate) fn is_followed(&self) -> bool {
        self.body.file.is_some()
    }
}

/// Reads files that were saved since the last time.
fn reload() {
    let mut files = files();
    let mut changed = false;
    for (path, file) in &mut files.files {
        let now = saved(path);
        // A file that is being replaced is not there for a moment.
        if now.is_none() || now == file.saved {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(path) {
            file.saved = now;
            if *file.text != *text {
                file.text = text.into();
                changed = true;
            }
        }
    }
    if changed {
        files.threads.retain(|changes| changes.update(|n| *n += 1));
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;
    use crate::{Effect, Ui, UiConfig};
    use mara_scene::host::WindowContent;
    use mara_scene::{Op, Scene};
    use std::time::{Duration, Instant};

    fn sources(scene: &Scene) -> Vec<String> {
        let wgsl = |op: &Op| match op {
            Op::Shader(op) => op.effect.wgsl.lines().next().map(str::to_owned),
            _ => None,
        };
        scene.ops().iter().filter_map(wgsl).collect()
    }

    #[test]
    fn a_saved_file_changes_the_effect_while_it_runs() {
        let folder = std::env::temp_dir().join(format!("mara-effect-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("src")).unwrap();
        let file = folder.join("src/light.wgsl");
        std::fs::write(&file, "// one").unwrap();
        let effect = Effect::from_file(
            "// one",
            folder.to_str().unwrap(),
            "src/main.rs",
            "light.wgsl",
        );
        let view = {
            let effect = effect.clone();
            move |_| {
                row()
                    .child(row().size(20.0).bg_effect(effect.clone()))
                    .child(row().size(20.0).bg_effect_rx(move || effect.clone()))
            }
        };
        let mut ui = Ui::new(view, UiConfig::default());
        assert_eq!(sources(ui.frame(Instant::now()).scene), ["// one"; 2]);
        std::fs::write(&file, "// two").unwrap();
        // The time of the file may be as coarse as a few milliseconds.
        let end = Instant::now() + Duration::from_secs(10);
        while sources(ui.frame(Instant::now()).scene) != ["// two"; 2] {
            assert!(Instant::now() < end, "the saved file was not read");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
