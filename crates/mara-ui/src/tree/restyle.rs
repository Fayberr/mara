//! Turning property lists into computed styles, and finding out what changed.

use super::{Node, NodeId, NodeKind, Tree};
use crate::anim::{NodeAnim, Start, Timing};
use crate::cells::Within;
use crate::element::BoxLayout;
use crate::overlay::Anchor;
use crate::paint::snap_width;
use crate::sizing::whole;
use crate::style::{Computed, Inherited, Shared, StateKind};
use crate::text::Direction;
use mara_types::Size;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;
use taffy::style as ts;
use taffy::style_helpers::{TaffyGridLine, minmax};

/// The style a node has before any property is applied.
fn initial(kind: &NodeKind) -> Computed {
    thread_local! {
        // One per kind that differs from the default, so those share too.
        static COLUMN: Computed = with_layout(|l| l.flex_direction = ts::FlexDirection::Column);
        static GRID: Computed = with_layout(|l| l.display = ts::Display::Grid);
        static SPACER: Computed = with_layout(|l| {
            l.flex_grow = 1.0;
            l.flex_basis = ts::Dimension::length(0.0);
        });
        static DIVIDER: Computed = with_layout(|l| {
            l.min_size = taffy::geometry::Size {
                width: ts::LengthPercentageAuto::length(1.0),
                height: ts::LengthPercentageAuto::length(1.0),
            };
            l.flex_shrink = 0.0;
            l.align_self = Some(ts::AlignItems::STRETCH);
        });
    }
    match kind {
        NodeKind::Box(BoxLayout::Column | BoxLayout::ByWidth | BoxLayout::BySize) => {
            COLUMN.with(Clone::clone)
        }
        NodeKind::Box(BoxLayout::Stack | BoxLayout::Grid | BoxLayout::Table) => {
            GRID.with(Clone::clone)
        }
        NodeKind::Spacer => SPACER.with(Clone::clone),
        NodeKind::VirtualList(_) => with_layout(|layout| {
            layout.flex_direction = ts::FlexDirection::Column;
            layout.overflow.y = ts::Overflow::Scroll;
        }),
        NodeKind::Overlay(state) => with_layout(|layout| match state.options.anchor {
            // Covers the window and centers the content.
            Anchor::Window => {
                layout.display = ts::Display::Grid;
                layout.align_items = ts::AlignItems::CENTER;
                layout.justify_items = ts::AlignItems::CENTER;
                // One cell that is the window, so that percentage limits on the
                // content mean the window and not the content itself.
                layout.grid_template_columns = vec![whole_cell()];
                layout.grid_template_rows = vec![whole_cell()];
                layout.size = taffy::geometry::Size {
                    width: ts::Dimension::percent(1.0),
                    height: ts::Dimension::percent(1.0),
                };
            }
            _ => layout.flex_direction = ts::FlexDirection::Column,
        }),
        NodeKind::Divider => DIVIDER.with(Clone::clone),
        NodeKind::Root => with_layout(|layout| {
            layout.display = ts::Display::Grid;
            layout.grid_template_columns = vec![whole_cell()];
            layout.grid_template_rows = vec![whole_cell()];
            layout.size = taffy::geometry::Size {
                width: ts::Dimension::percent(1.0),
                height: ts::Dimension::percent(1.0),
            };
        }),
        _ => Computed::default(),
    }
}

/// A grid track that takes exactly the room there is.
fn whole_cell() -> ts::GridTemplateComponent<String> {
    ts::GridTemplateComponent::Single(minmax(
        ts::MinTrackSizingFunction::length(0.0),
        ts::MaxTrackSizingFunction::fr(1.0),
    ))
}

/// Has a style that no property was applied to yet go from right to left.
#[cold]
fn turn(kind: &NodeKind, computed: &mut Computed) {
    thread_local! {
        // The few styles that nodes start from and share, each with the one turned around.
        static TURNED: RefCell<Vec<[Shared<taffy::Style>; 2]>> = const { RefCell::new(Vec::new()) };
    }
    computed.rtl = true;
    let own = matches!(
        kind,
        NodeKind::Root | NodeKind::Overlay(_) | NodeKind::VirtualList(_)
    );
    if own {
        computed.layout.direction = taffy::Direction::Rtl;
        return;
    }
    TURNED.with_borrow_mut(|known| {
        if let Some([_, turned]) = known.iter().find(|[from, _]| from.shares(&computed.layout)) {
            computed.layout = turned.clone();
            return;
        }
        let from = computed.layout.clone();
        computed.layout.direction = taffy::Direction::Rtl;
        known.push([from, computed.layout.clone()]);
    });
}

fn with_layout(change: impl FnOnce(&mut taffy::Style)) -> Computed {
    let mut computed = Computed::default();
    change(&mut computed.layout);
    computed
}

/// Layout gets border widths as whole device pixels, the ones paint draws. A
/// child then starts exactly where its parent's border ends, wherever the two
/// land between pixels.
///
/// Reads first and writes only what changes: writing gives a node its own copy
/// of the layout group, which nodes otherwise share.
fn snap_borders(kind: &NodeKind, computed: &mut Computed, scale: f32) {
    let length = |raw: ts::CompactLength| {
        let given = (raw.tag() == ts::CompactLength::LENGTH_TAG).then(|| raw.value())?;
        let snapped = snap_width(given, scale) / scale;
        (snapped != given).then_some(snapped)
    };
    let given = computed.layout.border;
    let snap = |side: ts::LengthPercentage| {
        let raw = side.into_raw();
        if raw.tag() == ts::CompactLength::PERCENT_TAG && raw.value() > 0.0 {
            // Snapped once the width of the parent is known.
            return ts::LengthPercentage::calc(whole(raw.value(), scale));
        }
        length(raw).map_or(side, ts::LengthPercentage::length)
    };
    let border = taffy::geometry::Rect {
        left: snap(given.left),
        right: snap(given.right),
        top: snap(given.top),
        bottom: snap(given.bottom),
    };
    if border != given {
        computed.layout.border = border;
    }
    // So that the content ends where the room for a scrollbar starts.
    let given = computed.layout.scrollbar_width;
    let kept = (given * scale).round() / scale;
    if kept != given {
        computed.layout.scrollbar_width = kept;
    }
    // A divider's own thickness is a line like any border.
    if matches!(kind, NodeKind::Divider) {
        let given = computed.layout.min_size;
        let snap = |side: ts::LengthPercentageAuto| {
            length(side.into_raw()).map_or(side, ts::LengthPercentageAuto::length)
        };
        let min = taffy::geometry::Size {
            width: snap(given.width),
            height: snap(given.height),
        };
        if min != given {
            computed.layout.min_size = min;
        }
    }
}

fn compute(
    node: &Node,
    parent: &Inherited,
    within: Within,
    entering: bool,
    scale: f32,
    direction: Direction,
) -> Computed {
    let mut computed = initial(&node.kind);
    if direction.is_rtl() {
        turn(&node.kind, &mut computed);
    }
    for prop in &node.base {
        prop.apply(&mut computed);
    }
    let disabled = parent.disabled || computed.disabled;
    let is = node.interaction;
    if computed.rtl {
        apply_state(node, StateKind::RightToLeft, &mut computed);
    }
    for kind in [
        StateKind::Hover,
        StateKind::Focus,
        StateKind::FocusVisible,
        StateKind::Active,
        StateKind::Disabled,
    ] {
        let applies = match kind {
            StateKind::Hover => is.hovered && !disabled,
            StateKind::Focus => is.focused && !disabled,
            StateKind::FocusVisible => is.focus_visible && !disabled,
            StateKind::Active => is.active && !disabled,
            StateKind::Disabled => disabled,
            StateKind::RightToLeft | StateKind::Enter | StateKind::Exit => false,
        };
        if !applies {
            continue;
        }
        apply_state(node, kind, &mut computed);
    }
    if entering {
        apply_state(node, StateKind::Enter, &mut computed);
    }
    if node.exiting {
        apply_state(node, StateKind::Exit, &mut computed);
        computed.pointer_events = Some(false);
    }
    // Everything in a stack shares its first grid cell unless placed by hand.
    if within == Within::Stack && computed.layout.position != ts::Position::Absolute {
        let first = taffy::geometry::Line {
            start: ts::GridPlacement::from_line_index(1),
            end: ts::GridPlacement::Auto,
        };
        let unplaced = |line: &taffy::geometry::Line<ts::GridPlacement>| {
            line.start == ts::GridPlacement::Auto && line.end == ts::GridPlacement::Auto
        };
        // Read before writing, so that placed children keep sharing.
        if unplaced(&computed.layout.grid_row) {
            computed.layout.grid_row = first.clone();
        }
        if unplaced(&computed.layout.grid_column) {
            computed.layout.grid_column = first;
        }
    }
    snap_borders(&node.kind, &mut computed, scale);
    computed
}

fn apply_state(node: &Node, kind: StateKind, computed: &mut Computed) {
    for (_, props) in node.states.iter().filter(|(k, _)| *k == kind) {
        for prop in props {
            prop.apply(computed);
        }
    }
}

impl Tree {
    /// Styles a subtree that is mounted only to be read, as if it stood under a
    /// parent with these values.
    pub fn restyle_detached(&mut self, id: NodeId, parent: &Rc<Inherited>) {
        let start = Start {
            now: None,
            fallback: None,
            size: None,
            reduced: true,
        };
        self.restyle_node(id, parent, Within::Other, true, start, &mut 0);
    }

    /// Recomputes dirty styles from the root down. Returns how many nodes it visited.
    pub fn restyle(
        &mut self,
        root_inherited: &Rc<Inherited>,
        force: bool,
        now: Option<Instant>,
    ) -> u64 {
        let mut restyled = 0;
        let start = Start {
            now,
            fallback: None,
            size: None,
            reduced: self.reduced_motion,
        };
        self.restyle_node(
            self.root,
            root_inherited,
            Within::Other,
            force,
            start,
            &mut restyled,
        );
        if self.tables.stale && self.place_cells() {
            let (root, within) = (self.root, Within::Other);
            self.restyle_node(root, root_inherited, within, false, start, &mut restyled);
            self.tables.stale = false;
        }
        self.style_dirty = false;
        restyled
    }

    fn restyle_node(
        &mut self,
        id: NodeId,
        parent: &Rc<Inherited>,
        within: Within,
        force: bool,
        start: Start,
        restyled: &mut u64,
    ) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        if !(force || node.style_dirty || node.child_style_dirty) {
            return;
        }
        let own = force || node.style_dirty;
        node.style_dirty = false;
        node.child_style_dirty = false;

        // A fragment has no style of its own: it hands everything through.
        if matches!(node.kind, NodeKind::Fragment { .. }) {
            node.inherited = parent.clone();
            let children = node.children.clone();
            for child in children {
                self.restyle_node(child, parent, within, own, start, restyled);
            }
            return;
        }

        let mut force_children = false;
        let scale = self.scale;
        if own {
            *restyled += 1;
            let given = parent.text.direction;
            let mut direction = given;
            let mut target = compute(node, parent, within, false, scale, direction);
            let overlay = matches!(node.kind, NodeKind::Overlay(_));
            let node = if target.direction.is_some() || overlay {
                direction = self.direction_of(id, &target, given);
                let Some(node) = self.nodes.get_mut(id) else {
                    return;
                };
                if direction.is_rtl() != given.is_rtl() {
                    target = compute(node, parent, within, false, scale, direction);
                }
                target.direction = Some(direction).filter(|&direction| direction != given);
                node
            } else {
                node
            };
            if within == Within::Cells {
                let cell = self.tables.cells.entry(id).or_default();
                self.tables.stale |= cell.note(&target);
                cell.apply(&node.kind, &mut target);
                snap_borders(&node.kind, &mut target, scale);
            }
            // Transitions run from what is on screen. A new element appears
            // as it is, unless it has a style to enter from.
            let mut start = start;
            let shown = if node.styled {
                node.computed.clone()
            } else if !start.reduced
                && !node.no_enter
                && node.states.iter().any(|(k, _)| *k == StateKind::Enter)
            {
                start.fallback = Some(Timing::DEFAULT);
                let mut from = compute(node, parent, within, true, scale, direction);
                if let Some(cell) = self.tables.cells.get(&id) {
                    cell.apply(&node.kind, &mut from);
                }
                from
            } else {
                target.clone()
            };
            start.size = Some(node.layout.size)
                .filter(|s| node.styled && (s.width > 0.0 || s.height > 0.0))
                .map(|s| Size::new(s.width, s.height));
            node.styled = true;
            if std::mem::take(&mut node.resumed) || node.exiting {
                start.fallback = Some(Timing::DEFAULT);
            }
            if crate::anim::follows(&target.transitions).is_some() {
                self.fits.following.entry(id).or_default();
            }
            let goal = node.anim.as_ref().map(|a| a.target.layout.clone());
            let mut computed = NodeAnim::retarget(&mut node.anim, &shown, target, parent, start);
            // A width on its way to another one steps in whole pixels too.
            if node.anim.is_some() {
                snap_borders(&node.kind, &mut computed, scale);
            }
            let inherited = parent.extend(&computed);
            let animating = node.anim.is_some();

            // Painting notices everything else an accessibility tree shows.
            if computed.meta != node.computed.meta
                || computed.focusable != node.computed.focusable
                || computed.tab_stop != node.computed.tab_stop
                || inherited.disabled != node.inherited.disabled
            {
                self.access_changed.set(true);
            }
            let paint_changed = computed.paint != node.computed.paint;
            // Ranges of sizes are kept beside the layout style.
            let ranges_changed =
                paint_changed && computed.paint.ranges() != node.computed.paint.ranges();
            // So is the order, which few nodes have.
            let order = computed.paint.order();
            let reordered = paint_changed && order != node.computed.paint.order();
            // Layout says where the tracks are, once somebody asks.
            let lined = paint_changed
                && computed.paint.gap_lines().is_some()
                && node.computed.paint.gap_lines().is_none();
            let layout_changed =
                lined || ranges_changed || reordered || computed.layout != node.computed.layout;
            // On the way to the same goal, no size that others glide to changes.
            let same_goal = match (&goal, &node.anim) {
                (None, None) => !layout_changed,
                (goal, anim) => {
                    let new = anim.as_ref().map_or(&computed.layout, |a| &a.target.layout);
                    !ranges_changed
                        && !reordered
                        && goal.as_ref().unwrap_or(&node.computed.layout) == new
                }
            };
            self.fits.any |= node.anim.as_ref().is_some_and(|a| !a.fits.is_empty());
            let text_changed = inherited.text != node.inherited.text;
            let turned = text_changed && inherited.text.direction != node.inherited.text.direction;
            let resized = text_changed && !inherited.text.same_measurement(&node.inherited.text);
            if node.computed.paint.clip().is_some() && computed.paint.clip().is_none() {
                self.clip_cache.remove(&id);
            }
            if (layout_changed || paint_changed) && Within::of(&node.kind) == Within::Cells {
                self.tables.stale = true;
            }
            force_children = inherited != node.inherited;
            let (scroll, old) = (computed.paint.scroll(), node.computed.paint.scroll());
            let snaps = scroll.snap.is_some();
            // Containers find their items after a layout, which has nothing else to do.
            self.layout_dirty |= scroll.snap != old.snap || scroll.snap_to != old.snap_to;
            self.sticky |= computed.paint.sticky().is_some();
            node.computed = computed;
            node.inherited = inherited;

            if reordered {
                self.note_order(id, order);
            }
            if snaps {
                self.note_snap(id);
            }
            if turned {
                self.turn_overlays();
            }
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            let mut reshaped = false;
            if text_changed && let NodeKind::Text(text) = &mut node.kind {
                text.invalidate();
                // Alignment moves inline elements, which only layout can do.
                reshaped = resized || !text.content.boxes.is_empty();
            }
            if text_changed {
                node.redraw_canvas_text();
            }
            let stale = self.fits.stale;
            if layout_changed || reshaped {
                self.mark_layout(id);
            }
            if !same_goal {
                self.fits.stale = true;
                self.layout_dirty |= self.fits.any;
            } else if !reshaped {
                self.fits.stale = stale;
            }
            if paint_changed || force_children || layout_changed {
                self.mark_paint(id);
            }
            if animating {
                self.animating.insert(id);
            } else {
                self.animating.remove(&id);
            }
        }

        let Some(node) = self.nodes.get(id) else {
            return;
        };
        let mut inherited = node.inherited.clone();
        // What stands in a paragraph does not run through its columns.
        if !node.children.is_empty()
            && matches!(node.kind, NodeKind::Text(_))
            && let Some(options) = inherited.text.options.as_ref().and_then(|o| o.unframed())
        {
            Rc::make_mut(&mut inherited).text.options = Some(options.into());
        }
        let inside = Within::of(&node.kind);
        let children = node.children.clone();
        for child in children {
            self.restyle_node(child, &inherited, inside, force_children, start, restyled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_borders_copies_the_layout_group_only_when_a_width_changes() {
        for kind in [NodeKind::Box(BoxLayout::Column), NodeKind::Divider] {
            let before = initial(&kind);
            let mut after = before.clone();
            snap_borders(&kind, &mut after, 1.0);
            assert!(after.layout.shares(&before.layout));
        }
        let kind = NodeKind::Box(BoxLayout::Column);
        let bare = initial(&kind);
        let mut after = bare.clone();
        snap_borders(&kind, &mut after, 1.25);
        assert!(after.layout.shares(&bare.layout));

        let mut lined = bare.clone();
        lined.layout.border.top = ts::LengthPercentage::length(1.0);
        let mut after = lined.clone();
        snap_borders(&kind, &mut after, 1.0);
        assert!(after.layout.shares(&lined.layout));
        snap_borders(&kind, &mut after, 1.25);
        assert_eq!(after.layout.border.top, ts::LengthPercentage::length(0.8));
    }
}
