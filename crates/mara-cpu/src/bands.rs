use crate::CpuRenderer;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub(crate) const MIN_PIXELS: usize = 1920 * 1080 / 4;
pub(crate) const IDLE: Duration = Duration::from_secs(3);

pub(crate) fn worth_splitting(ops: &[mara_scene::Op]) -> bool {
    use mara_scene::Op;
    // Area alone makes clears and blits look expensive. Prefer scenes with
    // enough independent paint work to cover dispatch and per-band traversal.
    let mut draws = 0;
    for op in ops {
        match op {
            Op::PushLayer(layer)
                if layer.backdrop.is_some()
                    || !layer.filters.is_empty()
                    || layer.projection.is_some() =>
            {
                return false;
            }
            Op::Shader(shader) if shader.effect.cpu.is_some() => return false,
            Op::Shadow(_) | Op::Path(_) | Op::Border(_) | Op::Glyphs(_) => draws += 1,
            _ => {}
        }
    }
    draws >= 32
}

type Job = Box<dyn FnOnce() + Send>;
type Outcome = thread::Result<()>;

#[derive(Debug, Default)]
pub(crate) struct Bands {
    pub workers: Vec<Worker>,
    pub renderers: Vec<CpuRenderer>,
}

#[derive(Debug, Default)]
pub(crate) struct Worker {
    thread: Option<(Arc<Slot>, JoinHandle<()>)>,
}

struct Slot {
    state: Mutex<State>,
    wake: Condvar,
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot").finish_non_exhaustive()
    }
}

struct State {
    accepting: bool,
    job: Option<Job>,
}

impl Worker {
    fn send(&mut self, job: Job) {
        if let Some((slot, _)) = &self.thread {
            let mut state = slot.state.lock().unwrap_or_else(PoisonError::into_inner);
            if state.accepting {
                assert!(state.job.is_none(), "band job already pending");
                state.job = Some(job);
                slot.wake.notify_one();
                return;
            }
        }
        self.stop();
        let slot = Arc::new(Slot {
            state: Mutex::new(State {
                accepting: true,
                job: None,
            }),
            wake: Condvar::new(),
        });
        let worker = Arc::clone(&slot);
        let thread = thread::Builder::new()
            .name("mara-cpu-band".into())
            .spawn(move || {
                loop {
                    let state = worker.state.lock().unwrap_or_else(PoisonError::into_inner);
                    let (mut state, _) = worker
                        .wake
                        .wait_timeout_while(state, IDLE, |s| s.accepting && s.job.is_none())
                        .unwrap_or_else(PoisonError::into_inner);
                    if let Some(job) = state.job.take() {
                        drop(state);
                        job();
                    } else {
                        state.accepting = false;
                        return;
                    }
                }
            });
        if let Ok(thread) = thread {
            let mut state = slot.state.lock().unwrap_or_else(PoisonError::into_inner);
            if state.accepting {
                state.job = Some(job);
                slot.wake.notify_one();
                drop(state);
                self.thread = Some((slot, thread));
                return;
            }
            drop(state);
            let _ = thread.join();
        }
        job();
    }

    fn stop(&mut self) {
        if let Some((slot, thread)) = self.thread.take() {
            slot.state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .accepting = false;
            slot.wake.notify_one();
            let _ = thread.join();
        }
    }

    pub fn running(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|(_, thread)| !thread.is_finished())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Pending {
    done: Vec<Receiver<Outcome>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        for receiver in self.done.drain(..) {
            let _ = receiver.recv();
        }
    }
}

/// Runs disjoint borrowed jobs on reusable workers and joins this batch
/// before returning, including when a job or the caller unwinds.
pub(crate) fn run<'a>(
    workers: &mut [Worker],
    jobs: impl IntoIterator<Item = Box<dyn FnOnce() + Send + 'a>>,
    local: impl FnOnce(),
) {
    let mut pending = Pending {
        done: Vec::with_capacity(workers.len()),
    };
    for (worker, job) in workers.iter_mut().zip(jobs) {
        let (finished, receiver) = mpsc::sync_channel(1);
        pending.done.push(receiver);
        // SAFETY: Pending waits for the completion of every submitted job
        // before any borrow from 'a can leave this function, even on unwind.
        // The channel's sender is owned solely by the wrapper, which sends
        // after it has consumed the callback and all its captures.
        let job: Job = unsafe { std::mem::transmute(job) };
        worker.send(Box::new(move || {
            let result = catch_unwind(AssertUnwindSafe(job));
            let _ = finished.send(result);
        }));
    }
    local();
    while let Some(receiver) = pending.done.pop() {
        match receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(cause)) => resume_unwind(cause),
            Err(_) => panic!("band worker exited before completing its job"),
        }
    }
}
