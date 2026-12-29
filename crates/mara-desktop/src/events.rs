//! Thread-safe event channels that deliver OS events onto the UI thread.
//!
//! Background threads push events with [`EventTx::send`], which appends to a
//! FIFO queue and wakes the UI thread through a [`mara_reactive::SignalSender`].

use mara_reactive::{Scope, Signal, SignalSender, untrack};
use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // Only queue push/pop runs under this lock, so a poisoned mutex stays valid.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Creates a bounded-free FIFO channel wired to `cx`'s reactive runtime.
///
/// ```
/// use mara_desktop::event_channel;
/// use mara_reactive::{Runtime, Scope};
///
/// let cx = Scope::new_root();
/// let (tx, rx) = event_channel::<&'static str>(cx);
/// tx.send("clicked");
/// Runtime::flush();
/// assert_eq!(rx.try_recv(), Some("clicked"));
/// cx.dispose();
/// ```
pub fn event_channel<T: Send + 'static>(cx: Scope) -> (EventTx<T>, EventRx<T>) {
    let queue = Arc::new(Mutex::new(VecDeque::new()));
    let rev = cx.signal(0u64);
    let next = Arc::new(AtomicU64::new(1));
    let tx = EventTx {
        queue: queue.clone(),
        wake: rev.sender(),
        next,
    };
    let rx = EventRx { queue, rev };
    (tx, rx)
}

/// Sending half of [`event_channel`]. Cheap to clone and safe to send across threads.
pub struct EventTx<T: Send + 'static> {
    queue: Arc<Mutex<VecDeque<T>>>,
    wake: SignalSender<u64>,
    next: Arc<AtomicU64>,
}

impl<T: Send + 'static> Clone for EventTx<T> {
    fn clone(&self) -> Self {
        Self {
            queue: self.queue.clone(),
            wake: self.wake.clone(),
            next: self.next.clone(),
        }
    }
}

impl<T: Send + 'static> fmt::Debug for EventTx<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventTx").finish_non_exhaustive()
    }
}

impl<T: Send + 'static> EventTx<T> {
    /// Queues `event` and wakes the UI thread. Returns `false` if the receiver's
    /// runtime has already shut down.
    pub fn send(&self, event: T) -> bool {
        lock(&self.queue).push_back(event);
        let stamp = self.next.fetch_add(1, Ordering::Relaxed);
        self.wake.set(stamp)
    }
}

/// Receiving half of [`event_channel`]. Lives on the UI thread.
pub struct EventRx<T: 'static> {
    queue: Arc<Mutex<VecDeque<T>>>,
    rev: Signal<u64>,
}

impl<T: 'static> Clone for EventRx<T> {
    fn clone(&self) -> Self {
        Self {
            queue: self.queue.clone(),
            rev: self.rev,
        }
    }
}

impl<T: 'static> fmt::Debug for EventRx<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventRx")
            .field("queued", &lock(&self.queue).len())
            .finish()
    }
}

impl<T: 'static> EventRx<T> {
    /// Pops the oldest queued event, if any. Does not subscribe.
    pub fn try_recv(&self) -> Option<T> {
        lock(&self.queue).pop_front()
    }

    /// Drains all queued events in FIFO order. Does not subscribe.
    pub fn drain(&self) -> Vec<T> {
        lock(&self.queue).drain(..).collect()
    }

    /// A reactive revision signal that changes whenever an event is sent.
    pub fn revision(&self) -> Signal<u64> {
        self.rev
    }

    /// Runs `handler` on the UI thread for every event delivered while `cx` is alive.
    pub fn on_event(self, cx: Scope, mut handler: impl FnMut(T) + 'static) {
        cx.effect(move || {
            let _ = self.rev.get();
            let batch = self.drain();
            untrack(|| {
                for event in batch {
                    handler(event);
                }
            });
        });
    }

    /// Mirrors the latest received event into a `Signal<Option<T>>`.
    pub fn into_latest_signal(self, cx: Scope) -> Signal<Option<T>>
    where
        T: Clone,
    {
        let out = cx.signal(None);
        self.on_event(cx, move |ev| {
            out.set(Some(ev));
        });
        out
    }
}
