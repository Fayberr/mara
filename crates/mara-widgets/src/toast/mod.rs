//! Short messages in the bottom right corner that leave by themselves.

mod view;

pub use view::{ToastState, Toaster, toast_layer};

use mara_reactive::{Scope, Signal, untrack};
use mara_types::SharedStr;
use mara_ui::{Element, IntoElement};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// Older messages make room beyond this many.
const MOST: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Plain,
    Success,
    Danger,
}

type Action = Rc<RefCell<Box<dyn FnMut()>>>;

/// A message to show. Built by [`toast`].
pub struct Toast {
    title: SharedStr,
    description: Option<SharedStr>,
    tone: Tone,
    action: Option<(SharedStr, Action)>,
    duration: Option<Duration>,
    persistent: bool,
}

impl std::fmt::Debug for Toast {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Toast")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// A short message. Show it with [`Toasts::show`].
pub fn toast(title: impl Into<SharedStr>) -> Toast {
    Toast {
        title: title.into(),
        description: None,
        tone: Tone::Plain,
        action: None,
        duration: None,
        persistent: false,
    }
}

impl Toast {
    pub fn description(mut self, description: impl Into<SharedStr>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn success(mut self) -> Self {
        self.tone = Tone::Success;
        self
    }

    pub fn danger(mut self) -> Self {
        self.tone = Tone::Danger;
        self
    }

    /// A button such as "Undo". Pressing it also dismisses the message.
    pub fn action<R>(
        mut self,
        label: impl Into<SharedStr>,
        mut run: impl FnMut() -> R + 'static,
    ) -> Self {
        let run: Box<dyn FnMut()> = Box::new(move || {
            run();
        });
        self.action = Some((label.into(), Rc::new(RefCell::new(run))));
        self
    }

    /// How long it stays. Time under the pointer does not count.
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    /// Stays until dismissed.
    pub fn persistent(mut self) -> Self {
        self.persistent = true;
        self
    }
}

#[derive(Clone)]
struct Shown {
    id: u64,
    toast: Rc<Toast>,
}

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// Which message [`Toasts::show`] added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToastId(u64);

/// The messages of an app. `Copy`; make one near the root, put
/// [`toaster`] somewhere in the view and hand the handle to whatever reports.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_widgets::{Toasts, button, toast, toaster};
///
/// fn app(cx: Scope) -> Element {
///     let toasts = Toasts::new(cx);
///     column()
///         .child(button("Save").on_click(move || {
///             toasts.show(toast("Saved").success());
///         }))
///         .child(toaster(toasts))
/// }
/// # let ui = Ui::new(app, UiConfig::default());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Toasts {
    list: Signal<Vec<Shown>>,
    open: Signal<bool>,
    last: Signal<u64>,
    /// The pointer is over the messages. Kept here because messages on their
    /// way out outlive the layer's own state.
    hovered: Signal<bool>,
}

impl std::fmt::Debug for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Shown({})", self.id)
    }
}

impl Toasts {
    pub fn new(cx: Scope) -> Toasts {
        Toasts {
            list: cx.signal(Vec::new()),
            open: cx.signal(false),
            last: cx.signal(0),
            hovered: cx.signal(false),
        }
    }

    pub fn show(self, toast: Toast) -> ToastId {
        // A report may arrive after its page is gone; then nothing happens.
        let id = untrack(|| self.last.try_get()).unwrap_or(0) + 1;
        self.last.set(id);
        self.list.update(|list| {
            list.push(Shown {
                id,
                toast: Rc::new(toast),
            });
            let over = list.len().saturating_sub(MOST);
            list.drain(..over);
        });
        self.open.set(true);
        ToastId(id)
    }

    pub fn dismiss(self, id: ToastId) {
        self.list.update(|list| list.retain(|t| t.id != id.0));
        if untrack(|| self.list.try_with(Vec::is_empty)) == Some(true) {
            self.open.set(false);
        }
    }

    /// How many are showing. Reactive.
    pub fn count(self) -> usize {
        self.list.try_with(Vec::len).unwrap_or(0)
    }
}

/// Where the messages of `toasts` appear. It takes no room where it is put.
/// [`toast_layer`] is the same with parts to replace.
pub fn toaster(toasts: Toasts) -> Element {
    toast_layer(toasts).into_element()
}
