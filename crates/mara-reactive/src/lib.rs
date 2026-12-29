//! Fine-grained reactivity for one UI thread.
//!
//! Every thread has its own runtime. [`Signal`]s hold values, [`Memo`]s derive
//! them, effects react to them, and all of it belongs to a [`Scope`] that
//! releases it on [`Scope::dispose`].
//!
//! Writes only mark what is affected. Effects run at the next
//! [`Runtime::flush`], or when the outermost [`batch`] ends. Memos are computed
//! when read, so a read is never stale.
//!
//! ```
//! use mara_reactive::{Runtime, Scope};
//! use std::{cell::RefCell, rc::Rc};
//!
//! let cx = Scope::new_root();
//! let count = cx.signal(1);
//! let double = cx.memo(move || count.get() * 2);
//! let seen = Rc::new(RefCell::new(Vec::new()));
//! let log = seen.clone();
//! cx.effect(move || log.borrow_mut().push(double.get()));
//!
//! count.set(5);
//! assert_eq!(double.get(), 10);
//! Runtime::flush();
//! assert_eq!(*seen.borrow(), [2, 10]);
//! cx.dispose();
//! ```
//!
//! # Time
//! [`Scope::timeout`], [`Scope::interval`] and [`sleep`] run on the clock of the
//! window that owns the scope, see [`Clock`]. Nothing waits in the background: the
//! window sleeps until the next deadline.
//!
//! # Order and cycles
//! A flush runs effects in creation order, so an outer effect runs before the
//! ones made after it and can dispose them first. An effect runs once per
//! flush, unless it or a later effect writes something it has already read. If
//! effects keep triggering each other the flush panics and names them.
//!
//! # Panics in your code
//! The runtime stays usable. A memo is computed again by the next read. An
//! effect runs again when something it had read before panicking changes.
//!
//! # Threads
//! Handles are `!Send`. Other threads write through a [`SignalSender`], or send
//! values to a task through a [`channel`] or [`oneshot`].
//!
//! ```compile_fail
//! fn send<T: Send>() {}
//! send::<mara_reactive::Signal<i32>>();
//! ```

mod channel;
mod flush;
mod graph;
mod remote;
mod runtime;
mod scope;
mod signal;
mod task;
mod timer;

pub use channel::{OneshotReceiver, OneshotSender, Receiver, Recv, Sender, channel, oneshot};
pub use remote::SignalSender;
pub use runtime::{Runtime, RuntimeStats};
pub use scope::{
    Scope, batch, effect, is_tracking, memo, on_cleanup, provide_context, signal, spawn, untrack,
    use_context, with_owner,
};
pub use signal::{Memo, Reactive, Signal};
pub use timer::{Clock, Sleep, TimerHandle, sleep};
