//! Finished effects, ready to use and short enough to copy and change.
//!
//! Each is one WGSL function and the same function for the processor, next to each other in
//! its own file. All lengths are in logical pixels.
//!
//! ```
//! use mara_reactive::Scope;
//! use mara_ui::{effects, prelude::*};
//!
//! let cx = Scope::new_root();
//! let gone = cx.signal(false);
//! let dissolve = effects::dissolve();
//! let card = row()
//!     .effect_rx(move || dissolve.with("amount", if gone.get() { 1.0 } else { 0.0 }))
//!     .transition(Transition::new([Prop::Effect], ms(600), Ease::LINEAR))
//!     .on_click(move || gone.set(true))
//!     .child("Click me away");
//! ```

mod dissolve;
mod distort;
mod grow;
mod light;
mod mesh;
mod ripple;
mod streak;

pub use dissolve::dissolve;
pub use distort::distort;
pub use grow::grow;
pub use light::{lamp, relief};
pub use mesh::mesh_gradient;
pub use ripple::ripple;
pub use streak::streak;

use crate::Effect;

/// All of them, for tests.
#[doc(hidden)]
pub fn every() -> Vec<(&'static str, Effect)> {
    use mara_types::Color;
    vec![
        ("dissolve", dissolve()),
        ("distort", distort(8.0)),
        ("grow", grow(4.0, Color::WHITE)),
        ("lamp", lamp(4.0, 2.0, 40.0)),
        (
            "mesh_gradient",
            mesh_gradient([((0.0, 0.0), Color::BLACK), ((1.0, 1.0), Color::WHITE)]),
        ),
        ("relief", relief(4.0, 2.0)),
        ("ripple", ripple(8.0)),
        ("streak", streak(8.0)),
    ]
}
