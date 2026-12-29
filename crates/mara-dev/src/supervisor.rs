//! Supervisor loop for `mara-dev run`.
//!
//! One coordinator thread receives events from the file watcher, cargo builder,
//! TCP listener, and client reader threads. Every state transition happens on
//! that thread, so old/candidate promotion, overlay updates, and tweak-only
//! reloads cannot race each other.

use crate::build::{
    BuildError, BuildOutcome, RunConfig, WorkspaceInfo, panic_from_stderr, run_build, tee_stderr,
};
use crate::changes::{ChangeKind, FileCache};
use mara_dev::client::State;
use mara_dev::proto::{self, decode, encode};
use mara_dev::watch::Watcher;
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Global flag set by SIGINT/SIGTERM handlers on Unix.
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
extern "C" fn handle_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
fn install_signal_handlers() {
    // SAFETY: `handle_signal` only sets an AtomicBool, which is async-signal-safe.
    unsafe {
        libc::signal(
            libc::SIGINT,
            handle_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            handle_signal as *const () as libc::sighandler_t,
        );
    }
}

#[cfg(not(target_os = "linux"))]
fn install_signal_handlers() {}

enum Event {
    Accepted(TcpStream),
    ClientLine {
        conn_id: u64,
        fields: Vec<String>,
    },
    ClientClosed {
        conn_id: u64,
    },
    FilesChanged(Vec<PathBuf>),
    BuildDone {
        build_id: u64,
        outcome: BuildOutcome,
        elapsed: Duration,
    },
    Stop,
}

struct BuildRequest {
    build_id: u64,
    cancel: Arc<AtomicBool>,
}

struct ChildProcess {
    generation: u64,
    child: Child,
    stderr: Option<JoinHandle<String>>,
    stream: Option<Arc<Mutex<TcpStream>>>,
    /// Native window handles indexed by window order (0, 1, ...).
    handles: HashMap<u32, u64>,
    /// Candidate starts with a copy of active state and commits on `ready`.
    state: State,
    last_panic: Option<String>,
    /// When we asked a retiring process to hand off, so we can force-kill if it hangs.
    retired_at: Option<Instant>,
}

impl ChildProcess {
    fn send(&self, fields: &[&str]) {
        let Some(stream) = &self.stream else {
            return;
        };
        let mut line = encode(fields);
        line.push('\n');
        let mut guard = stream.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = guard.write_all(line.as_bytes());
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
    }

    fn take_stderr(&mut self) -> String {
        self.stderr
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default()
    }

    fn try_wait(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    fn handoff_args(&self) -> Vec<String> {
        let Some(max_idx) = self.handles.keys().copied().max() else {
            return Vec::new();
        };
        (0..=max_idx)
            .map(|i| self.handles.get(&i).copied().unwrap_or(0).to_string())
            .collect()
    }
}

struct TempStateFile(PathBuf);

impl TempStateFile {
    fn new(session: &str) -> Self {
        let name = format!("mara-dev-state-{}-{}.txt", std::process::id(), session);
        TempStateFile(std::env::temp_dir().join(name))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempStateFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct ConnInfo {
    generation: Option<u64>,
    stream: Arc<Mutex<TcpStream>>,
}

fn random_hex() -> String {
    let a = RandomState::new().hash_one(std::process::id());
    let b = RandomState::new().hash_one(Instant::now());
    format!("{a:016x}{b:016x}")
}

/// Runs the supervisor until the user closes the app cleanly or interrupts it.
pub(crate) fn run(cfg: RunConfig) -> Result<i32, String> {
    install_signal_handlers();
    STOP_REQUESTED.store(false, Ordering::Relaxed);

    let info = WorkspaceInfo::discover(&cfg)?;
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("failed to bind IPC port: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("failed to read IPC port: {e}"))?
        .to_string();

    let session = random_hex();
    let state_file = TempStateFile::new(&session);
    let (tx, rx) = channel::<Event>();

    // Listener thread.
    {
        let tx = tx.clone();
        std::thread::Builder::new()
            .name("mara-dev-accept".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if tx.send(Event::Accepted(stream)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| format!("failed to start listener thread: {e}"))?;
    }

    // Signal watcher thread so Ctrl-C exits promptly even while idle.
    {
        let tx = tx.clone();
        std::thread::Builder::new()
            .name("mara-dev-signal".into())
            .spawn(move || {
                while !STOP_REQUESTED.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = tx.send(Event::Stop);
            })
            .map_err(|e| format!("failed to start signal thread: {e}"))?;
    }

    // File watcher thread.
    let watch_roots = info.watch_roots(&cfg);
    let skip_dirs = info.skip_dirs();
    let explicit_dirs: Vec<PathBuf> = cfg
        .watch_dirs
        .iter()
        .map(|d| {
            if d.is_absolute() {
                d.clone()
            } else {
                info.workspace_root.join(d)
            }
        })
        .collect();
    let cache = FileCache::new(&watch_roots, &skip_dirs);
    let mut watcher = if cfg.poll {
        Watcher::polling(&watch_roots, &skip_dirs, Duration::from_millis(200))
    } else {
        Watcher::new(&watch_roots, &skip_dirs)
            .map_err(|e| format!("failed to start file watcher: {e}"))?
    };
    {
        let tx = tx.clone();
        std::thread::Builder::new()
            .name("mara-dev-watch".into())
            .spawn(move || {
                loop {
                    match watcher.wait(None) {
                        Ok(paths) if !paths.is_empty() => {
                            if tx.send(Event::FilesChanged(paths)).is_err() {
                                break;
                            }
                        }
                        Ok(_) => {}
                        Err(err) => {
                            eprintln!("mara-dev: file watcher stopped: {err}");
                            break;
                        }
                    }
                }
            })
            .map_err(|e| format!("failed to start watcher thread: {e}"))?;
    }

    // Dedicated builder thread so builds serialize cleanly and supersede stale ones.
    let (build_tx, build_rx) = channel::<BuildRequest>();
    {
        let tx = tx.clone();
        let cfg = cfg.clone();
        let info = info.clone();
        std::thread::Builder::new()
            .name("mara-dev-build".into())
            .spawn(move || build_worker(build_rx, tx, cfg, info))
            .map_err(|e| format!("failed to start builder thread: {e}"))?;
    }

    let mut sup = Supervisor {
        cfg,
        addr,
        session,
        state_file,
        tx,
        build_tx,
        cache,
        explicit_dirs,
        next_conn_id: 1,
        next_gen: 1,
        next_build_id: 0,
        active_cancel: None,
        conns: HashMap::new(),
        active: None,
        candidate: None,
        retiring: HashMap::new(),
        state: State::default(),
        last_exe: None,
        save_started: None,
        tweak_started: None,
    };

    eprintln!("mara-dev: watching {}", info.workspace_root.display());
    sup.start_build(false);
    let code = sup.event_loop(rx);
    sup.shutdown();
    Ok(code)
}

fn build_worker(
    rx: Receiver<BuildRequest>,
    tx: Sender<Event>,
    cfg: RunConfig,
    info: WorkspaceInfo,
) {
    while let Ok(mut req) = rx.recv() {
        while let Ok(newer) = rx.try_recv() {
            req.cancel.store(true, Ordering::Relaxed);
            req = newer;
        }
        let started = Instant::now();
        let outcome = run_build(&cfg, &info, &req.cancel);
        let elapsed = started.elapsed();
        if tx
            .send(Event::BuildDone {
                build_id: req.build_id,
                outcome,
                elapsed,
            })
            .is_err()
        {
            break;
        }
    }
}

struct Supervisor {
    cfg: RunConfig,
    addr: String,
    session: String,
    state_file: TempStateFile,
    tx: Sender<Event>,
    build_tx: Sender<BuildRequest>,
    cache: FileCache,
    explicit_dirs: Vec<PathBuf>,
    next_conn_id: u64,
    next_gen: u64,
    next_build_id: u64,
    active_cancel: Option<Arc<AtomicBool>>,
    conns: HashMap<u64, ConnInfo>,
    active: Option<ChildProcess>,
    candidate: Option<ChildProcess>,
    retiring: HashMap<u64, ChildProcess>,
    state: State,
    last_exe: Option<PathBuf>,
    save_started: Option<Instant>,
    tweak_started: Option<Instant>,
}

impl Supervisor {
    fn event_loop(&mut self, rx: Receiver<Event>) -> i32 {
        loop {
            let timeout =
                if self.active.is_some() || self.candidate.is_some() || !self.retiring.is_empty() {
                    Duration::from_millis(50)
                } else {
                    Duration::from_millis(250)
                };
            match rx.recv_timeout(timeout) {
                Ok(event) => {
                    if let Some(code) = self.handle_event(event) {
                        return code;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return 0,
            }
            if let Some(code) = self.poll_children() {
                return code;
            }
        }
    }

    fn handle_event(&mut self, event: Event) -> Option<i32> {
        match event {
            Event::Accepted(stream) => self.accept_conn(stream),
            Event::ClientLine { conn_id, fields } => self.handle_line(conn_id, fields),
            Event::ClientClosed { conn_id } => {
                self.conns.remove(&conn_id);
            }
            Event::FilesChanged(paths) => self.handle_files(paths),
            Event::BuildDone {
                build_id,
                outcome,
                elapsed,
            } => self.handle_build_done(build_id, outcome, elapsed),
            Event::Stop => return Some(130),
        }
        None
    }

    fn accept_conn(&mut self, stream: TcpStream) {
        let _ = stream.set_nodelay(true);
        let Ok(read_stream) = stream.try_clone() else {
            return;
        };
        let conn_id = self.next_conn_id;
        self.next_conn_id += 1;
        self.conns.insert(
            conn_id,
            ConnInfo {
                generation: None,
                stream: Arc::new(Mutex::new(stream)),
            },
        );
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name(format!("mara-dev-conn-{conn_id}"))
            .spawn(move || {
                let mut reader = BufReader::new(read_stream);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let fields = decode(&line);
                            if tx.send(Event::ClientLine { conn_id, fields }).is_err() {
                                break;
                            }
                        }
                    }
                }
                let _ = tx.send(Event::ClientClosed { conn_id });
            })
            .ok();
    }

    fn handle_line(&mut self, conn_id: u64, fields: Vec<String>) {
        let Some(conn_gen) = self.conns.get(&conn_id).map(|c| c.generation) else {
            return;
        };
        // First message on every connection must be `hello <session>:<gen>`.
        if conn_gen.is_none() {
            if let [kind, token] = fields.as_slice()
                && kind == proto::HELLO
                && let Some(generation) = self.parse_token(token)
            {
                let stream = self.conns.get(&conn_id).map(|c| c.stream.clone());
                if let Some(conn) = self.conns.get_mut(&conn_id) {
                    conn.generation = Some(generation);
                }
                if let Some(proc) = self.proc_mut(generation) {
                    proc.stream = stream;
                }
            } else {
                self.conns.remove(&conn_id);
            }
            return;
        }
        let generation = conn_gen.unwrap_or(0);

        if self
            .active
            .as_ref()
            .is_some_and(|p| p.generation == generation)
        {
            self.handle_active_message(&fields);
        } else if self
            .candidate
            .as_ref()
            .is_some_and(|p| p.generation == generation)
        {
            self.handle_candidate_message(&fields);
        }
    }

    fn handle_active_message(&mut self, fields: &[String]) {
        if let Some(active) = &mut self.active {
            if active.state.apply(fields) {
                self.state.apply(fields);
                if let [kind, window, _, _, _, _, _, _, _, handle] = fields
                    && kind == proto::WINDOW
                    && let (Ok(w), Ok(h)) = (window.parse::<u32>(), handle.parse::<u64>())
                {
                    active.handles.insert(w, h);
                }
                return;
            }
            match fields {
                [kind, message] if kind == proto::PANIC => {
                    active.last_panic = Some(message.clone());
                    eprintln!("mara-dev: app panicked: {message}");
                }
                [kind] if kind == proto::TWEAKED => {
                    if let Some(started) = self.tweak_started.take() {
                        eprintln!(
                            "mara-dev: tweaked in {:.1} ms",
                            started.elapsed().as_secs_f64() * 1000.0
                        );
                    }
                }
                [kind] if kind == proto::RESTART => {
                    if let Some(exe) = self.last_exe.clone() {
                        eprintln!("mara-dev: restarting for tweak without rebuild");
                        self.save_started =
                            Some(self.tweak_started.take().unwrap_or_else(Instant::now));
                        self.spawn_candidate(exe);
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_candidate_message(&mut self, fields: &[String]) {
        let ready = matches!(fields, [kind] if kind == proto::READY);
        if ready {
            self.promote_candidate();
            return;
        }
        if let Some(candidate) = &mut self.candidate {
            if candidate.state.apply(fields) {
                if let [kind, window, _, _, _, _, _, _, _, handle] = fields
                    && kind == proto::WINDOW
                    && let (Ok(w), Ok(h)) = (window.parse::<u32>(), handle.parse::<u64>())
                {
                    candidate.handles.insert(w, h);
                }
                return;
            }
            if let [kind, message] = fields
                && kind == proto::PANIC
            {
                candidate.last_panic = Some(message.clone());
                eprintln!("mara-dev: new build panicked: {message}");
            }
        }
    }

    fn promote_candidate(&mut self) {
        let Some(candidate) = self.candidate.take() else {
            return;
        };
        candidate.send(&[proto::CLEAR]);
        self.state = candidate.state.clone();
        self.state.notice = None;

        if let Some(mut old) = self.active.take() {
            let handles = candidate.handoff_args();
            let mut msg = Vec::with_capacity(1 + handles.len());
            msg.push(proto::HANDOFF);
            for h in &handles {
                msg.push(h.as_str());
            }
            old.send(&msg);
            old.retired_at = Some(Instant::now());
            self.retiring.insert(old.generation, old);
        }

        self.active = Some(candidate);
        if let Some(started) = self.save_started.take() {
            eprintln!(
                "mara-dev: reloaded in {:.0} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
        } else {
            eprintln!("mara-dev: ready");
        }
    }

    fn handle_files(&mut self, paths: Vec<PathBuf>) {
        let kind = self.cache.classify(&paths, &self.explicit_dirs);
        match kind {
            ChangeKind::Ignore => {}
            ChangeKind::TweakOnly => {
                if let Some(active) = &self.active
                    && self.active_cancel.is_none()
                    && self.candidate.is_none()
                {
                    self.tweak_started = Some(Instant::now());
                    active.send(&[proto::RELOAD]);
                }
            }
            ChangeKind::Rebuild => {
                self.start_build(true);
            }
        }
    }

    fn handle_build_done(&mut self, build_id: u64, outcome: BuildOutcome, elapsed: Duration) {
        if build_id != self.next_build_id {
            return;
        }
        self.active_cancel = None;
        match outcome {
            BuildOutcome::Cancelled => {}
            BuildOutcome::Ok(exe) => {
                eprintln!(
                    "mara-dev: built in {:.0} ms",
                    elapsed.as_secs_f64() * 1000.0
                );
                self.last_exe = Some(exe.clone());
                self.spawn_candidate(exe);
            }
            BuildOutcome::Err(err) => {
                self.show_error(err);
            }
        }
    }

    fn spawn_candidate(&mut self, exe: PathBuf) {
        if let Some(mut old_cand) = self.candidate.take() {
            old_cand.kill();
            old_cand.retired_at = Some(Instant::now());
            self.retiring.insert(old_cand.generation, old_cand);
        }
        let generation = self.next_gen;
        self.next_gen += 1;

        let mut snapshot = self.state.clone();
        snapshot.notice = None;
        if let Err(err) = snapshot.save(self.state_file.path()) {
            eprintln!("mara-dev: failed to write state file: {err}");
        }

        let mut cmd = Command::new(&exe);
        cmd.args(&self.cfg.app_args)
            .env(proto::ADDR_VAR, &self.addr)
            .env(proto::TOKEN_VAR, self.gen_token(generation))
            .env(proto::STATE_VAR, self.state_file.path())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                self.show_error(BuildError {
                    title: "Failed to start new build".to_string(),
                    body: format!("{}: {err}", exe.display()),
                });
                return;
            }
        };

        let stderr = child.stderr.take().map(tee_stderr);
        self.candidate = Some(ChildProcess {
            generation,
            child,
            stderr,
            stream: None,
            handles: HashMap::new(),
            state: snapshot,
            last_panic: None,
            retired_at: None,
        });
    }

    fn poll_children(&mut self) -> Option<i32> {
        // Reap retiring processes and force-kill any that ignore handoff for > 2s.
        let done_retiring: Vec<u64> = self
            .retiring
            .iter_mut()
            .filter_map(|(&id, proc)| {
                if proc.try_wait().is_some() {
                    return Some(id);
                }
                if proc
                    .retired_at
                    .is_some_and(|at| at.elapsed() > Duration::from_secs(2))
                {
                    proc.kill();
                }
                None
            })
            .collect();
        for id in done_retiring {
            if let Some(mut proc) = self.retiring.remove(&id) {
                let _ = proc.take_stderr();
            }
        }

        // Check candidate exit before `ready`.
        if let Some(status) = self.candidate.as_mut().and_then(ChildProcess::try_wait)
            && let Some(mut cand) = self.candidate.take()
        {
            let stderr = cand.take_stderr();
            let body = cand
                .last_panic
                .or_else(|| panic_from_stderr(&stderr))
                .unwrap_or_else(|| format!("process exited with {status}"));
            let title = if self.active.is_some() {
                "New build crashed; keeping last good window".to_string()
            } else {
                format!("App crashed ({status})")
            };
            self.show_error(BuildError { title, body });
        }

        // Check active exit.
        if let Some(status) = self.active.as_mut().and_then(ChildProcess::try_wait)
            && let Some(mut active) = self.active.take()
        {
            let stderr = active.take_stderr();
            if status.success() && self.candidate.is_none() && self.active_cancel.is_none() {
                return Some(0);
            }
            if !status.success() {
                let body = active
                    .last_panic
                    .or_else(|| panic_from_stderr(&stderr))
                    .unwrap_or_else(|| format!("process exited with {status}"));
                eprintln!("mara-dev: app exited unexpectedly ({status}):\n{body}");
            }
        }
        None
    }

    fn start_build(&mut self, from_save: bool) {
        if let Some(cancel) = self.active_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.next_build_id += 1;
        let build_id = self.next_build_id;
        let cancel = Arc::new(AtomicBool::new(false));
        self.active_cancel = Some(cancel.clone());
        if from_save {
            self.save_started = Some(Instant::now());
            eprintln!("mara-dev: rebuilding...");
        } else {
            eprintln!("mara-dev: building...");
        }
        let _ = self.build_tx.send(BuildRequest { build_id, cancel });
    }

    fn show_error(&mut self, err: BuildError) {
        eprintln!("mara-dev: {}\n{}", err.title, err.body);
        if let Some(active) = &self.active {
            active.send(&[proto::OVERLAY, &err.title, &err.body]);
        }
    }

    fn proc_mut(&mut self, generation: u64) -> Option<&mut ChildProcess> {
        if self
            .active
            .as_ref()
            .is_some_and(|p| p.generation == generation)
        {
            return self.active.as_mut();
        }
        if self
            .candidate
            .as_ref()
            .is_some_and(|p| p.generation == generation)
        {
            return self.candidate.as_mut();
        }
        self.retiring.get_mut(&generation)
    }

    fn shutdown(&mut self) {
        if let Some(cancel) = self.active_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        for proc in self
            .candidate
            .take()
            .into_iter()
            .chain(self.active.take())
            .chain(self.retiring.drain().map(|(_, p)| p))
        {
            let mut proc = proc;
            proc.kill();
            let _ = proc.child.wait();
            let _ = proc.take_stderr();
        }
    }

    fn gen_token(&self, generation: u64) -> String {
        format!("{}:{generation}", self.session)
    }

    fn parse_token(&self, token: &str) -> Option<u64> {
        let (session, gen_str) = token.split_once(':')?;
        (session == self.session).then(|| gen_str.parse().ok())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_args_fill_missing_window_gaps_with_zero() {
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "exit", "0"]);
            c
        } else {
            Command::new("true")
        };
        let child = cmd.spawn().unwrap();
        let mut proc = ChildProcess {
            generation: 1,
            child,
            stderr: None,
            stream: None,
            handles: HashMap::from([(0, 100), (2, 300)]),
            state: State::default(),
            last_panic: None,
            retired_at: None,
        };
        assert_eq!(proc.handoff_args(), ["100", "0", "300"]);
        let _ = proc.child.wait();
    }
}
