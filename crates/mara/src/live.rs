//! `tweak!` and `live`: changing things without compiling.

use mara_reactive::Scope;
use mara_ui::{Element, IntoElement};

/// A view that `mara-dev` may rebuild in place when a [`tweak!`](crate::tweak)
/// value it used changes. Without the `dev` feature it is the view itself.
///
/// ```no_run
/// use mara::prelude::*;
///
/// fn home(_cx: Scope) -> Element {
///     column().padding(mara::tweak!(24.0)).child("Hello")
/// }
///
/// fn main() -> mara::Result<()> {
///     App::new().window(Window::new("Home"), mara::live(home)).run()
/// }
/// ```
///
/// A rebuild runs the view again: signals made with `cx.signal` inside it start
/// over, those made with `cx.keep` and scroll, focus and field contents marked
/// with `test_id` stay.
pub fn live<E: IntoElement + 'static>(
    view: impl Fn(Scope) -> E + 'static,
) -> impl FnOnce(Scope) -> Element {
    move |cx| {
        #[cfg(feature = "dev")]
        {
            let _ = cx;
            crate::dev::live(view)
        }
        #[cfg(not(feature = "dev"))]
        {
            view(cx).into_element()
        }
    }
}

/// A literal that can be changed while the program runs. With the `dev` feature
/// it is read from the source file, and saving the file updates the window
/// without compiling. Without the feature it is exactly the literal.
///
/// Takes numbers, `bool`, string literals and `Color::hex(0x..)`.
///
/// Where it is read by a reactive closure (`text_rx`, `bg_rx`, a canvas) or
/// inside a [`live`](crate::live) view it updates within a frame. Elsewhere
/// `mara-dev` restarts the app without building. It cannot be used in a `const`.
///
/// ```
/// use mara::prelude::*;
///
/// let card = column()
///     .padding(mara::tweak!(16.0))
///     .radius(mara::tweak!(8.0))
///     .bg(mara::tweak!(Color::hex(0x1e293b)))
///     .child(mara::tweak!("Title"));
/// ```
#[cfg(feature = "dev")]
#[macro_export]
macro_rules! tweak {
    (Color::hex($value:literal)) => {
        $crate::types::Color::hex($crate::tweak!($value))
    };
    ($value:literal) => {
        $crate::dev::tweak(
            ::std::env!("CARGO_MANIFEST_DIR"),
            ::std::file!(),
            ::std::line!(),
            ::std::column!(),
            $value,
        )
    };
}

/// A literal that can be changed while the program runs. With the `dev` feature
/// it is read from the source file, and saving the file updates the window
/// without compiling. Without the feature it is exactly the literal.
///
/// Takes numbers, `bool`, string literals and `Color::hex(0x..)`.
///
/// Where it is read by a reactive closure (`text_rx`, `bg_rx`, a canvas) or
/// inside a [`live`](crate::live) view it updates within a frame. Elsewhere
/// `mara-dev` restarts the app without building. It cannot be used in a `const`.
///
/// ```
/// use mara::prelude::*;
///
/// let card = column()
///     .padding(mara::tweak!(16.0))
///     .radius(mara::tweak!(8.0))
///     .bg(mara::tweak!(Color::hex(0x1e293b)))
///     .child(mara::tweak!("Title"));
/// ```
#[cfg(not(feature = "dev"))]
#[macro_export]
macro_rules! tweak {
    (Color::hex($value:literal)) => {
        $crate::types::Color::hex($value)
    };
    ($value:literal) => {
        $value
    };
}

/// An [`Effect`](crate::ui::Effect) whose WGSL is in a file of its own. The path is given from
/// the source file that uses it, as in `include_str!`.
///
/// The text is compiled into the program. With the `dev` feature the file is also watched: saving
/// it changes the running effect within a moment, without compiling.
///
/// ```ignore
/// let wave = mara::effect_file!("wave.wgsl").param("strength", 4.0).reach(4.0);
/// ```
#[cfg(feature = "effects")]
#[macro_export]
macro_rules! effect_file {
    ($path:literal) => {
        $crate::ui::Effect::from_file(
            ::std::include_str!($path),
            ::std::env!("CARGO_MANIFEST_DIR"),
            ::std::file!(),
            $path,
        )
    };
}
