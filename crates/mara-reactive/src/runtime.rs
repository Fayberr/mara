//! The thread-local state. Nothing in here calls user code: every closure,
//! value and future leaves the `RefCell` before it is run or dropped.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::panic::Location;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use rustc_hash::{FxHashMap, FxHashSet};
use slotmap::{SlotMap, new_key_type};

use crate::remote::Shared;
use crate::task::Task;
use crate::timer::{Due, Timer, Timers};

new_key_type! {
    pub(crate) struct NodeId;
    pub(crate) struct ScopeId;
    pub(crate) struct TaskId;
    pub(crate) struct TimerId;
}

pub(crate) type Site = &'static Location<'static>;

/// Returns `true` when subscribers have to see a new value.
pub(crate) type Compute = Rc<RefCell<dyn FnMut() -> bool>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Signal,
    Memo,
    Effect,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum State {
    Clean,
    /// A memo further up may or may not have changed.
    Check,
    /// A direct source changed.
    Dirty,
}

/// One end of a dependency edge. `back` is the index of the other end, which
/// makes unsubscribing constant time.
#[derive(Clone, Copy)]
pub(crate) struct Edge {
    pub node: NodeId,
    pub back: u32,
}

pub(crate) struct Node {
    pub kind: Kind,
    pub state: State,
    pub running: bool,
    pub queued: bool,
    /// Set when this node may be stale while a subscriber is not, so marking
    /// must not stop here (after a panic or an aborted cycle).
    pub walk_through: bool,
    pub value: Option<Rc<dyn Any>>,
    pub compute: Option<Compute>,
    pub sources: Vec<Edge>,
    pub subscribers: Vec<Edge>,
    pub scope: ScopeId,
    /// Owns whatever the last run created.
    pub run_scope: Option<ScopeId>,
    pub seq: u64,
    pub created: Site,
    pub read_epoch: u64,
    pub walk_epoch: u64,
    pub ran_wave: u64,
    pub wrote_wave: u64,
}

impl Node {
    pub fn new(kind: Kind, created: Site) -> Self {
        Node {
            kind,
            state: if kind == Kind::Signal {
                State::Clean
            } else {
                State::Dirty
            },
            running: false,
            queued: false,
            walk_through: false,
            value: None,
            compute: None,
            sources: Vec::new(),
            subscribers: Vec::new(),
            scope: ScopeId::default(),
            run_scope: None,
            seq: 0,
            created,
            read_epoch: 0,
            walk_epoch: 0,
            ran_wave: 0,
            wrote_wave: 0,
        }
    }
}

#[derive(Default)]
pub(crate) struct ScopeData {
    pub parent: Option<ScopeId>,
    // Children form a linked list: constant time removal, creation order kept.
    pub first_child: Option<ScopeId>,
    pub last_child: Option<ScopeId>,
    pub prev: Option<ScopeId>,
    pub next: Option<ScopeId>,
    pub nodes: Vec<NodeId>,
    pub tasks: FxHashSet<TaskId>,
    pub timers: FxHashSet<TimerId>,
    pub cleanups: Vec<Box<dyn FnOnce()>>,
    pub context: FxHashMap<TypeId, Rc<dyn Any>>,
    pub disposing: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Owner {
    None,
    Scope(ScopeId),
    /// A running memo or effect. Its run scope is only made if needed.
    Node(NodeId),
}

pub(crate) struct Inner {
    pub nodes: SlotMap<NodeId, Node>,
    pub scopes: SlotMap<ScopeId, ScopeData>,
    pub tasks: SlotMap<TaskId, Task>,
    pub timers: Timers,

    pub owner: Owner,
    /// The node collecting dependencies and the id of its current run.
    pub observer: Option<(NodeId, u64)>,
    pub running_effect: Option<NodeId>,
    pub epoch: u64,
    pub next_seq: u64,

    pub batch_depth: u32,
    pub running: u32,
    pub disposing: u32,
    pub flushing: bool,
    pub polling: bool,

    /// Effects of the current round of a flush, oldest first.
    pub current: BinaryHeap<Reverse<(u64, NodeId)>>,
    /// Effects for the next round, or for the next flush.
    pub pending: Vec<(u64, NodeId)>,
    pub wave: u64,
    pub wave_max_seq: u64,

    pub ready: VecDeque<TaskId>,
    pub mark_stack: Vec<(NodeId, State)>,
    pub shared: Arc<Shared>,
}

impl Inner {
    fn new() -> Self {
        Inner {
            nodes: SlotMap::with_key(),
            scopes: SlotMap::with_key(),
            tasks: SlotMap::with_key(),
            timers: Timers::default(),
            owner: Owner::None,
            observer: None,
            running_effect: None,
            epoch: 0,
            next_seq: 0,
            batch_depth: 0,
            running: 0,
            disposing: 0,
            flushing: false,
            polling: false,
            current: BinaryHeap::new(),
            pending: Vec::new(),
            wave: 0,
            wave_max_seq: 0,
            ready: VecDeque::new(),
            mark_stack: Vec::new(),
            shared: Arc::default(),
        }
    }

    pub fn next_epoch(&mut self) -> u64 {
        self.epoch += 1;
        self.epoch
    }

    pub fn live_scope(&mut self, id: ScopeId) -> Option<&mut ScopeData> {
        self.scopes.get_mut(id).filter(|s| !s.disposing)
    }

    /// The scope that new things belong to. `None` means there is no owner at
    /// all, a null id means the owner is already gone.
    pub fn owner_scope(&mut self) -> Option<ScopeId> {
        match self.owner {
            Owner::None => None,
            Owner::Scope(id) => Some(id),
            Owner::Node(id) => {
                let Some(node) = self.nodes.get(id) else {
                    return Some(ScopeId::default());
                };
                if let Some(run) = node.run_scope {
                    return Some(run);
                }
                let parent = node.scope;
                let run = self.new_scope(Some(parent));
                if let Some(node) = self.nodes.get_mut(id) {
                    node.run_scope = Some(run);
                }
                Some(run)
            }
        }
    }

    /// Returns a null id if the parent is disposed.
    pub fn new_scope(&mut self, parent: Option<ScopeId>) -> ScopeId {
        let prev = match parent {
            Some(p) => match self.live_scope(p) {
                Some(data) => data.last_child,
                None => return ScopeId::default(),
            },
            None => None,
        };
        let id = self.scopes.insert(ScopeData {
            parent,
            prev,
            ..ScopeData::default()
        });
        if let Some(sibling) = prev.and_then(|s| self.scopes.get_mut(s)) {
            sibling.next = Some(id);
        }
        if let Some(p) = parent.and_then(|p| self.scopes.get_mut(p)) {
            p.first_child.get_or_insert(id);
            p.last_child = Some(id);
        }
        id
    }

    /// Gives the node back if the scope is disposed, so that the caller can
    /// drop it outside the borrow.
    pub fn insert_node(&mut self, scope: ScopeId, mut node: Node) -> Result<NodeId, Box<Node>> {
        if self.live_scope(scope).is_none() {
            return Err(Box::new(node));
        }
        node.scope = scope;
        node.seq = self.next_seq;
        self.next_seq += 1;
        let id = self.nodes.insert(node);
        if let Some(data) = self.scopes.get_mut(scope) {
            data.nodes.push(id);
        }
        Ok(id)
    }

    /// Gives the timer back if its scope is gone, so that the caller can drop
    /// it outside the borrow. Otherwise returns its id and whether it is now
    /// the next one of its clock.
    pub fn add_timer(&mut self, timer: Timer) -> Result<(TimerId, bool), Box<Timer>> {
        let scope = timer.scope;
        if self.live_scope(scope).is_none() {
            return Err(Box::new(timer));
        }
        let (id, first) = self.timers.add(timer);
        if let Some(data) = self.scopes.get_mut(scope) {
            data.timers.insert(id);
        }
        Ok((id, first))
    }

    pub fn remove_timer(&mut self, id: TimerId) -> Option<Timer> {
        let timer = self.timers.remove(id)?;
        if let Some(data) = self.scopes.get_mut(timer.scope) {
            data.timers.remove(&id);
        }
        Some(timer)
    }

    pub fn pop_due(&mut self, clock: u64, now: Instant, newest: u64) -> Option<Due> {
        let due = self.timers.pop_due(clock, now, newest)?;
        if let Some((id, scope)) = due.done
            && let Some(data) = self.scopes.get_mut(scope)
        {
            data.timers.remove(&id);
        }
        Some(due)
    }

    pub fn has_pending_work(&self) -> bool {
        let stale = |id: NodeId| self.nodes.get(id).is_some_and(|n| n.state != State::Clean);
        self.current.iter().any(|Reverse((_, id))| stale(*id))
            || self.pending.iter().any(|(_, id)| stale(*id))
            || self.ready.iter().any(|id| self.tasks.contains_key(*id))
            || self.shared.has_messages()
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shared.close();
    }
}

thread_local! {
    static RUNTIME: RefCell<Inner> = RefCell::new(Inner::new());
}

/// Runs `f` on the runtime. `f` must not call or drop anything user supplied.
pub(crate) fn rt<R>(f: impl FnOnce(&mut Inner) -> R) -> R {
    RUNTIME.with(|cell| f(&mut cell.borrow_mut()))
}

/// Like [`rt`], but returns `None` while the thread is shutting down.
pub(crate) fn try_rt<R>(f: impl FnOnce(&mut Inner) -> R) -> Option<R> {
    RUNTIME.try_with(|cell| f(&mut cell.borrow_mut())).ok()
}

/// Restores owner and observer on drop, also while unwinding.
pub(crate) struct Context {
    owner: Owner,
    observer: Option<(NodeId, u64)>,
}

impl Context {
    pub fn enter(owner: Owner, observer: Option<(NodeId, u64)>) -> Self {
        rt(|i| Context {
            owner: std::mem::replace(&mut i.owner, owner),
            observer: std::mem::replace(&mut i.observer, observer),
        })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        try_rt(|i| {
            i.owner = self.owner;
            i.observer = self.observer;
        });
    }
}

/// Live object counts of this thread's runtime, for leak checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeStats {
    pub scopes: usize,
    /// Signals, memos and effects.
    pub nodes: usize,
    pub tasks: usize,
    /// Timeouts, intervals and sleeps that still wait.
    pub timers: usize,
    /// Dependency edges between nodes.
    pub subscriptions: usize,
}

/// The host side of this thread's reactive runtime.
///
/// ```
/// use mara_reactive::Runtime;
/// use std::sync::Arc;
///
/// Runtime::set_waker(Arc::new(|| { /* wake the event loop */ }));
/// // After every wake up:
/// Runtime::poll_tasks();
/// Runtime::flush();
/// assert!(!Runtime::has_pending_work());
/// ```
#[derive(Debug)]
pub struct Runtime;

impl Runtime {
    /// Applies writes from other threads, then runs effects until nothing is
    /// left. Does nothing inside a batch, an effect, a memo, another flush,
    /// or a disposal.
    ///
    /// # Panics
    /// If effects keep triggering each other. The message names where they
    /// were created and the runtime stays usable.
    #[track_caller]
    pub fn flush() {
        crate::flush::flush();
    }

    /// Polls every task that was woken since the last call, once each. Call
    /// [`Runtime::flush`] afterwards to run the effects of what they wrote.
    pub fn poll_tasks() {
        crate::task::poll_tasks();
    }

    /// Whether a flush or a task poll has something to do right now.
    pub fn has_pending_work() -> bool {
        rt(|i| i.has_pending_work())
    }

    /// Installs the function that wakes the host loop. It may be called from
    /// any thread, and only once until the next flush or task poll.
    pub fn set_waker(wake: Arc<dyn Fn() + Send + Sync>) {
        let (shared, pending) = rt(|i| (i.shared.clone(), i.has_pending_work()));
        shared.set_waker(wake);
        if pending {
            shared.wake();
        }
    }

    /// Current object counts.
    pub fn stats() -> RuntimeStats {
        rt(|i| RuntimeStats {
            scopes: i.scopes.len(),
            nodes: i.nodes.len(),
            tasks: i.tasks.len(),
            timers: i.timers.all.len(),
            subscriptions: i.nodes.values().map(|n| n.subscribers.len()).sum(),
        })
    }
}
