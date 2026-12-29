//! The typed handles: [`Signal`], [`Memo`] and the [`Reactive`] trait.

use std::any::Any;
use std::cell::RefCell;
use std::fmt;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, Location, catch_unwind};
use std::rc::Rc;

use crate::remote::SignalSender;
use crate::runtime::{Kind, Node, NodeId, ScopeId, Site, rt, try_rt};
use crate::scope::{untrack, wake_and_resume, wake_if_queued};

/// Puts a new signal or memo into a scope. A null id stands for "disposed".
fn insert(scope: ScopeId, node: Node) -> NodeId {
    match rt(|i| i.insert_node(scope, node)) {
        Ok(id) => id,
        Err(dead) => {
            drop(dead);
            NodeId::default()
        }
    }
}

fn value_of<T: 'static>(id: NodeId) -> Option<Rc<T>> {
    let value = try_rt(|i| i.nodes.get(id)?.value.clone()).flatten()?;
    value.downcast::<T>().ok()
}

#[track_caller]
fn disposed(what: &str, created: Site, site: Site) -> ! {
    panic!("{what} created at {created} was read at {site} after it was disposed")
}

/// A mutable value that effects and memos can depend on. `Copy`, `!Send`, and
/// only valid on the thread that made it.
///
/// ```
/// let cx = mara_reactive::Scope::new_root();
/// let names = cx.signal(vec!["a"]);
/// names.update(|n| n.push("b"));
/// assert_eq!(names.with(Vec::len), 2);
/// ```
pub struct Signal<T> {
    id: NodeId,
    // Kept in the handle so that it is known after disposal.
    created: Site,
    marker: PhantomData<*const T>,
}

impl<T: 'static> Signal<T> {
    pub(crate) fn create(scope: ScopeId, value: T, created: Site) -> Self {
        let mut node = Node::new(Kind::Signal, created);
        node.value = Some(Rc::new(RefCell::new(value)) as Rc<dyn Any>);
        Signal::from_parts(insert(scope, node), created)
    }

    pub(crate) fn from_parts(id: NodeId, created: Site) -> Self {
        Signal {
            id,
            created,
            marker: PhantomData,
        }
    }

    /// `None` when disposed.
    #[track_caller]
    fn read<R>(&self, tracked: bool, site: Site, f: impl FnOnce(&T) -> R) -> Option<R> {
        let cell = value_of::<RefCell<T>>(self.id)?;
        if tracked {
            rt(|i| i.subscribe(self.id));
        }
        let Ok(value) = cell.try_borrow() else {
            panic!(
                "signal created at {} was read at {site} while it is being updated",
                self.created
            );
        };
        Some(f(&value))
    }

    #[track_caller]
    fn write<R>(&self, site: Site, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let cell = value_of::<RefCell<T>>(self.id)?;
        let result = {
            let Ok(mut value) = cell.try_borrow_mut() else {
                panic!(
                    "signal created at {} was written at {site} while it is being read or updated",
                    self.created
                );
            };
            catch_unwind(AssertUnwindSafe(|| f(&mut value)))
        };
        rt(|i| {
            if let Some(effect) = i.running_effect {
                let wave = i.wave;
                if let Some(node) = i.nodes.get_mut(effect) {
                    node.wrote_wave = wave;
                }
            }
            i.mark(self.id);
        });
        match result {
            Ok(value) => {
                wake_if_queued();
                Some(value)
            }
            Err(panic) => wake_and_resume(panic),
        }
    }

    /// The current value. Subscribes the running effect or memo.
    ///
    /// # Panics
    /// If the signal is disposed or being updated.
    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }

    /// [`Signal::get`] without subscribing.
    #[track_caller]
    pub fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.with_untracked(T::clone)
    }

    /// The current value, or `None` once disposed.
    #[track_caller]
    pub fn try_get(&self) -> Option<T>
    where
        T: Clone,
    {
        self.try_with(T::clone)
    }

    /// Borrows the value instead of cloning it. Writing this signal from
    /// inside `f` panics.
    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let site = Location::caller();
        match self.read(true, site, f) {
            Some(result) => result,
            None => disposed("signal", self.created, site),
        }
    }

    /// [`Signal::with`] without subscribing.
    #[track_caller]
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let site = Location::caller();
        match self.read(false, site, f) {
            Some(result) => result,
            None => disposed("signal", self.created, site),
        }
    }

    /// [`Signal::with`], or `None` once disposed.
    #[track_caller]
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.read(true, Location::caller(), f)
    }

    /// Replaces the value and notifies, even if it is equal. Returns `false`
    /// and does nothing once disposed.
    #[track_caller]
    pub fn set(&self, value: T) -> bool {
        let old = self.write(Location::caller(), |slot| std::mem::replace(slot, value));
        // The old value is dropped here, with nothing borrowed.
        old.is_some()
    }

    /// Changes the value in place and notifies. Returns `false` and does
    /// nothing once disposed.
    #[track_caller]
    pub fn update(&self, f: impl FnOnce(&mut T)) -> bool {
        self.write(Location::caller(), f).is_some()
    }

    /// A `Send` handle that writes this signal from other threads.
    pub fn sender(&self) -> SignalSender<T>
    where
        T: Send,
    {
        SignalSender::new(rt(|i| i.shared.clone()), self.id, self.created)
    }
}

/// A cached value derived from signals and other memos. Computed when read,
/// and equal results do not propagate.
///
/// ```
/// let cx = mara_reactive::Scope::new_root();
/// let n = cx.signal(3);
/// let odd = cx.memo(move || n.get() % 2 == 1);
/// assert!(odd.get());
/// ```
pub struct Memo<T> {
    id: NodeId,
    created: Site,
    marker: PhantomData<*const T>,
}

/// Behind `Rc` so that a recompute never conflicts with a reader.
type Cache<T> = RefCell<Option<Rc<T>>>;

impl<T: 'static> Memo<T> {
    pub(crate) fn create(
        scope: ScopeId,
        mut compute: impl FnMut() -> T + 'static,
        created: Site,
    ) -> Self
    where
        T: PartialEq,
    {
        let cache: Rc<Cache<T>> = Rc::new(RefCell::new(None));
        let mut node = Node::new(Kind::Memo, created);
        node.value = Some(cache.clone() as Rc<dyn Any>);
        node.compute = Some(Rc::new(RefCell::new(move || {
            let new = compute();
            untrack(|| {
                let old = cache.borrow().clone();
                if old.as_deref() == Some(&new) {
                    return false;
                }
                let previous = cache.borrow_mut().replace(Rc::new(new));
                drop(previous);
                true
            })
        })));
        Memo {
            id: insert(scope, node),
            created,
            marker: PhantomData,
        }
    }

    fn read<R>(&self, tracked: bool, site: Site, f: impl FnOnce(&T) -> R) -> Option<R> {
        /// Keeps the reader subscribed if the computation panics, so that it
        /// runs again after the inputs change.
        struct SubscribeOnUnwind(NodeId);
        impl Drop for SubscribeOnUnwind {
            fn drop(&mut self) {
                try_rt(|i| {
                    // A running memo means a cycle: an edge would close it.
                    if i.nodes.get(self.0).is_some_and(|n| !n.running) {
                        i.subscribe(self.0);
                    }
                });
            }
        }

        let guard = tracked.then(|| SubscribeOnUnwind(self.id));
        crate::graph::update(self.id, site);
        std::mem::forget(guard);
        let cache = value_of::<Cache<T>>(self.id)?;
        if tracked {
            rt(|i| i.subscribe(self.id));
        }
        let value = cache.borrow().clone()?;
        Some(f(&value))
    }

    /// The current value, computing it if needed. Subscribes the running
    /// effect or memo.
    ///
    /// # Panics
    /// If the memo is disposed or depends on itself.
    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }

    /// [`Memo::get`] without subscribing.
    #[track_caller]
    pub fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.with_untracked(T::clone)
    }

    /// The current value, or `None` once disposed.
    #[track_caller]
    pub fn try_get(&self) -> Option<T>
    where
        T: Clone,
    {
        self.try_with(T::clone)
    }

    /// Borrows the value instead of cloning it.
    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let site = Location::caller();
        match self.read(true, site, f) {
            Some(result) => result,
            None => disposed("memo", self.created, site),
        }
    }

    /// [`Memo::with`] without subscribing.
    #[track_caller]
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let site = Location::caller();
        match self.read(false, site, f) {
            Some(result) => result,
            None => disposed("memo", self.created, site),
        }
    }

    /// [`Memo::with`], or `None` once disposed.
    #[track_caller]
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.read(true, Location::caller(), f)
    }
}

macro_rules! handle_impls {
    ($name:ident) => {
        impl<T> Clone for $name<T> {
            fn clone(&self) -> Self {
                *self
            }
        }
        impl<T> Copy for $name<T> {}
        impl<T> PartialEq for $name<T> {
            fn eq(&self, other: &Self) -> bool {
                self.id == other.id
            }
        }
        impl<T> Eq for $name<T> {}
        impl<T> fmt::Debug for $name<T> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}(created at {})", stringify!($name), self.created)
            }
        }
    };
}

handle_impls!(Signal);
handle_impls!(Memo);

/// A source of values that can be read again whenever it changes: a
/// [`Signal`], a [`Memo`] or a closure.
///
/// ```
/// use mara_reactive::{Reactive, Scope};
///
/// fn read(source: impl Reactive<u32>) -> u32 {
///     source.get()
/// }
/// let cx = Scope::new_root();
/// let n = cx.signal(2);
/// let squared = cx.memo(move || n.get() * n.get());
/// assert_eq!(read(n) + read(squared) + read(|| 1), 7);
/// ```
pub trait Reactive<T>: 'static {
    /// The current value, subscribing the running effect or memo.
    #[track_caller]
    fn get(&self) -> T;
}

impl<T, F: Fn() -> T + 'static> Reactive<T> for F {
    fn get(&self) -> T {
        self()
    }
}

impl<T: Clone + 'static> Reactive<T> for Signal<T> {
    #[track_caller]
    fn get(&self) -> T {
        Signal::get(self)
    }
}

impl<T: Clone + 'static> Reactive<T> for Memo<T> {
    #[track_caller]
    fn get(&self) -> T {
        Memo::get(self)
    }
}
