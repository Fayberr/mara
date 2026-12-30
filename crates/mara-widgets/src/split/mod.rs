//! Areas split into panes with dividers that can be moved.

mod divider;
mod size;
mod view;

pub use divider::SplitDivider;
pub use size::PaneSize;

use crate::part::{Part, part};
use crate::theme::use_theme;
use divider::{Areas, Measure};
use mara_reactive::{Signal, memo, signal};
use mara_types::SharedStr;
use mara_ui::{
    Align, BoundsRef, Element, Interactive, IntoElement, Overflow, StyleParts, Styled, column,
    leaf, row, stack,
};
use size::{Limits, flex, lent};
use std::cell::Cell;
use std::rc::Rc;

/// Which way the panes of a split are arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    /// Side by side.
    Row,
    /// Stacked.
    Column,
}

/// One area of a [`Split`]. Built by [`pane`].
pub struct Pane {
    content: Element,
    size: PaneSize,
    limits: Limits,
    collapsed: Option<Signal<bool>>,
    label: Option<SharedStr>,
}

impl std::fmt::Debug for Pane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pane")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// A pane showing `content`, which fills it. Without a size it takes an equal
/// share of the room.
pub fn pane(content: impl IntoElement) -> Pane {
    Pane {
        content: content.into_element(),
        size: PaneSize::Share(1.0),
        limits: Limits {
            min: 0.0,
            max: f32::INFINITY,
            collapsible: false,
        },
        collapsed: None,
        label: None,
    }
}

impl Pane {
    /// Starts `px` logical pixels large and keeps that while the split grows.
    pub fn size(mut self, px: f32) -> Self {
        self.size = PaneSize::Px(px).or(self.size);
        self
    }

    /// Takes a share of what the pixel panes leave, by weight. The default is 1.
    pub fn share(mut self, weight: f32) -> Self {
        self.size = PaneSize::Share(weight).or(self.size);
        self
    }

    /// The smallest the divider and the layout make it, in logical pixels.
    pub fn min(mut self, px: f32) -> Self {
        if px.is_finite() && px >= 0.0 {
            self.limits.min = px;
        }
        self
    }

    /// The largest it gets, in logical pixels.
    pub fn max(mut self, px: f32) -> Self {
        if px >= 0.0 {
            self.limits.max = px;
        }
        self
    }

    /// Lets the pane be closed to nothing while `collapsed` is true: by Enter
    /// on its divider, by dragging well past its minimum, or by the app. Its
    /// content stays alive meanwhile.
    pub fn collapsible(mut self, collapsed: Signal<bool>) -> Self {
        self.limits.collapsible = true;
        self.collapsed = Some(collapsed);
        self
    }

    /// Names the divider beside this pane for screen readers.
    pub fn label(mut self, label: impl Into<SharedStr>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// Panes with movable dividers between them. Built by [`split_row`] and
/// [`split_column`].
///
/// A divider is dragged with the pointer. Focused, it moves with the arrow keys
/// (Shift, Page Up and Page Down for larger steps), Home and End go to the
/// limits, Enter closes and opens a collapsible pane and Escape takes back a
/// drag. A double click puts the split back to the sizes its panes declare.
pub struct Split {
    root: Element,
    axis: SplitAxis,
    panes: Vec<Pane>,
    sizes: Option<Signal<Vec<PaneSize>>>,
    divider: Option<Part<SplitDivider>>,
    grab: f32,
}

impl std::fmt::Debug for Split {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Split")
            .field("axis", &self.axis)
            .field("panes", &self.panes.len())
            .finish_non_exhaustive()
    }
}

fn split(axis: SplitAxis, root: Element) -> Split {
    Split {
        // Fills where it is put, also inside another split's pane.
        root: root
            .align(Align::Stretch)
            .grow(1.0)
            .min_width(0.0)
            .min_height(0.0),
        axis,
        panes: Vec::new(),
        sizes: None,
        divider: None,
        grab: 8.0,
    }
}

/// Panes side by side.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::text;
/// use mara_widgets::{pane, split_row};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let areas = split_row()
///     .pane(pane(text("files")).size(200.0).min(120.0))
///     .pane(pane(text("editor")));
/// # });
/// ```
pub fn split_row() -> Split {
    split(SplitAxis::Row, row())
}

/// Panes stacked on each other.
pub fn split_column() -> Split {
    split(SplitAxis::Column, column())
}

impl Split {
    /// Adds a pane after the ones there are, with a divider between.
    pub fn pane(mut self, pane: Pane) -> Self {
        self.panes.push(pane);
        self
    }

    /// Keeps the sizes in `sizes`, one for each pane: read it to save a layout,
    /// set it to restore or change one. Missing entries take the pane's
    /// declared size.
    pub fn sizes(mut self, sizes: Signal<Vec<PaneSize>>) -> Self {
        self.sizes = Some(sizes);
        self
    }

    /// Replaces the dividers. The view's element is stretched over the divider
    /// line and [`grab`](Self::grab) wide, takes the focus and the pointer and
    /// draws whatever it likes; [`SplitDivider::inset`] is where the line is.
    pub fn divider_view<E: IntoElement>(
        mut self,
        view: impl Fn(SplitDivider) -> E + 'static,
    ) -> Self {
        self.divider = Some(part(view));
        self
    }

    /// How wide the area that takes the pointer is, 8 logical pixels by
    /// default. It reaches over the edges of both panes; the line between them
    /// stays one pixel.
    pub fn grab(mut self, width: f32) -> Self {
        if width.is_finite() && width >= 1.0 {
            self.grab = width;
        }
        self
    }
}

impl Styled for Split {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for Split {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl IntoElement for Split {
    fn into_element(self) -> Element {
        let Split {
            root,
            axis,
            panes,
            sizes,
            divider,
            grab,
        } = self;
        let theme = use_theme();
        let count = panes.len();
        let declared: Vec<PaneSize> = panes.iter().map(|p| p.size).collect();
        let sizes = sizes.unwrap_or_else(|| signal(declared.clone()));
        let areas = Rc::new(Areas {
            axis,
            sizes,
            declared,
            limits: panes.iter().map(|p| p.limits).collect(),
            collapsed: panes.iter().map(|p| p.collapsed).collect(),
            heirs: (0..count).map(|_| Cell::new(None)).collect(),
            bounds: (0..count).map(|_| BoundsRef::default()).collect(),
            shown: (0..count).map(|_| signal(0.0)).collect(),
            scale: Rc::new(Cell::new(1.0)),
        });
        let of = areas.clone();
        let shape = memo(move || {
            let (sizes, collapsed) = (of.sizes(), of.collapsed());
            flex(&sizes, &collapsed, &lent(&sizes, &collapsed, &of.heirs()))
        });
        let labels: Vec<Option<SharedStr>> = panes.iter().map(|p| p.label.clone()).collect();
        let build = divider.unwrap_or_else(|| part(move |d| view::divider(theme, d)));

        let mut root = root;
        for (index, pane) in panes.into_iter().enumerate() {
            if index > 0 {
                let before = index - 1;
                let name = labels[before].as_ref().or(labels[index].as_ref());
                let name = match name {
                    Some(name) => SharedStr::from(format!("Resize {name}")),
                    None => SharedStr::from_static("Resize panes"),
                };
                root = root.child(divider::slot(areas.clone(), before, name, grab, &build));
            }
            let flexing = move || shape.with(|s| s.get(index).copied());
            let collapsed = pane.collapsed;
            let gone = move || collapsed.is_some_and(|c| c.get());
            let limits = pane.limits;
            let min = move || if gone() { 0.0 } else { limits.min };
            let mut area = stack()
                .min_width(0.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
                .basis_rx(move || flexing().map_or(0.0, |f| f.basis))
                .grow_rx(move || flexing().map_or(0.0, |f| f.grow))
                .shrink_rx(move || flexing().map_or(0.0, |f| f.shrink))
                .visible_rx(move || !gone())
                .bounds_into(&areas.bounds[index]);
            area = match axis {
                SplitAxis::Row => area.min_width_rx(min),
                SplitAxis::Column => area.min_height_rx(min),
            };
            if limits.max.is_finite() {
                area = match axis {
                    SplitAxis::Row => area.max_width(limits.max),
                    SplitAxis::Column => area.max_height(limits.max),
                };
            }
            let measure = Measure {
                axis,
                size: areas.shown[index],
            };
            root = root.child(
                area.child(pane.content).child(
                    leaf(measure, || ())
                        .absolute()
                        .inset(0.0)
                        .pointer_events(false),
                ),
            );
        }
        root
    }
}
