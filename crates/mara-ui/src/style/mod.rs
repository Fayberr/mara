//! Style properties: what elements declare and what layout and paint read.

mod backgrounds;
mod clip;
mod clip_place;
mod computed;
mod edges;
mod frame;
mod parts;
mod shared;
mod table;
mod types;

pub use backgrounds::{Backgrounds, BgLayer, BoxArea, Repeat};
pub(crate) use backgrounds::{Paints, TileSize, is_auto};
pub use clip::ClipShape;
pub(crate) use clip::{ClipData, ResolvedClip};
pub(crate) use computed::{Computed, Inherited, Look, PaintStyle};
pub use edges::{
    BorderStyle, CornerShape, CornerShapes, GapLine, Outline, OvalCorners, SideRadius,
};
pub use frame::Frame;
pub(crate) use frame::FrameParts;
pub use parts::StyleParts;
pub(crate) use shared::Shared;
pub(crate) use table::Setting;
pub use table::Styled;
pub use types::*;
pub(crate) use types::{
    GradientGeom, GradientKind, GradientSpace, Midpoint, RadialShape, RadialSize, StopsData,
};

/// Which interaction state a set of properties belongs to, in the order they apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StateKind {
    /// The element is laid out right to left.
    RightToLeft,
    Hover,
    Focus,
    FocusVisible,
    Active,
    Disabled,
    /// Where an element comes from when it appears.
    Enter,
    /// Where it goes before it is removed.
    Exit,
}

/// The argument of `hover`, `active` and the other state styles.
///
/// ```
/// use mara_ui::prelude::*;
/// let item = row().hover(|s| s.bg(Color::hex(0xf1f5f9)).radius(6.0));
/// ```
#[derive(Debug, Default)]
pub struct StateStyle {
    pub(crate) parts: StyleParts,
}

impl Styled for StateStyle {
    fn style_parts(&mut self) -> &mut StyleParts {
        &mut self.parts
    }
}
