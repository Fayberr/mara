//! What code outside an event handler can ask of its window: a menu action, a
//! timer or a task has no [`Event`](crate::Event) to ask through.

use crate::events::FocusHandle;
use crate::safe_area::Covered;
use crate::text::Direction;
use mara_reactive::{Scope, Signal, untrack};
use mara_types::{Color, SharedStr};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

type Wake = Arc<dyn Fn() + Send + Sync>;

pub(crate) enum Command {
    Copy(SharedStr),
    Focus(FocusHandle),
    FollowLook,
}

/// What the system says about looks, beyond motion and contrast.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Look {
    pub accent: Option<Color>,
    pub text_scale: f32,
    pub less_transparency: bool,
}

/// Provided by a [`Ui`](crate::Ui) at its root.
#[derive(Clone)]
pub(crate) struct Port {
    pub commands: Rc<RefCell<Vec<Command>>>,
    zoom: Signal<f32>,
    direction: Signal<Direction>,
    /// What an app decided about motion, over the system.
    pub motion_override: Signal<Option<bool>>,
    /// What holds now.
    pub reduced_motion: Signal<bool>,
    pub high_contrast: Signal<bool>,
    look: Signal<Look>,
    pub covered: Signal<Covered>,
    /// Whether code of this window read the look, so that the host has to follow it.
    look_asked: Rc<Cell<bool>>,
    #[cfg(feature = "3d")]
    pub card: Signal<Option<bool>>,
    waker: Rc<RefCell<Option<Wake>>>,
}

impl Port {
    pub fn new(
        root: Scope,
        motion_override: Option<bool>,
        reduced_motion: bool,
        high_contrast: bool,
    ) -> Port {
        Port {
            commands: Rc::default(),
            zoom: root.signal(1.0),
            direction: root.signal(Direction::ByText),
            motion_override: root.signal(motion_override),
            reduced_motion: root.signal(reduced_motion),
            high_contrast: root.signal(high_contrast),
            look: root.signal(Look {
                accent: None,
                text_scale: 1.0,
                less_transparency: false,
            }),
            look_asked: Rc::default(),
            covered: root.signal(Covered::default()),
            #[cfg(feature = "3d")]
            card: root.signal(None),
            waker: Rc::default(),
        }
    }

    pub fn zoom(&self) -> f32 {
        untrack(|| self.zoom.try_get()).unwrap_or(1.0)
    }

    pub fn direction(&self) -> Direction {
        untrack(|| self.direction.try_get()).unwrap_or_default()
    }

    pub fn has_pending(&self, applied_zoom: f32, applied_direction: Direction) -> bool {
        self.zoom() != applied_zoom
            || self.direction() != applied_direction
            || !self.commands.borrow().is_empty()
    }

    /// The system's look, for code that reads it. The first read has the host follow it.
    fn look(&self) -> Option<Look> {
        if !self.look_asked.replace(true) {
            self.commands.borrow_mut().push(Command::FollowLook);
            self.wake();
        }
        self.look.try_get()
    }

    pub fn change_look(&self, change: impl FnOnce(&mut Look)) {
        let Some(old) = untrack(|| self.look.try_get()) else {
            return;
        };
        let mut new = old;
        change(&mut new);
        if new != old {
            self.look.set(new);
        }
    }

    pub fn set_waker(&self, wake: Wake) {
        drop(self.waker.replace(Some(wake)));
    }

    fn wake(&self) {
        let wake = self.waker.borrow().clone();
        if let Some(wake) = wake {
            wake();
        }
    }

    /// The port of the window the running code belongs to.
    pub(crate) fn current() -> Option<Port> {
        Scope::current()?.use_context::<Port>()
    }

    /// Runs the event loop once more, so that a request made by a task is seen.
    fn ask(command: Command) {
        if let Some(port) = Port::current() {
            port.commands.borrow_mut().push(command);
            port.wake();
        }
    }
}

/// Writes text to the clipboard of the window this code belongs to. Does
/// nothing outside a [`Ui`](crate::Ui).
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::copy_to_clipboard;
/// let button = row().on_click(|| copy_to_clipboard("hello"));
/// ```
pub fn copy_to_clipboard(text: impl Into<SharedStr>) {
    Port::ask(Command::Copy(text.into()));
}

/// Moves keyboard focus to the element of `handle`, if it can take it.
/// [`Event::focus`](crate::Event::focus) is the same from inside a handler.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_ui::focus;
/// let cx = Scope::new_root();
/// let field = cx.focus_handle();
/// cx.effect(move || focus(field));
/// ```
pub fn focus(handle: FocusHandle) {
    Port::ask(Command::Focus(handle));
}

/// Scales everything in this window, text included, as browser zoom does. 1.0
/// is the default; values are kept between 0.5 and 3.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::set_zoom;
/// let larger = row().on_click(|| set_zoom(1.25)).child("Larger");
/// ```
pub fn set_zoom(zoom: f32) {
    if let Some(port) = Port::current() {
        let zoom = if zoom.is_finite() {
            zoom.clamp(0.5, 3.0)
        } else {
            1.0
        };
        if zoom != port.zoom() && port.zoom.set(zoom) {
            port.wake();
        }
    }
}

/// Which way this window reads, for a program that changes its language while it runs. It is
/// what the outermost element inherits; see [`direction`](crate::Styled::direction).
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::set_direction;
/// let hebrew = row().on_click(|| set_direction(Direction::RightToLeft)).child("Hebrew");
/// ```
pub fn set_direction(direction: Direction) {
    if let Some(port) = Port::current()
        && direction != port.direction()
        && port.direction.set(direction)
    {
        port.wake();
    }
}

/// Turns animations off (`Some(true)`) or on in this window whatever the system
/// says, or follows the system again (`None`), for an app's own setting.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::set_reduced_motion;
/// let calm = row().on_click(|| set_reduced_motion(Some(true))).child("Less motion");
/// ```
pub fn set_reduced_motion(fixed: Option<bool>) {
    if let Some(port) = Port::current()
        && port.motion_override.set(fixed)
    {
        port.wake();
    }
}

/// Whether motion is reduced in this window, by the system or by the app.
/// Reactive. Transitions and animations obey by themselves; this is for what
/// an app draws or times itself. `false` outside a window.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::reduced_motion;
/// let label = text_rx(|| if reduced_motion() { "still" } else { "moving" }.to_owned());
/// ```
pub fn reduced_motion() -> bool {
    Port::current().is_some_and(|port| port.reduced_motion.try_get().unwrap_or(false))
}

/// Whether the graphics card paints this window, so that 3D shows. Reactive. `None` as long as
/// that is open: a window that may use the card moves to it with the first frame that needs it.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::graphics_card;
/// let note = show(|| graphics_card() == Some(false), |_| text("Drawn without a graphics card"));
/// ```
#[cfg(feature = "3d")]
pub fn graphics_card() -> Option<bool> {
    Port::current()?.card.try_get().flatten()
}

/// Whether the system's high contrast mode is on. Reactive. An app then uses
/// its strongest colors. `false` outside a window.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::high_contrast;
/// let edge = move || if high_contrast() { Color::BLACK } else { Color::hex(0xd0d0d4) };
/// let card = row().border_width(1.0).border_color_rx(edge);
/// ```
pub fn high_contrast() -> bool {
    Port::current().is_some_and(|port| port.high_contrast.try_get().unwrap_or(false))
}

/// The accent color the user picked for the system. Reactive. `None` where the system has none,
/// outside a window, and on Linux also in the first frame, as the desktop answers a little later.
/// Nothing uses it by itself: a program decides, for example with the theme's `with_accent`.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::accent_color;
/// let own = Color::hex(0x7c3aed);
/// let bar = row().height(4.0).bg_rx(move || accent_color().unwrap_or(own));
/// ```
pub fn accent_color() -> Option<Color> {
    Port::current()?.look()?.accent
}

/// How much larger than normal the user wants text, by a setting of the system: 1.0 for normal,
/// 2.25 at most on Windows. Reactive. Text does not grow by itself: multiply your sizes, or use
/// the theme's `with_text_scale`. [`set_zoom`] makes everything larger, not only text.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::text_scale;
/// let note = text("Readable").font_size_rx(|| 14.0 * text_scale());
/// ```
pub fn text_scale() -> f32 {
    Port::current()
        .and_then(|port| port.look())
        .map_or(1.0, |look| look.text_scale)
}

/// Whether the user turned transparency effects off in the system. Reactive. Glass then becomes
/// a plain area with [`solid_rx`](crate::Styled::solid_rx). `false` where the system has no such
/// setting, which is every Linux desktop so far.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::less_transparency;
/// let bar = row()
///     .backdrop_blur(20.0)
///     .bg(Color::WHITE.with_alpha(0.6))
///     .solid_rx(|| less_transparency().then_some(Color::hex(0xf4f4f5)));
/// ```
pub fn less_transparency() -> bool {
    Port::current()
        .and_then(|port| port.look())
        .is_some_and(|look| look.less_transparency)
}
