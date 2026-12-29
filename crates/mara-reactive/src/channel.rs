//! Values from other threads into a task on the UI thread.
//!
//! Senders are `Send`; receivers are awaited inside [`Scope::spawn`], where
//! sending wakes the task and with it the window's event loop.
//!
//! [`Scope::spawn`]: crate::Scope::spawn

use std::collections::VecDeque;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

struct State<T> {
    queue: VecDeque<T>,
    waker: Option<Waker>,
    senders: usize,
    open: bool,
}

struct Shared<T>(Mutex<State<T>>);

impl<T> Shared<T> {
    fn new() -> Arc<Self> {
        Arc::new(Shared(Mutex::new(State {
            queue: VecDeque::new(),
            waker: None,
            senders: 1,
            open: true,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        // No user code runs under the lock, so a poisoned state is still whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues a value unless the receiver is gone.
    fn send(&self, value: T) -> Result<(), T> {
        let waker = {
            let mut state = self.lock();
            if !state.open {
                return Err(value);
            }
            state.queue.push_back(value);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        Ok(())
    }

    fn drop_sender(&self) {
        let waker = {
            let mut state = self.lock();
            state.senders -= 1;
            (state.senders == 0).then(|| state.waker.take()).flatten()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn close(&self) {
        let dropped = {
            let mut state = self.lock();
            state.open = false;
            state.waker = None;
            std::mem::take(&mut state.queue)
        };
        // Values may run code when dropped.
        drop(dropped);
    }

    fn poll(&self, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let mut state = self.lock();
        if let Some(value) = state.queue.pop_front() {
            return Poll::Ready(Some(value));
        }
        if state.senders == 0 {
            return Poll::Ready(None);
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// An unbounded channel into a UI task.
///
/// ```
/// use mara_reactive::{Runtime, Scope, channel};
///
/// let cx = Scope::new_root();
/// let messages = cx.signal(Vec::new());
/// let (tx, mut rx) = channel::<String>();
/// cx.spawn(async move {
///     while let Some(text) = rx.recv().await {
///         messages.update(|list| list.push(text));
///     }
/// });
/// std::thread::spawn(move || tx.send("hello".to_string())).join().unwrap().unwrap();
/// Runtime::poll_tasks();
/// assert_eq!(messages.get_untracked(), ["hello"]);
/// ```
pub fn channel<T: Send + 'static>() -> (Sender<T>, Receiver<T>) {
    let shared = Shared::new();
    (Sender(shared.clone()), Receiver(shared))
}

/// The sending end of a [`channel`]. `Clone` and `Send`.
pub struct Sender<T>(Arc<Shared<T>>);

impl<T> Sender<T> {
    /// Queues a value and wakes the receiving task. Gives it back once the
    /// receiver is gone, for example because its scope was disposed.
    pub fn send(&self, value: T) -> Result<(), T> {
        self.0.send(value)
    }

    /// Whether the receiver is gone and sending is pointless.
    pub fn is_closed(&self) -> bool {
        !self.0.lock().open
    }
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        self.0.lock().senders += 1;
        Sender(self.0.clone())
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        self.0.drop_sender();
    }
}

impl<T> fmt::Debug for Sender<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Sender")
    }
}

/// The receiving end of a [`channel`].
pub struct Receiver<T>(Arc<Shared<T>>);

impl<T> Receiver<T> {
    /// The next value, or `None` once every sender is gone and all values have
    /// been received.
    pub fn recv(&mut self) -> Recv<'_, T> {
        Recv(&self.0)
    }

    /// The next value if one waits.
    pub fn try_recv(&mut self) -> Option<T> {
        self.0.lock().queue.pop_front()
    }
}

impl<T> Drop for Receiver<T> {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl<T> fmt::Debug for Receiver<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Receiver")
    }
}

/// The future of [`Receiver::recv`].
#[must_use = "futures do nothing unless awaited"]
pub struct Recv<'a, T>(&'a Shared<T>);

impl<T> fmt::Debug for Recv<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Recv")
    }
}

impl<T> Future for Recv<'_, T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        self.0.poll(cx)
    }
}

/// A channel for one answer, such as the result of work on another thread.
///
/// ```
/// use mara_reactive::{Runtime, Scope, oneshot};
///
/// let cx = Scope::new_root();
/// let size = cx.signal(0);
/// let (tx, rx) = oneshot::<usize>();
/// std::thread::spawn(move || tx.send(42));
/// cx.spawn(async move {
///     if let Some(n) = rx.await {
///         size.set(n);
///     }
/// });
/// # std::thread::sleep(std::time::Duration::from_millis(50));
/// Runtime::poll_tasks();
/// assert_eq!(size.get_untracked(), 42);
/// ```
pub fn oneshot<T: Send + 'static>() -> (OneshotSender<T>, OneshotReceiver<T>) {
    let shared = Shared::new();
    (OneshotSender(shared.clone()), OneshotReceiver(shared))
}

/// The sending end of a [`oneshot`]. `Send`.
pub struct OneshotSender<T>(Arc<Shared<T>>);

impl<T> OneshotSender<T> {
    /// Sends the answer. Gives it back if nobody waits for it any more.
    pub fn send(self, value: T) -> Result<(), T> {
        self.0.send(value)
    }
}

impl<T> Drop for OneshotSender<T> {
    fn drop(&mut self) {
        self.0.drop_sender();
    }
}

impl<T> fmt::Debug for OneshotSender<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OneshotSender")
    }
}

/// The receiving end of a [`oneshot`]: a future of the answer, `None` if the
/// sender was dropped without one.
#[must_use = "futures do nothing unless awaited"]
pub struct OneshotReceiver<T>(Arc<Shared<T>>);

impl<T> Future for OneshotReceiver<T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        self.0.poll(cx)
    }
}

impl<T> Drop for OneshotReceiver<T> {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl<T> fmt::Debug for OneshotReceiver<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OneshotReceiver")
    }
}
