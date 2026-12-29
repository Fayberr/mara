//! Scopes own everything reactive and release it when disposed.

use std::any::{Any, TypeId};
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, Location, catch_unwind, resume_unwind};
use std::rc::Rc;

use crate::runtime::{Context, Inner, Kind, Node, NodeId, Owner, ScopeId, Site, rt, try_rt};
use crate::{Memo, Runtime, Signal};

/// Handle to an owner of signals, memos, effects, tasks and child scopes.
///
/// Creating something in a disposed scope is harmless: signals and memos come
/// out already disposed, effects, tasks and timers never run, and cleanups run
/// at once.
///
/// ```
/// use mara_reactive::Scope;
///
/// let root = Scope::new_root();
/// let row = root.child_scope();
/// let selected = row.signal(false);
/// row.dispose();
/// assert_eq!(selected.try_get(), None);
/// assert!(!selected.set(true));
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    id: ScopeId,
    not_send: PhantomData<*const ()>,
}

impl fmt::Debug for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Scope({:?})", self.id)
    }
}

impl Scope {
    pub(crate) fn id(self) -> ScopeId {
        self.id
    }

    fn from_id(id: ScopeId) -> Self {
        Scope {
            id,
            not_send: PhantomData,
        }
    }

    /// A scope without a parent. It lives until [`Scope::dispose`].
    pub fn new_root() -> Scope {
        Scope::from_id(rt(|i| i.new_scope(None)))
    }

    /// The owner of the running code: set inside effects, memos, tasks,
    /// cleanups and [`with_owner`].
    pub fn current() -> Option<Scope> {
        rt(Inner::owner_scope).map(Scope::from_id)
    }

    /// A scope that is disposed together with this one, or earlier.
    pub fn child_scope(self) -> Scope {
        Scope::from_id(rt(|i| i.new_scope(Some(self.id))))
    }

    /// Disposes child scopes, then this scope's effects, signals, tasks and timers,
    /// then runs its cleanups. Does nothing the second time.
    pub fn dispose(self) {
        dispose(self.id);
    }

    pub fn is_alive(self) -> bool {
        rt(|i| i.live_scope(self.id).is_some())
    }

    /// A new value that effects and memos can depend on.
    #[track_caller]
    pub fn signal<T: 'static>(self, value: T) -> Signal<T> {
        Signal::create(self.id, value, Location::caller())
    }

    /// A derived value, computed when read. Subscribers only run when the
    /// result differs from the previous one.
    #[track_caller]
    pub fn memo<T: PartialEq + 'static>(self, compute: impl FnMut() -> T + 'static) -> Memo<T> {
        Memo::create(self.id, compute, Location::caller())
    }

    /// Runs `effect` now and again after anything it read has changed. What it
    /// creates through the free functions is disposed before the next run.
    /// What it returns is ignored, so `move || copy.set(name.get())` works
    /// although `set` returns a `bool`.
    #[track_caller]
    pub fn effect<R>(self, mut effect: impl FnMut() -> R + 'static) {
        create_effect(
            self.id,
            move || {
                effect();
            },
            Location::caller(),
        );
    }

    /// Runs `cleanup` when the scope is disposed, newest first.
    pub fn on_cleanup(self, cleanup: impl FnOnce() + 'static) {
        let cleanup: Box<dyn FnOnce()> = Box::new(cleanup);
        let now = rt(|i| match i.live_scope(self.id) {
            Some(data) => {
                data.cleanups.push(cleanup);
                None
            }
            None => Some(cleanup),
        });
        if let Some(cleanup) = now {
            untrack(cleanup);
        }
    }

    /// Makes `value` visible to [`use_context`] in this scope and below.
    /// Providing the same type again replaces it.
    pub fn provide_context<T: 'static>(self, value: T) {
        let value: Rc<dyn Any> = Rc::new(value);
        let old = rt(|i| match i.live_scope(self.id) {
            Some(data) => data.context.insert(TypeId::of::<T>(), value),
            None => Some(value),
        });
        drop(old);
    }

    /// The nearest value of type `T` provided here or in a parent scope.
    pub fn use_context<T: Clone + 'static>(self) -> Option<T> {
        let found = rt(|i| {
            let mut next = Some(self.id);
            while let Some(data) = next.and_then(|id| i.scopes.get(id)) {
                if let Some(value) = data.context.get(&TypeId::of::<T>()) {
                    return Some(value.clone());
                }
                next = data.parent;
            }
            None
        });
        found.and_then(|value| value.downcast_ref::<T>().cloned())
    }

    /// Runs `future` on this thread. It is first polled by the next
    /// [`Runtime::poll_tasks`] and dropped when the scope is disposed.
    pub fn spawn(self, future: impl Future<Output = ()> + 'static) {
        crate::task::spawn(self.id, Box::pin(future));
    }
}

#[track_caller]
fn owner(what: &str) -> Scope {
    let site = Location::caller();
    match Scope::current() {
        Some(scope) => scope,
        None => panic!(
            "{what} called at {site} outside any scope; use a method on a Scope or with_owner"
        ),
    }
}

/// [`Scope::signal`] on the current owner.
///
/// # Panics
/// Outside any scope, like the other free functions.
#[track_caller]
pub fn signal<T: 'static>(value: T) -> Signal<T> {
    owner("signal()").signal(value)
}

/// [`Scope::memo`] on the current owner.
#[track_caller]
pub fn memo<T: PartialEq + 'static>(compute: impl FnMut() -> T + 'static) -> Memo<T> {
    owner("memo()").memo(compute)
}

/// [`Scope::effect`] on the current owner.
#[track_caller]
pub fn effect<R>(effect: impl FnMut() -> R + 'static) {
    owner("effect()").effect(effect);
}

/// [`Scope::on_cleanup`] on the current owner. Inside an effect the cleanup
/// runs before the next run.
#[track_caller]
pub fn on_cleanup(cleanup: impl FnOnce() + 'static) {
    owner("on_cleanup()").on_cleanup(cleanup);
}

/// [`Scope::provide_context`] on the current owner.
#[track_caller]
pub fn provide_context<T: 'static>(value: T) {
    owner("provide_context()").provide_context(value);
}

/// [`Scope::use_context`] on the current owner.
#[track_caller]
pub fn use_context<T: Clone + 'static>() -> Option<T> {
    owner("use_context()").use_context()
}

/// [`Scope::spawn`] on the current owner.
#[track_caller]
pub fn spawn(future: impl Future<Output = ()> + 'static) {
    owner("spawn()").spawn(future);
}

/// Runs `f` as if it belonged to `scope`, without tracking reads. Event
/// handlers use this so that what they create is released with their node.
///
/// ```
/// use mara_reactive::{Scope, signal, with_owner};
///
/// let node = Scope::new_root();
/// let draft = with_owner(node, || signal(String::new()));
/// node.dispose();
/// assert_eq!(draft.try_get(), None);
/// ```
pub fn with_owner<R>(scope: Scope, f: impl FnOnce() -> R) -> R {
    let _context = Context::enter(Owner::Scope(scope.id), None);
    f()
}

/// Whether reading a signal now would subscribe a running effect or memo.
///
/// ```
/// use mara_reactive::{Scope, is_tracking};
///
/// let cx = Scope::new_root();
/// assert!(!is_tracking());
/// cx.effect(|| assert!(is_tracking()));
/// ```
pub fn is_tracking() -> bool {
    try_rt(|i| i.observer.is_some()).unwrap_or(false)
}

/// Reads inside `f` do not subscribe the running effect or memo.
pub fn untrack<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(Option<(NodeId, u64)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            try_rt(|i| i.observer = self.0);
        }
    }
    let _restore = Restore(rt(|i| i.observer.take()));
    f()
}

/// Groups writes: effects run once, when the outermost batch ends. Inside an
/// effect the writes are simply picked up by the running or next flush.
/// If the callback panics, the host is notified of effects queued by its writes.
///
/// ```
/// use mara_reactive::{Scope, batch};
///
/// let cx = Scope::new_root();
/// let (width, height) = (cx.signal(1), cx.signal(1));
/// let area = cx.signal(0);
/// cx.effect(move || {
///     area.set(width.get() * height.get());
/// });
/// batch(|| {
///     width.set(2);
///     height.set(3);
/// });
/// assert_eq!(area.get(), 6);
/// ```
#[track_caller]
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    rt(|i| i.batch_depth += 1);
    let result = catch_unwind(AssertUnwindSafe(f));
    let outermost = rt(|i| {
        i.batch_depth -= 1;
        i.batch_depth == 0
    });
    let result = match result {
        Ok(value) => value,
        Err(panic) => wake_and_resume(panic),
    };
    if outermost {
        Runtime::flush();
        // The flush is refused inside effects and disposals.
        wake_if_queued();
    }
    result
}

/// Asks the host for a flush when effects wait and nothing else will run them.
pub(crate) fn wake_if_queued() {
    let shared = try_rt(|i| {
        let waiting =
            !i.flushing && i.batch_depth == 0 && i.disposing == 0 && !i.pending.is_empty();
        waiting.then(|| i.shared.clone())
    })
    .flatten();
    if let Some(shared) = shared {
        shared.wake();
    }
}

/// A batch or update may already have published writes when its callback panics.
pub(crate) fn wake_and_resume(panic: Panic) -> ! {
    let _ = catch_unwind(AssertUnwindSafe(wake_if_queued));
    resume_unwind(panic);
}

fn create_effect(scope: ScopeId, mut effect: impl FnMut() + 'static, site: Site) {
    let mut node = Node::new(Kind::Effect, site);
    node.compute = Some(Rc::new(std::cell::RefCell::new(move || {
        effect();
        false
    })));
    match rt(|i| i.insert_node(scope, node)) {
        Ok(id) => crate::graph::update(id, site),
        Err(dead) => drop(dead),
    }
}

type Panic = Box<dyn Any + Send>;

/// Runs user code during disposal without letting a panic stop the disposal.
fn contain(first: &mut Option<Panic>, f: impl FnOnce()) {
    if let Err(panic) = catch_unwind(AssertUnwindSafe(f)) {
        first.get_or_insert(panic);
    }
}

impl Inner {
    /// Marks a scope as going away and detaches it from its siblings, so no
    /// reentrant disposal can reach it again.
    fn begin_dispose(&mut self, id: ScopeId) -> bool {
        let Some(data) = self.live_scope(id) else {
            return false;
        };
        data.disposing = true;
        let (parent, prev, next) = (data.parent, data.prev.take(), data.next.take());
        if let Some(sibling) = prev.and_then(|s| self.scopes.get_mut(s)) {
            sibling.next = next;
        }
        if let Some(sibling) = next.and_then(|s| self.scopes.get_mut(s)) {
            sibling.prev = prev;
        }
        if let Some(parent) = parent.and_then(|p| self.scopes.get_mut(p)) {
            if parent.first_child == Some(id) {
                parent.first_child = next;
            }
            if parent.last_child == Some(id) {
                parent.last_child = prev;
            }
        }
        self.disposing += 1;
        true
    }
}

/// Children first, without recursion: scope trees can be deep.
pub(crate) fn dispose(root: ScopeId) {
    if !try_rt(|i| i.begin_dispose(root)).unwrap_or(false) {
        return;
    }
    let mut stack = vec![root];
    let mut panic = None;
    while let Some(&id) = stack.last() {
        let child = rt(|i| {
            let child = i.scopes.get(id)?.last_child?;
            i.begin_dispose(child).then_some(child)
        });
        match child {
            Some(child) => stack.push(child),
            None => {
                stack.pop();
                release(id, &mut panic);
            }
        }
    }
    if let Some(panic) = panic {
        wake_and_resume(panic);
    }
    wake_if_queued();
}

/// Frees one scope whose children are already gone.
fn release(id: ScopeId, panic: &mut Option<Panic>) {
    let _context = Context::enter(Owner::Scope(id), None);
    let (payloads, tasks, timers) = rt(|i| {
        let Some(data) = i.scopes.get_mut(id) else {
            return Default::default();
        };
        let node_ids = std::mem::take(&mut data.nodes);
        let task_ids = std::mem::take(&mut data.tasks);
        let timer_ids = std::mem::take(&mut data.timers);
        // Only what has to be dropped outside the borrow, not whole nodes.
        let payloads: Vec<_> = node_ids
            .into_iter()
            .rev()
            .filter_map(|n| i.remove_node(n))
            .map(|n| (n.compute, n.value))
            .collect();
        let tasks: Vec<_> = task_ids
            .into_iter()
            .filter_map(|t| i.tasks.remove(t))
            .collect();
        let timers: Vec<_> = timer_ids
            .into_iter()
            .filter_map(|t| i.timers.remove(t))
            .collect();
        (payloads, tasks, timers)
    });
    for payload in payloads {
        contain(panic, || drop(payload));
    }
    for task in tasks {
        contain(panic, || drop(task));
    }
    for timer in timers {
        contain(panic, || drop(timer));
    }
    let cleanups = rt(|i| {
        i.scopes
            .get_mut(id)
            .map(|d| std::mem::take(&mut d.cleanups))
            .unwrap_or_default()
    });
    for cleanup in cleanups.into_iter().rev() {
        contain(panic, cleanup);
    }
    let data = rt(|i| {
        i.disposing -= 1;
        i.scopes.remove(id)
    });
    contain(panic, || drop(data));
}
