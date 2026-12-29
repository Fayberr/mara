//! A minimal executor: futures live in the runtime, wakers queue their id.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Poll, Wake, Waker};

use crate::remote::Shared;
use crate::runtime::{Context, Owner, ScopeId, TaskId, rt, try_rt};

type Job = Pin<Box<dyn Future<Output = ()>>>;

pub(crate) struct Task {
    /// `None` while being polled.
    future: Option<Job>,
    pub scope: ScopeId,
    waker: Arc<TaskWaker>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.waker.cancelled.store(true, Ordering::SeqCst);
        if self.waker.scheduled.load(Ordering::SeqCst) {
            self.waker.shared.remove_ready(self.waker.id);
        }
    }
}

struct TaskWaker {
    shared: Arc<Shared>,
    id: TaskId,
    scheduled: AtomicBool,
    cancelled: AtomicBool,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if !self.cancelled.load(Ordering::SeqCst) && !self.scheduled.swap(true, Ordering::SeqCst) {
            self.shared.push_ready(self.id, &self.cancelled);
        }
    }
}

/// Queues `future` for the next poll. A disposed scope drops it right away.
pub(crate) fn spawn(scope: ScopeId, future: Job) {
    let spawned = rt(|i| {
        if i.live_scope(scope).is_none() {
            return Err(future);
        }
        let shared = i.shared.clone();
        let id = i.tasks.insert_with_key(|id| Task {
            future: Some(future),
            scope,
            waker: Arc::new(TaskWaker {
                shared,
                id,
                scheduled: AtomicBool::new(false),
                cancelled: AtomicBool::new(false),
            }),
        });
        if let Some(data) = i.scopes.get_mut(scope) {
            data.tasks.insert(id);
        }
        Ok(i.tasks[id].waker.clone())
    });
    match spawned {
        Ok(waker) => waker.wake(),
        Err(future) => drop(future),
    }
}

fn remove(id: TaskId) -> Option<Task> {
    try_rt(|i| {
        let task = i.tasks.remove(id)?;
        if let Some(data) = i.scopes.get_mut(task.scope) {
            data.tasks.remove(&id);
        }
        Some(task)
    })
    .flatten()
}

struct Polling;

impl Drop for Polling {
    fn drop(&mut self) {
        try_rt(|i| i.polling = false);
    }
}

/// Removes a task whose poll panicked.
struct Discard(TaskId);

impl Drop for Discard {
    fn drop(&mut self) {
        drop(remove(self.0));
    }
}

pub(crate) fn poll_tasks() {
    let shared = rt(|i| {
        if i.polling {
            return None;
        }
        i.polling = true;
        Some(i.shared.clone())
    });
    let Some(shared) = shared else {
        return;
    };
    let _polling = Polling;
    shared.apply_writes();
    let ready = shared.take_ready();
    // Tasks woken from here on wait for the next call, so this one returns.
    let count = rt(|i| {
        i.ready.extend(ready);
        i.ready.len()
    });
    for _ in 0..count {
        let Some(id) = rt(|i| i.ready.pop_front()) else {
            break;
        };
        let taken = rt(|i| {
            let task = i.tasks.get_mut(id)?;
            Some((task.future.take()?, task.scope, task.waker.clone()))
        });
        let Some((mut future, scope, waker)) = taken else {
            continue;
        };
        waker.scheduled.store(false, Ordering::SeqCst);
        let waker = Waker::from(waker);
        let discard = Discard(id);
        let _context = Context::enter(Owner::Scope(scope), None);
        let poll = future
            .as_mut()
            .poll(&mut std::task::Context::from_waker(&waker));
        std::mem::forget(discard);
        match poll {
            Poll::Ready(()) => {
                drop(remove(id));
                drop(future);
            }
            Poll::Pending => {
                // The poll may have disposed the task's own scope.
                let cancelled = rt(|i| match i.tasks.get_mut(id) {
                    Some(task) => {
                        task.future = Some(future);
                        None
                    }
                    None => Some(future),
                });
                drop(cancelled);
            }
        }
    }
}
