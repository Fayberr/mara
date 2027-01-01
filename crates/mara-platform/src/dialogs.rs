//! Native OS file open, save, and folder dialogs exposed as async futures usable with `cx.spawn`.
//!
//! - Windows: `IFileOpenDialog` / `IFileSaveDialog` on a dedicated STA thread (COM initialized per thread).
//! - Linux: child process fallback trying `zenity` first, then `kdialog` (no heavy D-Bus stack).

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// One file-type filter entry shown in a native open or save dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

impl FileFilter {
    /// Creates a named filter matching the given extensions (with or without leading dots).
    pub fn new(
        name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let extensions = extensions
            .into_iter()
            .map(|e| e.into().trim_start_matches('.').to_owned())
            .filter(|e| !e.is_empty())
            .collect();
        Self {
            name: name.into(),
            extensions,
        }
    }
}

/// Builder for native open/save/folder dialogs.
///
/// All terminal methods spawn a background thread (STA on Windows) and return a
/// [`Future`] suitable for `cx.spawn(...)`.
///
/// On Windows the dialog belongs to the window it was opened from: it opens centered over it, and
/// that window cannot be used until the dialog is closed. Open it from the window's own thread, as
/// handlers and `cx.spawn` do. On Linux the dialog is a window of another program.
///
/// ```no_run
/// use mara_platform::FileDialog;
/// let fut = FileDialog::new()
///     .title("Open notes")
///     .filter("Markdown", ["md", "txt"])
///     .pick_file();
/// # let _ = fut;
/// ```
#[derive(Clone, Debug, Default)]
pub struct FileDialog {
    title: Option<String>,
    directory: Option<PathBuf>,
    file_name: Option<String>,
    filters: Vec<FileFilter>,
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    PickFile,
    PickFiles,
    PickFolder,
    SaveFile,
}

impl FileDialog {
    /// Creates a new dialog builder with OS defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the dialog window title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Sets the initial directory shown when the dialog opens.
    pub fn directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.directory = Some(directory.into());
        self
    }

    /// Sets the default file name (primarily for save dialogs).
    pub fn file_name(mut self, file_name: impl Into<String>) -> Self {
        self.file_name = Some(file_name.into());
        self
    }

    /// Adds a file-type filter (extensions without leading dots are preferred).
    pub fn filter(
        mut self,
        name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.filters.push(FileFilter::new(name, extensions));
        self
    }

    /// Opens a single-file picker dialog. Returns `None` if cancelled or unavailable.
    pub fn pick_file(self) -> DialogFuture<Option<PathBuf>> {
        spawn_dialog(self, Mode::PickFile, |mut paths| paths.drain(..).next())
    }

    /// Opens a multi-file picker dialog. Returns an empty `Vec` if cancelled or unavailable.
    pub fn pick_files(self) -> DialogFuture<Vec<PathBuf>> {
        spawn_dialog(self, Mode::PickFiles, |paths| paths)
    }

    /// Opens a folder picker dialog. Returns `None` if cancelled or unavailable.
    pub fn pick_folder(self) -> DialogFuture<Option<PathBuf>> {
        spawn_dialog(self, Mode::PickFolder, |mut paths| paths.drain(..).next())
    }

    /// Opens a save-file dialog. Returns `None` if cancelled or unavailable.
    pub fn save_file(self) -> DialogFuture<Option<PathBuf>> {
        spawn_dialog(self, Mode::SaveFile, |mut paths| paths.drain(..).next())
    }
}

struct SharedState<T> {
    result: Option<T>,
    waker: Option<Waker>,
}

/// Future resolved when a dialog of the system closes, or a pick from the screen ends.
pub struct DialogFuture<T> {
    state: Arc<Mutex<SharedState<T>>>,
}

impl<T> std::fmt::Debug for DialogFuture<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DialogFuture").finish_non_exhaustive()
    }
}

impl<T> Future for DialogFuture<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Ok(mut guard) = self.state.lock() else {
            return Poll::Pending;
        };
        if let Some(value) = guard.result.take() {
            Poll::Ready(value)
        } else {
            guard.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

fn spawn_dialog<T, F>(dialog: FileDialog, mode: Mode, convert: F) -> DialogFuture<T>
where
    T: Default + Send + 'static,
    F: FnOnce(Vec<PathBuf>) -> T + Send + 'static,
{
    #[cfg(windows)]
    let owner = owner::current();
    DialogFuture::run("mara-file-dialog", move || {
        #[cfg(windows)]
        let paths = run_native_dialog(&dialog, mode, owner);
        #[cfg(not(windows))]
        let paths = run_native_dialog(&dialog, mode);
        convert(paths)
    })
}

impl<T: Default + Send + 'static> DialogFuture<T> {
    /// Runs `ask` on a thread of its own. Where there is none to be had, the answer is the one
    /// for a canceled dialog.
    pub(crate) fn run(name: &str, ask: impl FnOnce() -> T + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(SharedState {
            result: None,
            waker: None,
        }));
        let thread_state = state.clone();
        let started = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let value = ask();
                let waker = if let Ok(mut guard) = thread_state.lock() {
                    guard.result = Some(value);
                    guard.waker.take()
                } else {
                    None
                };
                if let Some(waker) = waker {
                    waker.wake();
                }
            });
        if started.is_err()
            && let Ok(mut guard) = state.lock()
        {
            guard.result = Some(T::default());
        }
        DialogFuture { state }
    }
}

/// The upper left corner of a dialog of that size in the middle of a window, but on the free part
/// of its screen. Both are given by their edges.
#[cfg(any(windows, test))]
fn middle(
    (width, height): (i32, i32),
    over: (i32, i32, i32, i32),
    free: (i32, i32, i32, i32),
) -> (i32, i32) {
    let along = |from: i32, to: i32, size: i32, first: i32, last: i32| {
        // The title bar is at the upper left, so that side wins where there is not enough room.
        (from + (to - from - size) / 2).min(last - size).max(first)
    };
    (
        along(over.0, over.2, width, free.0, free.2),
        along(over.1, over.3, height, free.1, free.3),
    )
}

#[cfg(windows)]
#[path = "dialog_owner_win32.rs"]
mod owner;

#[cfg(windows)]
fn run_native_dialog(dialog: &FileDialog, mode: Mode, owner: Option<owner::Owner>) -> Vec<PathBuf> {
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS,
        FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
        SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, HSTRING, PCWSTR};

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: matches our successful `CoInitializeEx` on this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    // SAFETY: STA apartment initialized exclusively on this dialog thread.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let _com = ComGuard(hr.is_ok());
    if hr.is_err() && hr != HRESULT(0x80010106u32 as i32) {
        // RPC_E_CHANGED_MODE means COM is already initialized differently on this thread.
        return Vec::new();
    }

    let apply_common = |dlg: &IFileDialog, is_folder: bool| {
        // SAFETY: `dlg` is a live COM file dialog created on this STA thread.
        unsafe {
            if let Ok(mut opts) = dlg.GetOptions() {
                opts |= FOS_FORCEFILESYSTEM;
                match mode {
                    Mode::PickFiles => opts |= FOS_ALLOWMULTISELECT,
                    Mode::PickFolder => opts |= FOS_PICKFOLDERS,
                    Mode::SaveFile => opts |= FOS_OVERWRITEPROMPT,
                    Mode::PickFile => {}
                }
                let _ = dlg.SetOptions(opts);
            }
            if let Some(title) = &dialog.title {
                let _ = dlg.SetTitle(&HSTRING::from(title));
            }
            if let Some(name) = &dialog.file_name {
                let _ = dlg.SetFileName(&HSTRING::from(name));
            }
            if let Some(dir) = &dialog.directory
                && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                    &HSTRING::from(dir.as_os_str()),
                    None,
                )
            {
                let _ = dlg.SetFolder(&item);
            }
            if !is_folder && !dialog.filters.is_empty() {
                let owned: Vec<(HSTRING, HSTRING)> = dialog
                    .filters
                    .iter()
                    .map(|f| {
                        let pat = if f.extensions.is_empty() {
                            "*.*".to_owned()
                        } else {
                            f.extensions
                                .iter()
                                .map(|e| format!("*.{e}"))
                                .collect::<Vec<_>>()
                                .join(";")
                        };
                        (HSTRING::from(&f.name), HSTRING::from(pat))
                    })
                    .collect();
                let specs: Vec<COMDLG_FILTERSPEC> = owned
                    .iter()
                    .map(|(name, pat)| COMDLG_FILTERSPEC {
                        pszName: PCWSTR(name.as_ptr()),
                        pszSpec: PCWSTR(pat.as_ptr()),
                    })
                    .collect();
                let _ = dlg.SetFileTypes(&specs);
            }
        }
    };

    let item_to_path = |item: &IShellItem| -> Option<PathBuf> {
        // SAFETY: `item` is valid; `GetDisplayName` allocates a task-memory UTF-16 string freed below.
        unsafe {
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let text = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0.cast()));
            text.map(PathBuf::from)
        }
    };

    match mode {
        Mode::SaveFile => {
            // SAFETY: COM STA initialized above.
            let Ok(dlg) = (unsafe {
                CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_ALL)
            }) else {
                return Vec::new();
            };
            let base: IFileDialog = windows::core::Interface::cast(&dlg).expect("IFileDialog");
            apply_common(&base, false);
            // SAFETY: modal dialog shown on dedicated STA thread. An owner that is gone by then only
            // makes it fail.
            if owner::centered(owner, |window| unsafe { dlg.Show(window) }).is_err() {
                return Vec::new();
            }
            // SAFETY: `Show` succeeded so `GetResult` returns the chosen item.
            unsafe { dlg.GetResult() }
                .ok()
                .and_then(|item| item_to_path(&item))
                .into_iter()
                .collect()
        }
        Mode::PickFiles => {
            // SAFETY: COM STA initialized above.
            let Ok(dlg) = (unsafe {
                CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_ALL)
            }) else {
                return Vec::new();
            };
            let base: IFileDialog = windows::core::Interface::cast(&dlg).expect("IFileDialog");
            apply_common(&base, false);
            // SAFETY: modal dialog shown on dedicated STA thread. An owner that is gone by then only
            // makes it fail.
            if owner::centered(owner, |window| unsafe { dlg.Show(window) }).is_err() {
                return Vec::new();
            }
            // SAFETY: `Show` succeeded so `GetResults` yields the selected items.
            let Ok(items) = (unsafe { dlg.GetResults() }) else {
                return Vec::new();
            };
            // SAFETY: `items` is a live array on the thread that made it.
            let count = unsafe { items.GetCount() }.unwrap_or(0);
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count {
                // SAFETY: as above; `i` is below the count it reported.
                if let Ok(item) = unsafe { items.GetItemAt(i) }
                    && let Some(path) = item_to_path(&item)
                {
                    out.push(path);
                }
            }
            out
        }
        Mode::PickFile | Mode::PickFolder => {
            // SAFETY: COM STA initialized above.
            let Ok(dlg) = (unsafe {
                CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_ALL)
            }) else {
                return Vec::new();
            };
            let base: IFileDialog = windows::core::Interface::cast(&dlg).expect("IFileDialog");
            apply_common(&base, matches!(mode, Mode::PickFolder));
            // SAFETY: modal dialog shown on dedicated STA thread. An owner that is gone by then only
            // makes it fail.
            if owner::centered(owner, |window| unsafe { dlg.Show(window) }).is_err() {
                return Vec::new();
            }
            // SAFETY: `Show` succeeded so `GetResult` returns the chosen item.
            unsafe { dlg.GetResult() }
                .ok()
                .and_then(|item| item_to_path(&item))
                .into_iter()
                .collect()
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn run_native_dialog(dialog: &FileDialog, mode: Mode) -> Vec<PathBuf> {
    use std::io::ErrorKind;
    use std::process::Command;

    let zenity_args = build_zenity_args(dialog, mode);
    match Command::new("zenity").args(&zenity_args).output() {
        Ok(out) if out.status.success() => return parse_lines(&out.stdout),
        Ok(_) => return Vec::new(),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(_) => return Vec::new(),
    }

    let kdialog_args = build_kdialog_args(dialog, mode);
    match Command::new("kdialog").args(&kdialog_args).output() {
        Ok(out) if out.status.success() => parse_lines(&out.stdout),
        _ => Vec::new(),
    }
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn build_zenity_args(dialog: &FileDialog, mode: Mode) -> Vec<String> {
    let mut args = vec!["--file-selection".to_owned()];
    match mode {
        Mode::PickFile => {}
        Mode::PickFiles => {
            args.push("--multiple".to_owned());
            args.push("--separator=\n".to_owned());
        }
        Mode::PickFolder => args.push("--directory".to_owned()),
        Mode::SaveFile => {
            args.push("--save".to_owned());
            args.push("--confirm-overwrite".to_owned());
        }
    }
    if let Some(title) = &dialog.title {
        args.push(format!("--title={title}"));
    }
    let start = match (&dialog.directory, &dialog.file_name) {
        (Some(dir), Some(name)) => Some(dir.join(name)),
        (Some(dir), None) => {
            let mut p = dir.as_os_str().to_string_lossy().into_owned();
            if !p.ends_with('/') {
                p.push('/');
            }
            Some(PathBuf::from(p))
        }
        (None, Some(name)) => Some(PathBuf::from(name)),
        (None, None) => None,
    };
    if let Some(path) = start {
        args.push(format!("--filename={}", path.display()));
    }
    if !matches!(mode, Mode::PickFolder) {
        for f in &dialog.filters {
            if f.extensions.is_empty() {
                continue;
            }
            let pats = f
                .extensions
                .iter()
                .map(|e| format!("*.{e}"))
                .collect::<Vec<_>>()
                .join(" ");
            args.push(format!("--file-filter={} | {pats}", f.name));
        }
    }
    args
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn build_kdialog_args(dialog: &FileDialog, mode: Mode) -> Vec<String> {
    let mut args = Vec::new();
    match mode {
        Mode::PickFile => args.push("--getopenfilename".to_owned()),
        Mode::PickFiles => {
            args.push("--getopenfilename".to_owned());
            args.push("--multiple".to_owned());
            args.push("--separate-output".to_owned());
        }
        Mode::PickFolder => args.push("--getexistingdirectory".to_owned()),
        Mode::SaveFile => args.push("--getsavefilename".to_owned()),
    }
    let start = match (&dialog.directory, &dialog.file_name) {
        (Some(dir), Some(name)) => dir.join(name).display().to_string(),
        (Some(dir), None) => dir.display().to_string(),
        (None, Some(name)) => name.clone(),
        (None, None) => ".".to_owned(),
    };
    args.push(start);
    if !matches!(mode, Mode::PickFolder) && !dialog.filters.is_empty() {
        let filter_spec = dialog
            .filters
            .iter()
            .filter(|f| !f.extensions.is_empty())
            .map(|f| {
                let pats = f
                    .extensions
                    .iter()
                    .map(|e| format!("*.{e}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("{pats} | {}", f.name)
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !filter_spec.is_empty() {
            args.push(filter_spec);
        }
    }
    if let Some(title) = &dialog.title {
        args.push("--title".to_owned());
        args.push(title.clone());
    }
    args
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn parse_lines(bytes: &[u8]) -> Vec<PathBuf> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn run_native_dialog(_dialog: &FileDialog, _mode: Mode) -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_zenity_and_kdialog_args() {
        let dialog = FileDialog::new()
            .title("Open note")
            .directory("/tmp/notes")
            .file_name("readme.md")
            .filter("Markdown", [".md", "markdown"]);

        let zenity = build_zenity_args(&dialog, Mode::PickFiles);
        assert!(zenity.contains(&"--file-selection".to_owned()));
        assert!(zenity.contains(&"--multiple".to_owned()));
        assert!(zenity.contains(&"--title=Open note".to_owned()));
        assert!(zenity.contains(&"--filename=/tmp/notes/readme.md".to_owned()));
        assert!(zenity.contains(&"--file-filter=Markdown | *.md *.markdown".to_owned()));

        let kdialog = build_kdialog_args(&dialog, Mode::SaveFile);
        assert_eq!(kdialog[0], "--getsavefilename");
        assert_eq!(kdialog[1], "/tmp/notes/readme.md");
        assert_eq!(kdialog[2], "*.md *.markdown | Markdown");
        assert_eq!(&kdialog[3..], ["--title", "Open note"]);
    }

    #[test]
    fn a_dialog_is_in_the_middle_of_its_window_and_on_the_screen() {
        let screen = (0, 0, 1920, 1040);
        assert_eq!(
            middle((800, 600), (100, 100, 1300, 900), screen),
            (300, 200)
        );
        let corner = (1500, 700, 2100, 1100);
        assert_eq!(middle((800, 600), corner, screen), (1120, 440));
        let left = (-1900, 50, -1500, 350);
        assert_eq!(middle((800, 600), left, (-1920, 0, 0, 1080)), (-1920, 0));
        assert_eq!(
            middle((3000, 2000), (0, 0, 800, 600), screen),
            (0, 0),
            "too large for the screen: its title bar stays in reach"
        );
    }

    #[test]
    fn parses_newline_separated_paths() {
        let paths = parse_lines(b"/tmp/a.txt\n\n/tmp/b.txt\n");
        assert_eq!(
            paths,
            vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]
        );
    }
}
