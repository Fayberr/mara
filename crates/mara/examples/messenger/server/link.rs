//! How the app reaches the service: on a thread of its own, or in step with a
//! test's clock.

use super::{Config, Core, Event, Request};
#[cfg(test)]
use std::cell::{Cell, RefCell};
#[cfg(test)]
use std::collections::VecDeque;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// The app's side of the connection.
pub trait Link {
    fn send(&self, request: Request);
}

/// The service on its own thread. Events arrive in batches on a channel that
/// wakes the UI.
pub struct ThreadLink {
    requests: mpsc::Sender<Request>,
}

impl ThreadLink {
    pub fn spawn(config: Config, events: mara::reactive::Sender<Vec<Event>>) -> ThreadLink {
        let (requests, inbox) = mpsc::channel::<Request>();
        let serve = move || {
            let mut core = Core::new(config);
            crate::art::prepare();
            let started = Instant::now();
            loop {
                let now = started.elapsed().as_millis() as u64;
                let due = core.poll(now);
                if !due.is_empty() && events.send(due).is_err() {
                    break;
                }
                // Sleeps for good when there is nothing to do.
                let request = match core.next_due() {
                    Some(at) => inbox.recv_timeout(Duration::from_millis(at.saturating_sub(now))),
                    None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match request {
                    Ok(request) => core.request(request, started.elapsed().as_millis() as u64),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        };
        if let Err(error) = thread::Builder::new()
            .name("messenger-service".into())
            .spawn(serve)
        {
            eprintln!("messenger: the service did not start: {error}");
        }
        ThreadLink { requests }
    }
}

impl Link for ThreadLink {
    fn send(&self, request: Request) {
        // The thread only ends with the app.
        let _ = self.requests.send(request);
    }
}

/// The service in the caller's thread, stepped by hand: what tests use.
#[cfg(test)]
pub struct LocalLink {
    core: RefCell<Core>,
    waiting: RefCell<VecDeque<Request>>,
    now: Cell<u64>,
}

#[cfg(test)]
impl LocalLink {
    pub fn new(config: Config) -> LocalLink {
        LocalLink {
            core: RefCell::new(Core::new(config)),
            waiting: RefCell::new(VecDeque::new()),
            now: Cell::new(0),
        }
    }

    /// Lets `ms` pass and returns what arrived in that time, in order.
    pub fn pass(&self, ms: u64) -> Vec<Event> {
        let mut core = self.core.borrow_mut();
        let from = self.now.get();
        let to = from + ms;
        for request in self.waiting.borrow_mut().drain(..) {
            core.request(request, from);
        }
        let mut out = Vec::new();
        let mut now = from;
        loop {
            out.extend(core.poll(now));
            match core.next_due() {
                Some(at) if at <= to => now = at.max(now),
                _ => break,
            }
        }
        self.now.set(to);
        out
    }
}

#[cfg(test)]
impl Link for LocalLink {
    fn send(&self, request: Request) {
        self.waiting.borrow_mut().push_back(request);
    }
}
