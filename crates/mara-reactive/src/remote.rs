//! The only state shared between threads: the inbox of the UI thread and the
//! function that wakes it.

use std::fmt;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Signal;
use crate::runtime::{NodeId, Site, TaskId};

type Write = Box<dyn FnOnce() + Send>;
type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Inbox {
    writes: Vec<Write>,
    ready: Vec<TaskId>,
    closed: bool,
}

#[derive(Default)]
pub(crate) struct Shared {
    inbox: Mutex<Inbox>,
    waker: Mutex<Option<Wake>>,
    /// Coalesces wake ups until the UI thread looks again.
    woken: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // No user code runs under these locks, so poisoned data is still whole.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    pub fn wake(&self) {
        if !self.woken.swap(true, Ordering::SeqCst) {
            let wake = lock(&self.waker).clone();
            if let Some(wake) = wake {
                wake();
            }
        }
    }

    pub fn set_waker(&self, wake: Wake) {
        let old = lock(&self.waker).replace(wake);
        drop(old);
        self.woken.store(false, Ordering::SeqCst);
    }

    /// Call before reading the inbox, so that later messages wake again.
    pub fn rearm(&self) {
        self.woken.store(false, Ordering::SeqCst);
    }

    pub fn apply_writes(&self) {
        self.rearm();
        let mut writes = std::mem::take(&mut lock(&self.inbox).writes).into_iter();
        let result = catch_unwind(AssertUnwindSafe(|| {
            for write in &mut writes {
                write();
            }
        }));
        if let Err(panic) = result {
            if writes.len() != 0 {
                {
                    let mut inbox = lock(&self.inbox);
                    // Writes added during the callback come after its batch.
                    let mut waiting: Vec<_> = writes.collect();
                    waiting.append(&mut inbox.writes);
                    inbox.writes = waiting;
                }
                let _ = catch_unwind(AssertUnwindSafe(|| self.wake()));
            }
            resume_unwind(panic);
        }
    }

    pub fn push_ready(&self, task: TaskId, cancelled: &AtomicBool) {
        {
            let mut inbox = lock(&self.inbox);
            if inbox.closed || cancelled.load(Ordering::SeqCst) {
                return;
            }
            inbox.ready.push(task);
        }
        self.wake();
    }

    pub fn remove_ready(&self, task: TaskId) {
        lock(&self.inbox).ready.retain(|ready| *ready != task);
    }

    pub fn take_ready(&self) -> Vec<TaskId> {
        std::mem::take(&mut lock(&self.inbox).ready)
    }

    pub fn has_messages(&self) -> bool {
        let inbox = lock(&self.inbox);
        !inbox.writes.is_empty() || !inbox.ready.is_empty()
    }

    pub fn close(&self) {
        let writes = {
            let mut inbox = lock(&self.inbox);
            inbox.closed = true;
            inbox.ready = Vec::new();
            std::mem::take(&mut inbox.writes)
        };
        // Senders may outlive this runtime. Release the host even if they keep Shared alive.
        let waker = lock(&self.waker).take();
        drop(waker);
        drop(writes);
    }

    fn push_write(&self, write: Write) -> bool {
        {
            let mut inbox = lock(&self.inbox);
            if inbox.closed {
                return false;
            }
            inbox.writes.push(write);
        }
        self.wake();
        true
    }
}

/// Writes a signal from any thread. Made by [`Signal::sender`].
///
/// ```
/// use mara_reactive::{Runtime, Scope};
///
/// let cx = Scope::new_root();
/// let progress = cx.signal(0);
/// let sender = progress.sender();
/// std::thread::spawn(move || sender.set(100)).join().unwrap();
/// Runtime::flush();
/// assert_eq!(progress.get(), 100);
/// ```
pub struct SignalSender<T> {
    shared: Arc<Shared>,
    id: NodeId,
    created: Site,
    // Only ever moves a `T` to the UI thread.
    value: PhantomData<fn(T)>,
}

impl<T: Send + 'static> SignalSender<T> {
    pub(crate) fn new(shared: Arc<Shared>, id: NodeId, created: Site) -> Self {
        SignalSender {
            shared,
            id,
            created,
            value: PhantomData,
        }
    }

    /// Queues a write for the next flush and wakes the UI thread. The write is
    /// dropped if the signal is disposed by then. Returns `false` once the UI
    /// thread has exited.
    pub fn set(&self, value: T) -> bool {
        let (id, created) = (self.id, self.created);
        self.shared.push_write(Box::new(move || {
            Signal::from_parts(id, created).set(value);
        }))
    }

    /// Queues an in-place change of the value, such as appending to a list. It
    /// runs on the UI thread and is dropped if the signal is disposed by then.
    /// Returns `false` once the UI thread has exited.
    ///
    /// ```
    /// use mara_reactive::{Runtime, Scope};
    ///
    /// let cx = Scope::new_root();
    /// let log = cx.signal(vec![1]);
    /// let sender = log.sender();
    /// std::thread::spawn(move || sender.update(|list| list.push(2))).join().unwrap();
    /// Runtime::flush();
    /// assert_eq!(log.get_untracked(), [1, 2]);
    /// ```
    pub fn update(&self, change: impl FnOnce(&mut T) + Send + 'static) -> bool {
        let (id, created) = (self.id, self.created);
        self.shared.push_write(Box::new(move || {
            Signal::<T>::from_parts(id, created).update(change);
        }))
    }
}

impl<T> Clone for SignalSender<T> {
    fn clone(&self) -> Self {
        SignalSender {
            shared: self.shared.clone(),
            id: self.id,
            created: self.created,
            value: PhantomData,
        }
    }
}

impl<T> fmt::Debug for SignalSender<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SignalSender(created at {})", self.created)
    }
}
